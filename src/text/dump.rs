use std::path::Path;

use anyhow::{Context, Result};
use encoding_rs::SHIFT_JIS;

use super::control;
use super::glyph::GlyphTable;
use super::script::{bytes_to_hex, write_chunked, ScriptEntry, TranslationStatus};

/// JP 1ST_READ.BIN 텍스트 영역 오프셋
const UI_TEXT_START: usize = 0x0F6BE8;
const UI_TEXT_END: usize = 0x0F7F84;
const NAME_TEXT_START: usize = 0x1227D0;
const NAME_TEXT_END: usize = 0x1228DD;
const STORY_START: usize = 0x124D40;
const STORY_END: usize = 0x12F75C;

/// 스토리 마스터 테이블 오프셋 (28개 u32 포인터)
const MASTER_TABLE_OFFSET: usize = 0x12F770;
const MASTER_TABLE_COUNT: usize = 28;
const RAM_BASE: usize = crate::addr::RAM_BASE as usize;

/// 전체 텍스트 덤프 실행
pub fn dump_all(input_dir: &Path, output_dir: &Path, max_entries: usize) -> Result<()> {
    let bin_path = input_dir.join("1ST_READ.BIN");
    let data = std::fs::read(&bin_path)
        .with_context(|| format!("1ST_READ.BIN 읽기 실패: {}", bin_path.display()))?;

    println!("1ST_READ.BIN: {} bytes", data.len());

    if data.len() < STORY_END {
        anyhow::bail!(
            "1ST_READ.BIN 크기 부족: {} < {} (예상 최소 크기)",
            data.len(),
            STORY_END
        );
    }

    std::fs::create_dir_all(output_dir)?;

    let glyph_table = GlyphTable::new();

    // UI 텍스트 (null 종단 Shift-JIS)
    println!("\n=== UI 텍스트 (Shift-JIS) ===");
    let (ui_entries, ui_filtered) = dump_ui_text(&data);
    println!("  엔트리: {}, 필터링: {}", ui_entries.len(), ui_filtered.len());
    write_chunked(
        "1ST_READ.BIN",
        ui_entries,
        ui_filtered,
        output_dir,
        "ui",
        max_entries,
    )?;

    // 캐릭터 이름
    println!("\n=== 캐릭터 이름 (Shift-JIS) ===");
    let (name_entries, name_filtered) = dump_name_text(&data);
    println!("  엔트리: {}, 필터링: {}", name_entries.len(), name_filtered.len());
    write_chunked(
        "1ST_READ.BIN",
        name_entries,
        name_filtered,
        output_dir,
        "name",
        max_entries,
    )?;

    // 스토리 대사 (글리프 인덱스)
    println!("\n=== 스토리 대사 (글리프 인덱스) ===");
    let (story_entries, story_filtered) = dump_story_text(&data, &glyph_table);
    println!("  엔트리: {}, 필터링: {}", story_entries.len(), story_filtered.len());
    write_chunked(
        "1ST_READ.BIN",
        story_entries,
        story_filtered,
        output_dir,
        "story",
        max_entries,
    )?;

    println!("\n덤프 완료 → {}", output_dir.display());
    Ok(())
}

/// UI 텍스트 영역에서 null 종단 Shift-JIS 문자열 추출
fn dump_ui_text(data: &[u8]) -> (Vec<ScriptEntry>, Vec<ScriptEntry>) {
    let strings = scan_null_terminated(data, UI_TEXT_START, UI_TEXT_END);
    classify_sjis_entries(&strings, "UI")
}

/// 캐릭터 이름 영역에서 null 종단 Shift-JIS 문자열 추출
fn dump_name_text(data: &[u8]) -> (Vec<ScriptEntry>, Vec<ScriptEntry>) {
    let strings = scan_null_terminated(data, NAME_TEXT_START, NAME_TEXT_END);
    classify_sjis_entries(&strings, "NAME")
}

/// null 종단 바이트열 스캔
fn scan_null_terminated(data: &[u8], start: usize, end: usize) -> Vec<(usize, Vec<u8>, String)> {
    let mut results = Vec::new();
    let mut pos = start;

    while pos < end {
        let str_start = pos;
        while pos < end && data[pos] != 0 {
            pos += 1;
        }

        if pos > str_start {
            let bytes = &data[str_start..pos];
            let (decoded, _, _) = SHIFT_JIS.decode(bytes);
            let text = decoded.into_owned();
            if !text.is_empty() {
                results.push((str_start, bytes.to_vec(), text));
            }
        }

        pos += 1; // null 건너뜀
    }

    results
}

/// Shift-JIS 문자열을 entries/filtered로 분류
fn classify_sjis_entries(
    strings: &[(usize, Vec<u8>, String)],
    prefix: &str,
) -> (Vec<ScriptEntry>, Vec<ScriptEntry>) {
    let mut entries = Vec::new();
    let mut filtered = Vec::new();
    let mut entry_idx = 1u32;
    let mut filtered_idx = 1u32;

    for (offset, raw_bytes, text) in strings {
        // 2바이트 미만이면 노이즈
        if raw_bytes.len() < 2 {
            filtered.push(ScriptEntry {
                id: format!("{}_F{:04}", prefix, filtered_idx),
                offset: format!("0x{:06X}", offset),
                raw_hex: bytes_to_hex(raw_bytes),
                text: text.clone(),
                ko: None,
                status: TranslationStatus::Untranslated,
                notes: "짧은 문자열".to_string(),
            });
            filtered_idx += 1;
            continue;
        }

        entries.push(ScriptEntry {
            id: format!("{}_{:04}", prefix, entry_idx),
            offset: format!("0x{:06X}", offset),
            raw_hex: bytes_to_hex(raw_bytes),
            text: text.clone(),
            ko: None,
            status: TranslationStatus::Untranslated,
            notes: String::new(),
        });
        entry_idx += 1;
    }

    (entries, filtered)
}

/// 마스터 테이블에서 서브테이블 범위 수집 (포인터 데이터 영역)
///
/// 스토리 영역에는 씬 텍스트 데이터와 서브테이블(u32 RAM 포인터 배열)이 혼재.
/// 서브테이블 범위를 수집하여 텍스트 스캔에서 건너뛰도록 한다.
fn collect_subtable_ranges(data: &[u8]) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();

    for i in 0..MASTER_TABLE_COUNT {
        let ptr_off = MASTER_TABLE_OFFSET + i * 4;
        if ptr_off + 4 > data.len() {
            break;
        }
        let ram_addr =
            u32::from_le_bytes(data[ptr_off..ptr_off + 4].try_into().unwrap()) as usize;
        let subtable_off = match ram_addr.checked_sub(RAM_BASE) {
            Some(off) if off < data.len() => off,
            _ => continue,
        };

        // 서브테이블: u32 포인터 배열, NULL(0) 종료
        let sub_start = subtable_off;
        let mut pos = subtable_off;
        loop {
            if pos + 4 > data.len() {
                break;
            }
            let ptr = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
            pos += 4;
            if ptr == 0 {
                break;
            }
        }
        ranges.push((sub_start, pos));
    }

    ranges.sort_by_key(|&(start, _)| start);
    ranges
}

/// 주어진 위치가 서브테이블 범위에 포함되는지 확인.
/// 포함되면 해당 범위의 끝 오프셋을 반환.
fn in_subtable_range(pos: usize, ranges: &[(usize, usize)]) -> Option<usize> {
    for &(start, end) in ranges {
        if pos >= start && pos < end {
            return Some(end);
        }
        if start > pos {
            break; // 정렬되어 있으므로 더 볼 필요 없음
        }
    }
    None
}

/// F341 등 서브커맨드 체인을 내장하는 제어코드의 실제 파라미터 수 계산.
///
/// 서브커맨드를 순서대로 파싱: 각 서브커맨드는 제어코드 + 그 코드의 param_count만큼
/// 파라미터를 소비. 제어코드가 아닌 값을 만나면 체인 종료.
fn consume_subcmd_params(data: &[u8], start: usize, end: usize) -> usize {
    let mut pos = start;
    let mut total = 0;

    while pos + 1 < end {
        let w = u16::from_le_bytes([data[pos], data[pos + 1]]);
        if !control::is_control_code(w) {
            break;
        }
        // 씬 경계 코드(F000, F0C9, FFFF)를 만나면 체인 종료 —
        // 게임 엔진이 씬 전환을 수행하므로 F341 서브커맨드에 포함시키면 안 됨.
        if control::is_scene_boundary(w) {
            break;
        }
        // 서브커맨드 자체를 1 파라미터로 카운트
        total += 1;
        pos += 2;
        // 서브커맨드의 파라미터도 소비
        let sub_params = control::param_count(w);
        total += sub_params;
        pos += sub_params * 2;
    }

    total
}

/// 스토리 대사 영역에서 글리프 인덱스 시퀀스 파싱
///
/// 마스터 테이블 구조를 파싱하여 서브테이블(포인터 배열) 영역을 건너뛰고,
/// 실제 씬 텍스트 데이터만 스캔한다.
fn dump_story_text(
    data: &[u8],
    glyph_table: &GlyphTable,
) -> (Vec<ScriptEntry>, Vec<ScriptEntry>) {
    let subtable_ranges = collect_subtable_ranges(data);
    let mut entries = Vec::new();
    let mut filtered = Vec::new();
    let mut entry_idx = 1u32;
    let mut filtered_idx = 1u32;

    // 현재 블록 상태
    let mut block_offset: usize = STORY_START;
    let mut block_raw: Vec<u8> = Vec::new();
    let mut block_text = String::new();
    let mut block_has_glyphs = false;
    let mut block_has_f0cc = false; // F0CC(대사창 크기) 포함 → entries 승격

    let mut pos = STORY_START;

    while pos + 1 < STORY_END {
        // 서브테이블 영역이면 건너뛰기
        if let Some(skip_to) = in_subtable_range(pos, &subtable_ranges) {
            // 현재 블록 플러시
            flush_block(
                &mut entries,
                &mut filtered,
                &mut entry_idx,
                &mut filtered_idx,
                block_offset,
                &block_raw,
                &block_text,
                block_has_glyphs,
                block_has_f0cc,
            );
            pos = skip_to;
            block_offset = pos;
            block_raw = Vec::new();
            block_text = String::new();
            block_has_glyphs = false;
            block_has_f0cc = false;
            continue;
        }

        let word = u16::from_le_bytes([data[pos], data[pos + 1]]);

        if word == 0xF00B {
            // 이전 블록 플러시
            flush_block(
                &mut entries,
                &mut filtered,
                &mut entry_idx,
                &mut filtered_idx,
                block_offset,
                &block_raw,
                &block_text,
                block_has_glyphs,
                block_has_f0cc,
            );

            // 새 대화 블록 시작
            block_offset = pos;
            block_raw = Vec::new();
            block_text = String::new();
            block_has_glyphs = false;
            block_has_f0cc = false;

            // F00B + 1 param
            block_raw.extend_from_slice(&data[pos..pos + 2]);
            pos += 2;

            if pos + 1 < STORY_END {
                let param = u16::from_le_bytes([data[pos], data[pos + 1]]);
                block_raw.extend_from_slice(&data[pos..pos + 2]);
                block_text.push_str(&format!("{{ctrl:F00B:{:04X}}}", param));
                pos += 2;
            }
            continue;
        }

        if control::is_control_code(word) {
            // F341: 가변 파라미터 — 내장 서브커맨드 체인.
            // 고정 3p가 아니라 embedded ctrl+params를 순서대로 소비.
            let params = if word == 0xF341 {
                consume_subcmd_params(data, pos + 2, STORY_END)
            } else {
                control::param_count(word)
            };
            block_raw.extend_from_slice(&data[pos..pos + 2]);

            let mut ctrl_str = format!("{{ctrl:{:04X}", word);
            pos += 2;

            let mut hit_boundary = false;
            for _ in 0..params {
                if pos + 1 >= STORY_END {
                    hit_boundary = true;
                    break;
                }
                let p = u16::from_le_bytes([data[pos], data[pos + 1]]);
                ctrl_str.push_str(&format!(":{:04X}", p));
                block_raw.extend_from_slice(&data[pos..pos + 2]);
                pos += 2;
            }
            ctrl_str.push('}');
            block_text.push_str(&ctrl_str);
            if hit_boundary {
                break;
            }

            // F0CC(대사창 크기) 포함 블록 → entries 승격 대상
            if word == 0xF0CC {
                block_has_f0cc = true;
            }

            // 씬 경계에서 블록 플러시
            if control::is_scene_boundary(word) {
                flush_block(
                    &mut entries,
                    &mut filtered,
                    &mut entry_idx,
                    &mut filtered_idx,
                    block_offset,
                    &block_raw,
                    &block_text,
                    block_has_glyphs,
                    block_has_f0cc,
                );

                block_offset = pos;
                block_raw = Vec::new();
                block_text = String::new();
                block_has_glyphs = false;
                block_has_f0cc = false;
            }
            continue;
        }

        // 글리프 인덱스
        block_raw.extend_from_slice(&data[pos..pos + 2]);
        if let Some(ch) = glyph_table.decode(word) {
            block_text.push(ch);
            block_has_glyphs = true;
        } else {
            block_text.push_str(&format!("{{glyph:{:04X}}}", word));
        }
        pos += 2;
    }

    // 마지막 블록 플러시
    flush_block(
        &mut entries,
        &mut filtered,
        &mut entry_idx,
        &mut filtered_idx,
        block_offset,
        &block_raw,
        &block_text,
        block_has_glyphs,
        block_has_f0cc,
    );

    (entries, filtered)
}

/// 블록을 entries 또는 filtered에 추가
///
/// entries 승격 조건:
/// - has_glyphs: 표시되는 텍스트가 있음 (번역 대상)
/// - has_f0cc: F0CC(대사창 크기) 포함 — 씬 레이아웃 조정용
#[allow(clippy::too_many_arguments)]
fn flush_block(
    entries: &mut Vec<ScriptEntry>,
    filtered: &mut Vec<ScriptEntry>,
    entry_idx: &mut u32,
    filtered_idx: &mut u32,
    offset: usize,
    raw: &[u8],
    text: &str,
    has_glyphs: bool,
    has_f0cc: bool,
) {
    if raw.is_empty() && text.is_empty() {
        return;
    }

    let promote = has_glyphs || has_f0cc;

    let entry = ScriptEntry {
        id: String::new(), // 아래에서 설정
        offset: format!("0x{:06X}", offset),
        raw_hex: bytes_to_hex(raw),
        text: text.to_string(),
        ko: None,
        status: TranslationStatus::Untranslated,
        notes: String::new(),
    };

    if promote {
        let mut e = entry;
        e.id = format!("STORY_{:04}", *entry_idx);
        if has_f0cc && !has_glyphs {
            e.notes = "씬 셋업 (F0CC 대사창 크기)".to_string();
        }
        entries.push(e);
        *entry_idx += 1;
    } else {
        let mut e = entry;
        e.id = format!("STORY_F{:04}", *filtered_idx);
        e.notes = "글리프 없음 (제어 코드만)".to_string();
        filtered.push(e);
        *filtered_idx += 1;
    }
}

#[cfg(test)]
#[path = "dump_tests.rs"]
mod tests;
