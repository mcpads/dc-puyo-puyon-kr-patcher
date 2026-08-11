//! 퍼즐뿌요(なぞぷよ) 텍스트 한글 패치.
//!
//! nazo_puyo_text.json의 KO 번역을 FontNazoEncoding으로 인코딩하여
//! 1ST_READ.BIN의 D/F/G/H 배열을 in-place 교체한다.
//!
//! 데이터 구조: sub_8C078260이 로드하는 u32 LE 배열들.
//! 각 셀 = u32 (하위 바이트만 FONTNAZO 셀 인덱스), 0xF0 = 엔트리 구분자.

use std::path::Path;

use anyhow::{Context, Result};

use crate::fontnazo::FontNazoEncoding;

/// 배열 오프셋 (1ST_READ.BIN 파일 기준)
const D_OFFSET: usize = 0x0F5268;
const F_OFFSET: usize = 0x0F5378;
const F_SLOTS: usize = 198; // 792B / 4
#[allow(dead_code)]
const H_OFFSET: usize = 0x0F5798;
#[allow(dead_code)]
const H_SLOTS: usize = 462; // 1848B / 4

/// F0 구분자
const SEP: u32 = 0xF0;

/// FONTNAZO 보존행 특수 셀 (rows 10-11)
const CELL_QUESTION: u8 = 172; // ？
const CELL_EXCLAIM: u8 = 173;  // ！
const CELL_WAVE: u8 = 180;     // ～
const CELL_DASH: u8 = 178;     // ー
const CELL_COMMA: u8 = 183;    // ,
const CELL_DOT: u8 = 182;      // .
const CELL_SPACE: u8 = 0;      // 공백

/// KO 텍스트를 FONTNAZO 셀 인덱스 배열로 인코딩.
///
/// 퍼즐 텍스트는 u8 범위(0-239)만 사용 가능 — MODE_KAN(256+) 불가.
fn encode_nazo_cells(text: &str, encoding: &FontNazoEncoding) -> Result<Vec<u8>> {
    let mut cells = Vec::new();
    for ch in text.chars() {
        let cell = match ch {
            '？' => CELL_QUESTION,
            '！' => CELL_EXCLAIM,
            '～' => CELL_WAVE,
            'ー' => CELL_DASH,
            ',' | '、' => CELL_COMMA,
            '.' | '。' => CELL_DOT,
            ' ' | '　' => CELL_SPACE,
            _ if ('\u{AC00}'..='\u{D7A3}').contains(&ch) => {
                let slot = *encoding.char_to_slot.get(&ch)
                    .ok_or_else(|| anyhow::anyhow!(
                        "퍼즐 텍스트: FONTNAZO에 없는 한글 '{}'", ch
                    ))?;
                anyhow::ensure!(slot < 256,
                    "퍼즐 텍스트: '{}' → slot {} (256 이상 = MODE_KAN, u8 범위 초과)", ch, slot);
                slot as u8
            }
            // 카타카나 — FONTNAZO 보존행 rows 5-9 (KO에서는 한글로 교체됨)
            // 음역 텍스트(가오, 구~, 플리즈 등)에서 사용할 수 있으므로
            // KO 번역에서는 한글만 사용해야 함
            other => anyhow::bail!(
                "퍼즐 텍스트: 인코딩 불가 문자 '{}' (U+{:04X})", other, other as u32
            ),
        };
        cells.push(cell);
    }
    Ok(cells)
}

/// u32 LE 배열에서 F0-구분 엔트리 구조 파싱.
///
/// 반환: (entry_index, cells) 쌍. 빈 엔트리(F0 직후 F0)도 포함.
#[allow(dead_code)]
fn parse_f0_structure(bin: &[u8], offset: usize, slot_count: usize) -> Vec<Vec<u8>> {
    let mut entries: Vec<Vec<u8>> = Vec::new();
    let mut current: Vec<u8> = Vec::new();

    for i in 0..slot_count {
        let off = offset + i * 4;
        let val = u32::from_le_bytes([bin[off], bin[off + 1], bin[off + 2], bin[off + 3]]);
        let low = (val & 0xFF) as u8;
        if low == SEP as u8 {
            entries.push(current.clone());
            current.clear();
        } else {
            current.push(low);
        }
    }
    if !current.is_empty() {
        entries.push(current);
    }
    entries
}

/// F0-구분 엔트리 구조를 u32 LE 배열로 직렬화.
///
/// 엔트리 사이에 F0 구분자 삽입. 총 슬롯 수가 `target_slots`와 일치하도록
/// 끝에 F0 패딩 추가.
#[allow(dead_code)]
fn serialize_f0_entries(entries: &[Vec<u8>], target_slots: usize) -> Result<Vec<u32>> {
    let mut stream: Vec<u32> = Vec::with_capacity(target_slots);
    for entry in entries.iter() {
        for &cell in entry {
            stream.push(cell as u32);
        }
        // 마지막 엔트리 뒤에도 F0 추가
        stream.push(SEP);
    }
    // 남는 슬롯 F0 패딩
    while stream.len() < target_slots {
        stream.push(SEP);
    }
    anyhow::ensure!(
        stream.len() <= target_slots,
        "F0 배열 직렬화 오버플로우: {}슬롯 > {}슬롯 (in-place 불가, relocation 필요)\n\
         엔트리 {}개, 총 셀 {}개",
        stream.len(), target_slots, entries.len(),
        entries.iter().map(|e| e.len()).sum::<usize>()
    );
    Ok(stream)
}

/// u32 LE 스트림을 바이너리에 기록.
#[allow(dead_code)]
fn write_u32_stream(bin: &mut [u8], offset: usize, stream: &[u32]) {
    for (i, &val) in stream.iter().enumerate() {
        let off = offset + i * 4;
        bin[off..off + 4].copy_from_slice(&val.to_le_bytes());
    }
}

/// 퍼즐 텍스트 전체 패치 적용.
#[allow(dead_code)]
pub fn apply_nazo_text_patches(
    bin: &mut [u8],
    encoding: &FontNazoEncoding,
    translations_dir: &Path,
) -> Result<()> {
    let json_path = translations_dir.join("nazo_puyo_text.json");
    if !json_path.exists() {
        println!("  nazo_puyo_text.json 없음 — 퍼즐 텍스트 패치 건너뜀");
        return Ok(());
    }
    let raw = std::fs::read_to_string(&json_path)
        .context("nazo_puyo_text.json 읽기 실패")?;
    let json: serde_json::Value = serde_json::from_str(&raw)
        .context("nazo_puyo_text.json 파싱 실패")?;

    println!("\n퍼즐 텍스트(なぞぷよ) 한글 패치...");

    // D 라벨 패치 ("問題" → "문제")
    let d_patched = patch_d_label(bin, encoding, &json)?;

    // F 배열 패치
    let f_patched = patch_f0_array(
        bin, F_OFFSET, F_SLOTS, &json["F_particles"], encoding, "F",
    )?;

    // H 배열 패치
    let h_patched = patch_f0_array(
        bin, H_OFFSET, H_SLOTS, &json["H_dialogue"], encoding, "H",
    )?;

    println!("  D: {}, F: {}개, H: {}개 패치 완료",
        if d_patched { "문제" } else { "건너뜀" }, f_patched, h_patched);

    Ok(())
}

// ─── SH-4 훅 패치 적용 ─────────────────────────────────────────────

/// Dead code 영역 상수 (hook data + code cave)
/// 향후 SH-4 코드 케이브 구현에 필요
#[allow(dead_code)]
const CAVE_FILE: usize = 0x0D1C98;
#[allow(dead_code)]
const CAVE_RAM: u32 = crate::patch::sh4::RAM_BASE + CAVE_FILE as u32;
#[allow(dead_code)]
const CAVE_END: usize = 0x0D3C80; // JP 폴백 라우터 시작 (상한)

/// S8 복귀 주소 (hook code → S8 첫 명령어)
/// RAM 0x8C07890A
#[allow(dead_code)]
const S8_RETURN: u32 = 0x8C07890A;

/// S7 시작 (hook point): 여기서 코드 케이브로 JMP
/// RAM 0x8C07864E → file offset = RAM - 0x8C010000
#[allow(dead_code)]
const HOOK_POINT_FILE: usize = 0x06864E;

/// 퍼즐 텍스트 in-place 패치 적용.
///
/// 조건행(line2): 원래 코드 + pinned slots가 처리 (연쇄/동시/색 등)
/// 대사행(line3): H 테이블 in-place 패치 (22×3×7 u32 고정 블록)
/// 대사 길이: G 테이블 in-place 패치
/// 문제 라벨: D 패치 ("問題" → "문제")
pub fn apply_nazo_hook(
    bin: &mut [u8],
    encoding: &FontNazoEncoding,
    translations_dir: &Path,
) -> Result<()> {
    let json_path = translations_dir.join("nazo_puyo_text.json");
    if !json_path.exists() {
        println!("  nazo_puyo_text.json 없음 — 퍼즐 텍스트 패치 건너뜀");
        return Ok(());
    }

    println!("\n퍼즐 텍스트 in-place 패치...");

    let raw = std::fs::read_to_string(&json_path)
        .context("nazo_puyo_text.json 읽기 실패")?;
    let json: serde_json::Value = serde_json::from_str(&raw)
        .context("nazo_puyo_text.json 파싱 실패")?;

    // 1. D 라벨 패치 ("問題" → "문제")
    let d_patched = patch_d_label(bin, encoding, &json)?;
    println!("  D 라벨: {}", if d_patched { "문제" } else { "건너뜀" });

    // 2. H 테이블 in-place 패치 (대사 셀)
    let entries_arr = json["entries"].as_array()
        .context("nazo_puyo_text.json: entries가 배열이 아님")?;
    let h_patched = patch_h_table_inplace(bin, entries_arr, encoding)?;
    println!("  H 테이블: {}개 대사 패치", h_patched);

    // 3. G 테이블 in-place 패치 (대사 길이)
    patch_g_table_inplace(bin, entries_arr, encoding)?;
    println!("  G 테이블: 길이 갱신");

    // 4. F 배열 클리어 — 조사(に/して 등) garbled 제거
    // F의 히라가나 셀이 KO FONTNAZO에서 랜덤 한글로 표시되므로
    // 전부 0xF0(공백 sentinel)으로 클리어
    for i in 0..F_SLOTS {
        let off = F_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&SEP.to_le_bytes());
    }
    println!("  F 배열: {}슬롯 클리어 (조사 garbled 제거)", F_SLOTS);

    Ok(())
}

// ─── H/G 테이블 in-place 패치 (대사 → S10이 로드) ────────────────

/// H 테이블 상수
const H_TABLE_OFFSET: usize = 0x0F5798;
const H_ENTRY_STRIDE: usize = 84;  // 3 modes × 28 bytes
const H_MODE_STRIDE: usize = 28;   // 7 × u32
const H_CELLS_PER_MODE: usize = 7;

/// G 테이블 상수
const G_TABLE_OFFSET: usize = 0x0F5690;

/// H 테이블 in-place 패치 — 대사 셀을 KO 인코딩으로 교체.
///
/// H 테이블: 22 entries × 3 modes × 7 u32 per mode = 462 u32 (1848B).
/// 각 mode 슬롯에 ko_line3 셀을 u32 LE로 기록, 남은 슬롯은 0xF0(sentinel).
fn patch_h_table_inplace(
    bin: &mut [u8],
    entries: &[serde_json::Value],
    encoding: &FontNazoEncoding,
) -> Result<usize> {
    let mut patched = 0;
    for entry in entries {
        let r12 = entry["r12"].as_u64()
            .context("H 테이블 패치: r12 누락")? as usize;
        let mode = entry["mode"].as_u64()
            .context("H 테이블 패치: mode 누락")? as usize;
        let ko_line3 = entry["ko_line3"].as_str().unwrap_or("");

        if ko_line3.is_empty() { continue; }

        let cells = encode_nazo_cells(ko_line3, encoding)
            .with_context(|| format!("H 테이블 line3 인코딩 실패: '{}'", ko_line3))?;
        anyhow::ensure!(
            cells.len() <= H_CELLS_PER_MODE,
            "H 테이블 line3 셀 초과: {} > {} ('{}')", cells.len(), H_CELLS_PER_MODE, ko_line3
        );

        let base = H_TABLE_OFFSET + r12 * H_ENTRY_STRIDE + (mode - 1) * H_MODE_STRIDE;
        for (i, &cell) in cells.iter().enumerate() {
            let off = base + i * 4;
            bin[off..off + 4].copy_from_slice(&(cell as u32).to_le_bytes());
        }
        // 남은 슬롯 F0 sentinel 패딩
        for i in cells.len()..H_CELLS_PER_MODE {
            let off = base + i * 4;
            bin[off..off + 4].copy_from_slice(&0xF0u32.to_le_bytes());
        }
        patched += 1;
    }
    Ok(patched)
}

/// G 테이블 in-place 패치 — 대사 길이를 KO 셀 수로 갱신.
///
/// G 테이블: 66 u32 (264B). 각 값 = 해당 mode의 대사 셀 수.
/// 인덱싱: g_idx = r12 * 3 + (mode - 1).
fn patch_g_table_inplace(
    bin: &mut [u8],
    entries: &[serde_json::Value],
    encoding: &FontNazoEncoding,
) -> Result<()> {
    for entry in entries {
        let r12 = entry["r12"].as_u64()
            .context("G 테이블 패치: r12 누락")? as usize;
        let mode = entry["mode"].as_u64()
            .context("G 테이블 패치: mode 누락")? as usize;
        let ko_line3 = entry["ko_line3"].as_str().unwrap_or("");

        let g_idx = r12 * 3 + (mode - 1);
        let new_g = if ko_line3.is_empty() {
            0u32
        } else {
            encode_nazo_cells(ko_line3, encoding)
                .with_context(|| format!("G 테이블 line3 인코딩 실패: '{}'", ko_line3))?
                .len() as u32
        };

        let off = G_TABLE_OFFSET + g_idx * 4;
        bin[off..off + 4].copy_from_slice(&new_g.to_le_bytes());
    }
    Ok(())
}

/// D 라벨 패치 (2셀 고정).
fn patch_d_label(
    bin: &mut [u8],
    encoding: &FontNazoEncoding,
    json: &serde_json::Value,
) -> Result<bool> {
    let ko = match json["D_label"]["ko"].as_str() {
        Some(s) if !s.is_empty() => s,
        _ => return Ok(false),
    };
    let cells = encode_nazo_cells(ko, encoding)
        .with_context(|| format!("D 라벨 인코딩 실패: '{}'", ko))?;
    anyhow::ensure!(cells.len() == 2,
        "D 라벨 '{}' = {}셀 (2셀 필요)", ko, cells.len());
    for (i, &cell) in cells.iter().enumerate() {
        let off = D_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&(cell as u32).to_le_bytes());
    }
    Ok(true)
}

/// F0-구분 배열을 JSON 엔트리 기반으로 패치.
///
/// JSON 엔트리의 `id` 필드(예: "F_038")에서 원본 인덱스를 추출하여
/// 해당 엔트리의 셀을 KO 인코딩으로 교체한다.
/// 빈 엔트리(F0 구분자만)는 유지. 총 슬롯 수 불변.
#[allow(dead_code)]
fn patch_f0_array(
    bin: &mut [u8],
    offset: usize,
    slot_count: usize,
    json_section: &serde_json::Value,
    encoding: &FontNazoEncoding,
    label: &str,
) -> Result<usize> {
    // 1. 원본 F0 구조 파싱
    let mut entries = parse_f0_structure(bin, offset, slot_count);

    // 2. JSON 엔트리에서 KO 셀 매핑
    let json_entries = json_section["entries"].as_array()
        .context(format!("{} entries가 배열이 아님", label))?;

    let mut patched = 0usize;
    for je in json_entries {
        let id = je["id"].as_str().unwrap_or("");
        let ko = je["ko"].as_str().unwrap_or("");
        if ko.is_empty() { continue; }

        // ID → 원본 인덱스: "F_038" → 38
        let idx: usize = id.split('_').next_back()
            .and_then(|s| s.parse().ok())
            .ok_or_else(|| anyhow::anyhow!("{} ID 파싱 실패: '{}'", label, id))?;

        anyhow::ensure!(idx < entries.len(),
            "{} 인덱스 초과: {} >= {} (원본 엔트리 수)", label, idx, entries.len());

        let ko_cells = encode_nazo_cells(ko, encoding)
            .with_context(|| format!("{} 인코딩 실패: {} = '{}'", label, id, ko))?;

        entries[idx] = ko_cells;
        patched += 1;
    }

    // 3. 직렬화 + 기록
    let stream = serialize_f0_entries(&entries, slot_count)
        .with_context(|| format!("{} 배열 직렬화 실패", label))?;
    write_u32_stream(bin, offset, &stream);

    Ok(patched)
}

/// nazo_puyo_text.json에서 KO 한글 문자를 수집.
pub fn collect_ko_chars(translations_dir: &Path) -> Result<Vec<char>> {
    let json_path = translations_dir.join("nazo_puyo_text.json");
    if !json_path.exists() {
        return Ok(Vec::new());
    }
    let raw = std::fs::read_to_string(&json_path)
        .context("nazo_puyo_text.json 읽기 실패")?;
    let json: serde_json::Value = serde_json::from_str(&raw)
        .context("nazo_puyo_text.json 파싱 실패")?;

    let mut chars = Vec::new();
    let mut seen = std::collections::HashSet::new();

    let mut collect = |text: &str| {
        for ch in text.chars() {
            if ('\u{AC00}'..='\u{D7A3}').contains(&ch) && seen.insert(ch) {
                chars.push(ch);
            }
        }
    };

    // D 라벨
    if let Some(ko) = json["D_label"]["ko"].as_str() {
        collect(ko);
    }
    // entries (ko_line2, ko_line3)
    if let Some(entries) = json["entries"].as_array() {
        for entry in entries {
            if let Some(ko) = entry["ko_line2"].as_str() {
                collect(ko);
            }
            if let Some(ko) = entry["ko_line3"].as_str() {
                collect(ko);
            }
        }
    }
    Ok(chars)
}

// ─── SH-4 코드 케이브 (퍼즐 렌더러 S7 대체) ─────────────────────────

use crate::sh4::ProgramAssembler;
use crate::sh4::{Instruction, Register};

/// 퍼즐 렌더러(sub_8C078260) S7 대체 코드 케이브 생성.
///
/// S8은 R7+R11 셀을 한 패스로 렌더. hook이 line2(조건)+line3(대사)
/// 모두 R14에 기록하고, R10 색상 버퍼도 직접 채운다.
///
/// # 레지스터 계약 (hook entry)
/// - R12: tier (0-21), R9: 10, R13: 0 — 보존 필수
/// - R14: 렌더 버퍼(SP+0x70), R10: 색상 버퍼(SP+0x54) — 보존 필수
/// - SP\[1\](4B): mode(1-3), SP\[3\](12B): puzzle_value
/// - SP+0x0D2C: digit lookup C array (u32 × 10)
///
/// # S8 기대값
/// - R7: condition 셀 수 (digits + line2), R11: dialogue 셀 수 (line3)
/// - R14[0..R7-1]: condition 셀(u32 LE), R14[R7..R7+R11-1]: dialogue 셀
/// - R10[0..R7-1]: mode color, R10[R7..R7+R11-1]: white (0xFFFFFFFF)
/// - SP[16]: (mode-1)*4 — S10이 G/H 테이블 인덱싱에 사용
#[allow(dead_code)]
pub fn generate_hook_code(
    cave_addr: u32,
    table_addr: u32,
    cells_addr: u32,
    s8_return_addr: u32,
) -> Result<Vec<u8>> {
    use Instruction::*;

    let r0 = Register::R0;
    let r1 = Register::R1;
    let r2 = Register::R2;
    let r3 = Register::R3;
    let r4 = Register::R4;
    let r5 = Register::R5;
    let r6 = Register::R6;
    let r7 = Register::R7;
    let r9 = Register::R9;
    let r10 = Register::R10;
    let r11 = Register::R11;
    let r12 = Register::R12;
    let r14 = Register::R14;
    let r15 = Register::R15;

    let mut a = ProgramAssembler::new(cave_addr);

    // ═══ 1. idx = R12*3 + (mode-1) ═══
    a.emit(MovReg { rm: r12, rn: r0 });        // R0 = tier
    a.emit(Add { rm: r0, rn: r0 });            // R0 = tier*2
    a.emit(Add { rm: r12, rn: r0 });           // R0 = tier*3
    a.emit(MovLDispLoad { disp: 1, rm: r15, rn: r1 }); // R1 = SP[4] = mode
    a.emit(AddImm { imm: -1, rn: r1 });        // R1 = mode-1
    a.emit(Add { rm: r1, rn: r0 });            // R0 = idx

    // ═══ 2. 엔트리 로드: entry = table[idx*8] ═══
    a.emit(MovReg { rm: r0, rn: r1 });         // R1 = idx
    a.emit(Shll { rn: r1 });                   // R1 = idx*2
    a.emit(Shll2 { rn: r1 });                  // R1 = idx*8
    a.load_long_literal(table_addr, r2);              // R2 = table_addr
    a.emit(Add { rm: r1, rn: r2 });            // R2 = &entry[idx]

    // 엔트리 필드 읽기 (line2 + line3 모두)
    // entry layout: [0:2] line2_offset(u16), [2] line2_len(u8), [3] line3_len(u8), [4:6] line3_offset(u16)
    a.emit(MovWLoad { rm: r2, rn: r3 });       // R3 = line2_offset (u16, sign-ext)
    a.emit(MovImm { imm: 2, rn: r0 });
    a.emit(MovBR0LoadIndexed { rm: r2, rn: r4 }); // R4 = line2_len (i8, ≤7 → sign OK)
    a.emit(ExtuB { rm: r4, rn: r4 });          // zero-extend
    a.emit(MovImm { imm: 3, rn: r0 });
    a.emit(MovBR0LoadIndexed { rm: r2, rn: r6 }); // R6 = line3_len (i8)
    a.emit(ExtuB { rm: r6, rn: r6 });          // zero-extend → R6 = line3_len (survives until section 5)
    a.emit(MovImm { imm: 4, rn: r0 });
    a.emit(MovWR0LoadIndexed { rm: r2, rn: r11 }); // R11 = line3_offset (i16, sign-ext)
    a.emit(ExtuW { rm: r11, rn: r11 });        // zero-extend → R11 = line3_offset (survives until section 5)

    // ═══ 3. 숫자(digit) 처리 ═══
    // puzzle_value = SP[12] (byte offset 12 = disp 3 in u32 terms)
    a.emit(MovLDispLoad { disp: 3, rm: r15, rn: r1 }); // R1 = puzzle_value

    // R5 = digit write position in R14 buffer (0-based cell index)
    a.emit(MovImm { imm: 0, rn: r5 });

    // Check if puzzle_value >= 10 (2 digits)
    a.emit(CmpGe { rm: r9, rn: r1 });          // T = (R1 >= R9) = (puzzle_value >= 10)
    a.bf("one_digit");

    // ─── 2-digit path ───
    // Tens digit: R1 / 10 via subtract loop
    // R7 = tens counter, R0 = working copy
    a.emit(MovImm { imm: 0, rn: r7 });         // R7 = 0 (tens)
    a.emit(MovReg { rm: r1, rn: r0 });         // R0 = puzzle_value

    a.label("div_loop");
    a.emit(Sub { rm: r9, rn: r0 });            // R0 -= 10
    a.emit(CmpPz { rn: r0 });                  // T = (R0 >= 0)
    a.bf("div_done");
    a.emit(AddImm { imm: 1, rn: r7 });         // tens++
    a.bra("div_loop");
    a.nop();                                    // delay slot

    a.label("div_done");
    a.emit(Add { rm: r9, rn: r0 });            // R0 = ones digit (restore)
    // R7 = tens digit, R0 = ones digit

    // Save ones digit to R1 for later
    a.emit(MovReg { rm: r0, rn: r1 });         // R1 = ones

    // Write tens digit: C_array[tens] → R14[0]
    // C_array at SP+0x0D2C: each entry is u32
    // R0 = R7(tens) * 4
    a.emit(MovReg { rm: r7, rn: r0 });         // R0 = tens
    a.emit(Shll2 { rn: r0 });                  // R0 = tens*4
    a.load_word_literal(0x0D2C, r2);                  // R2 = 0x0D2C (offset)
    a.emit(ExtsW { rm: r2, rn: r2 });          // sign-extend (0x0D2C=3372, fits i16)
    a.emit(Add { rm: r15, rn: r2 });           // R2 = SP + 0x0D2C = C_array base
    a.emit(Add { rm: r2, rn: r0 });            // R0 = &C_array[tens]
    a.emit(MovLLoad { rm: r0, rn: r0 });       // R0 = C_array[tens]
    a.emit(MovLStore { rm: r0, rn: r14 });     // R14[0] = tens_cell

    // Write ones digit: C_array[ones] → R14[1]
    a.emit(MovReg { rm: r1, rn: r0 });         // R0 = ones
    a.emit(Shll2 { rn: r0 });                  // R0 = ones*4
    a.emit(Add { rm: r2, rn: r0 });            // R0 = &C_array[ones]
    a.emit(MovLLoad { rm: r0, rn: r0 });       // R0 = C_array[ones]
    a.emit(MovLDispStore { disp: 1, rm: r0, rn: r14 }); // R14[4] = ones_cell

    a.emit(MovImm { imm: 2, rn: r5 });         // R5 = 2 (digit count)
    a.bra("digits_done");
    a.nop();

    // ─── 1-digit path ───
    a.label("one_digit");
    // R1 = puzzle_value (0-9)
    a.emit(MovReg { rm: r1, rn: r0 });         // R0 = digit
    a.emit(Shll2 { rn: r0 });                  // R0 = digit*4
    a.load_word_literal(0x0D2C, r2);                  // R2 = 0x0D2C
    a.emit(ExtsW { rm: r2, rn: r2 });
    a.emit(Add { rm: r15, rn: r2 });           // R2 = C_array base
    a.emit(Add { rm: r2, rn: r0 });            // R0 = &C_array[digit]
    a.emit(MovLLoad { rm: r0, rn: r0 });       // R0 = C_array[digit]
    a.emit(MovLStore { rm: r0, rn: r14 });     // R14[0] = digit_cell

    a.emit(MovImm { imm: 1, rn: r5 });         // R5 = 1 (digit count)

    // ═══ 4. line2 셀 복사: cell_data[line2_offset..] → R14[digits..] ═══
    a.label("digits_done");
    // R3 = line2_offset, R4 = line2_len, R5 = digit_count
    // R6 = line3_len (preserved), R11 = line3_offset (preserved)
    // R14 = render buffer base
    // 대상 시작: R14 + R5*4

    a.load_long_literal(cells_addr, r2);              // R2 = cells_addr base
    a.emit(ExtsW { rm: r3, rn: r3 });          // R3 sign-extend (line2_offset, ≤ ~600)
    a.emit(Add { rm: r3, rn: r2 });            // R2 = &cell_data[line2_offset]

    // R7 = write offset = R5 * 4 (digit_count * sizeof(u32))
    a.emit(MovReg { rm: r5, rn: r7 });
    a.emit(Shll2 { rn: r7 });                  // R7 = R5 * 4

    // R1 = loop counter = line2_len
    a.emit(MovReg { rm: r4, rn: r1 });
    a.emit(CmpPl { rn: r1 });                  // T = (R1 > 0)
    a.bf("line2_done");

    a.label("line2_loop");
    a.emit(MovBLoad { rm: r2, rn: r0 });       // R0 = *cell_src (sign-ext byte)
    a.emit(ExtuB { rm: r0, rn: r0 });          // R0 = zero-ext byte
    a.emit(MovReg { rm: r14, rn: r3 });        // R3 = R14 (buffer base)
    a.emit(Add { rm: r7, rn: r3 });            // R3 = dest addr
    a.emit(MovLStore { rm: r0, rn: r3 });      // *dest = cell_value

    a.emit(AddImm { imm: 1, rn: r2 });         // cell_src++
    a.emit(AddImm { imm: 4, rn: r7 });         // write_offset += 4
    a.emit(Dt { rn: r1 });                     // R1--; T = (R1 == 0)
    a.bf("line2_loop");

    a.label("line2_done");
    // R7 = digit_count + line2_len → condition cell count
    a.emit(Add { rm: r4, rn: r5 });            // R5 = digit_count + line2_len
    a.emit(MovReg { rm: r5, rn: r7 });         // R7 = condition cell count

    // ═══ 5. line3 셀 복사: cell_data[line3_offset..] → R14[R7..] ═══
    // R6 = line3_len, R11 = line3_offset (loaded in section 2)
    // R7 = condition cell count (byte offset into R14 = R7*4, already in R7_bytes below)

    a.load_long_literal(cells_addr, r2);              // R2 = cells_addr base
    a.emit(ExtsW { rm: r11, rn: r11 });        // sign-extend line3_offset
    a.emit(Add { rm: r11, rn: r2 });           // R2 = &cell_data[line3_offset]

    // R3 = write byte offset = R7 * 4
    a.emit(MovReg { rm: r7, rn: r3 });
    a.emit(Shll2 { rn: r3 });                  // R3 = R7 * 4

    // R1 = loop counter = line3_len
    a.emit(MovReg { rm: r6, rn: r1 });
    a.emit(CmpPl { rn: r1 });                  // T = (R1 > 0)
    a.bf("line3_done");

    a.label("line3_loop");
    a.emit(MovBLoad { rm: r2, rn: r0 });       // R0 = *cell_src (sign-ext byte)
    a.emit(ExtuB { rm: r0, rn: r0 });          // R0 = zero-ext byte
    a.emit(MovReg { rm: r14, rn: r4 });        // R4 = R14 (buffer base)
    a.emit(Add { rm: r3, rn: r4 });            // R4 = dest addr
    a.emit(MovLStore { rm: r0, rn: r4 });      // *dest = cell_value

    a.emit(AddImm { imm: 1, rn: r2 });         // cell_src++
    a.emit(AddImm { imm: 4, rn: r3 });         // write_offset += 4
    a.emit(Dt { rn: r1 });                     // R1--; T = (R1 == 0)
    a.bf("line3_loop");

    a.label("line3_done");
    // R11 = line3_len (dialogue cell count for S8)
    a.emit(MovReg { rm: r6, rn: r11 });        // R11 = line3_len

    // ═══ 6. 색상 버퍼 설정 ═══
    // R10 = color buffer base (S6가 R10[0..6]에 mode color 기록 완료)
    // R10[0..R7-1] = mode color, R10[R7..R7+R11-1] = white (0xFFFFFFFF)

    // R0 = mode_color (S6가 R10[0]에 기록한 값)
    a.emit(MovLLoad { rm: r10, rn: r0 });      // R0 = R10[0] = mode_color

    // ─── mode color fill: R10[0..R7-1] ───
    a.emit(MovReg { rm: r10, rn: r2 });        // R2 = color write ptr
    a.emit(MovReg { rm: r7, rn: r1 });         // R1 = R7 (condition count)
    a.emit(CmpPl { rn: r1 });                  // T = (R1 > 0)
    a.bf("mode_color_done");

    a.label("mode_color_loop");
    a.emit(MovLStore { rm: r0, rn: r2 });      // *R2 = mode_color
    a.emit(AddImm { imm: 4, rn: r2 });         // R2 += 4
    a.emit(Dt { rn: r1 });                     // R1--; T = (R1 == 0)
    a.bf("mode_color_loop");

    a.label("mode_color_done");

    // ─── white color fill: R10[R7..R7+R11-1] ───
    // R2 = already points to R10 + R7*4 after mode_color loop
    a.emit(MovImm { imm: -1, rn: r0 });        // R0 = 0xFFFFFFFF (white)
    a.emit(MovReg { rm: r11, rn: r1 });        // R1 = R11 (dialogue count)
    a.emit(CmpPl { rn: r1 });                  // T = (R1 > 0)
    a.bf("white_color_done");

    a.label("white_color_loop");
    a.emit(MovLStore { rm: r0, rn: r2 });      // *R2 = 0xFFFFFFFF
    a.emit(AddImm { imm: 4, rn: r2 });         // R2 += 4
    a.emit(Dt { rn: r1 });                     // R1--; T = (R1 == 0)
    a.bf("white_color_loop");

    a.label("white_color_done");

    // ═══ 7. SP[16] = (mode-1)*4 — S10 G/H 인덱싱에 필요 ═══
    a.emit(MovLDispLoad { disp: 1, rm: r15, rn: r0 }); // R0 = SP[4] = mode
    a.emit(AddImm { imm: -1, rn: r0 });        // R0 = mode-1
    a.emit(Shll2 { rn: r0 });                  // R0 = (mode-1)*4
    a.emit(MovLDispStore { disp: 4, rm: r0, rn: r15 }); // SP[16] = R0

    // ═══ 8. S8로 점프 ═══
    // R7 = condition cells, R11 = dialogue cells
    // S8 첫 명령: ADD R7, R11 → total = R7 + R11
    // S8이 total 셀을 한 패스로 렌더
    a.load_long_literal(s8_return_addr, r0);
    a.emit(Jmp { rm: r0 });
    a.nop();                                    // delay slot

    a.finish()
        .context("퍼즐 훅 코드 케이브 어셈블 실패")
}

// ─── 훅 데이터 테이블 (퍼즐 렌더러 훅용) ───────────────────────────

/// 훅 엔트리 크기 (8 bytes)
#[allow(dead_code)]
const HOOK_ENTRY_SIZE: usize = 8;
/// 총 엔트리 수 (22 캐릭터 티어 × 3 모드)
#[allow(dead_code)]
const HOOK_ENTRY_COUNT: usize = 66;

/// 퍼즐 렌더러 훅이 참조하는 직렬화된 바이너리 데이터.
///
/// sub_8C078260 훅이 ROM에서 직접 읽는 2개 테이블:
/// - `entry_table`: 66 × 8B 고정 크기 인덱스
/// - `cell_data`: 가변 길이 FONTNAZO 셀 인덱스 팩
#[allow(dead_code)]
pub struct NazoHookData {
    /// 66 entries × 8 bytes = 528 bytes
    pub entry_table: Vec<u8>,
    /// Packed cell data (variable length, ~600 bytes)
    pub cell_data: Vec<u8>,
}

/// 단일 훅 엔트리를 8바이트 LE로 직렬화.
#[allow(dead_code)]
fn serialize_hook_entry(
    line2_offset: u16,
    line2_len: u8,
    line3_len: u8,
    line3_offset: u16,
) -> [u8; HOOK_ENTRY_SIZE] {
    let mut buf = [0u8; HOOK_ENTRY_SIZE];
    buf[0..2].copy_from_slice(&line2_offset.to_le_bytes());
    buf[2] = line2_len;
    buf[3] = line3_len;
    buf[4..6].copy_from_slice(&line3_offset.to_le_bytes());
    // buf[6..8] = _pad = 0
    buf
}

/// nazo_puyo_text.json을 읽어 훅용 바이너리 데이터 테이블 생성.
///
/// JSON `entries` 배열(66개)을 순회하며 ko_line2/ko_line3를
/// FONTNAZO 셀 인덱스로 인코딩, entry_table + cell_data를 생성한다.
#[allow(dead_code)]
pub fn build_hook_data(
    translations_dir: &Path,
    encoding: &FontNazoEncoding,
) -> Result<NazoHookData> {
    let json_path = translations_dir.join("nazo_puyo_text.json");
    let raw = std::fs::read_to_string(&json_path)
        .context("nazo_puyo_text.json 읽기 실패")?;
    let json: serde_json::Value = serde_json::from_str(&raw)
        .context("nazo_puyo_text.json 파싱 실패")?;

    let json_entries = json["entries"].as_array()
        .context("nazo_puyo_text.json: entries가 배열이 아님")?;

    anyhow::ensure!(
        json_entries.len() == HOOK_ENTRY_COUNT,
        "nazo_puyo_text.json: entries 수 불일치 ({} != {})",
        json_entries.len(), HOOK_ENTRY_COUNT
    );

    let mut entry_table = Vec::with_capacity(HOOK_ENTRY_COUNT * HOOK_ENTRY_SIZE);
    let mut cell_data: Vec<u8> = Vec::new();

    for (i, je) in json_entries.iter().enumerate() {
        let id = je["id"].as_str().unwrap_or("?");
        let ko_line2 = je["ko_line2"].as_str().unwrap_or("");
        let ko_line3 = je["ko_line3"].as_str().unwrap_or("");

        // 인코딩
        let line2_cells = if ko_line2.is_empty() {
            Vec::new()
        } else {
            encode_nazo_cells(ko_line2, encoding)
                .with_context(|| format!("entry[{}] {} line2 인코딩 실패: '{}'", i, id, ko_line2))?
        };
        let line3_cells = if ko_line3.is_empty() {
            Vec::new()
        } else {
            encode_nazo_cells(ko_line3, encoding)
                .with_context(|| format!("entry[{}] {} line3 인코딩 실패: '{}'", i, id, ko_line3))?
        };

        // 길이 제한 검증
        anyhow::ensure!(
            line2_cells.len() <= 7,
            "entry[{}] {} line2 셀 초과: {} > 7 ('{}')", i, id, line2_cells.len(), ko_line2
        );
        anyhow::ensure!(
            line3_cells.len() <= 7,
            "entry[{}] {} line3 셀 초과: {} > 7 ('{}')", i, id, line3_cells.len(), ko_line3
        );

        // cell_data에 추가, 오프셋 기록
        let line2_offset = if line2_cells.is_empty() {
            0u16
        } else {
            let off = cell_data.len() as u16;
            cell_data.extend_from_slice(&line2_cells);
            off
        };

        let line3_offset = if line3_cells.is_empty() {
            0u16
        } else {
            let off = cell_data.len() as u16;
            cell_data.extend_from_slice(&line3_cells);
            off
        };

        let entry_bytes = serialize_hook_entry(
            line2_offset,
            line2_cells.len() as u8,
            line3_cells.len() as u8,
            line3_offset,
        );
        entry_table.extend_from_slice(&entry_bytes);
    }

    println!(
        "  퍼즐 훅 데이터: entry_table {}B, cell_data {}B",
        entry_table.len(), cell_data.len()
    );

    Ok(NazoHookData {
        entry_table,
        cell_data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn test_encoding() -> FontNazoEncoding {
        let mut enc = FontNazoEncoding {
            char_to_slot: HashMap::new(),
            slot_chars: vec![None; 256],
            hangul_capacity: 0,
        };
        // 테스트용 한글 매핑
        for (i, ch) in "문제지워봐라보자간다줘연쇄해색개동시에할수있어하는거야".chars().enumerate() {
            enc.char_to_slot.insert(ch, (i + 1) as u16);
            enc.slot_chars[i + 1] = Some(ch);
        }
        enc
    }

    #[test]
    fn test_encode_nazo_cells() {
        let enc = test_encoding();
        let cells = encode_nazo_cells("문제", &enc).unwrap();
        assert_eq!(cells, vec![1, 2]); // 문=1, 제=2

        let cells = encode_nazo_cells("지워！", &enc).unwrap();
        assert_eq!(cells, vec![3, 4, CELL_EXCLAIM]);
    }

    #[test]
    fn test_encode_special_chars() {
        let enc = test_encoding();
        let cells = encode_nazo_cells("？！～ー,", &enc).unwrap();
        assert_eq!(cells, vec![172, 173, 180, 178, 183]);
    }

    #[test]
    fn test_serialize_f0_entries() {
        let entries = vec![
            vec![1, 2, 3],
            vec![],         // 빈 엔트리
            vec![4, 5],
        ];
        let stream = serialize_f0_entries(&entries, 10).unwrap();
        // [1,2,3,F0, F0, 4,5,F0, F0,F0]
        assert_eq!(stream, vec![1, 2, 3, 0xF0, 0xF0, 4, 5, 0xF0, 0xF0, 0xF0]);
    }

    #[test]
    fn test_serialize_overflow() {
        let entries = vec![vec![1, 2, 3, 4, 5]];
        let result = serialize_f0_entries(&entries, 4);
        assert!(result.is_err(), "슬롯 초과 시 에러");
    }

    #[test]
    fn test_parse_f0_roundtrip() {
        // 원본 스트림 생성
        let orig = vec![
            1u32, 2, 3, SEP,  // entry 0: [1,2,3]
            SEP,               // entry 1: []
            4, 5, SEP,         // entry 2: [4,5]
        ];
        let mut bin = vec![0u8; orig.len() * 4];
        for (i, &v) in orig.iter().enumerate() {
            bin[i * 4..(i + 1) * 4].copy_from_slice(&v.to_le_bytes());
        }

        let entries = parse_f0_structure(&bin, 0, orig.len());
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[0], vec![1, 2, 3]);
        assert_eq!(entries[1], Vec::<u8>::new());
        assert_eq!(entries[2], vec![4, 5]);

        // 라운드트립
        let stream = serialize_f0_entries(&entries, orig.len()).unwrap();
        assert_eq!(stream, orig);
    }

    // ─── 훅 데이터 테이블 테스트 ───────────────────────────

    #[test]
    fn test_serialize_nazo_entry() {
        // 기본 엔트리 직렬화
        let buf = serialize_hook_entry(0x0010, 3, 5, 0x0020);
        assert_eq!(buf.len(), 8);
        // line2_offset = 0x0010 LE
        assert_eq!(buf[0], 0x10);
        assert_eq!(buf[1], 0x00);
        // line2_len = 3
        assert_eq!(buf[2], 3);
        // line3_len = 5
        assert_eq!(buf[3], 5);
        // line3_offset = 0x0020 LE
        assert_eq!(buf[4], 0x20);
        assert_eq!(buf[5], 0x00);
        // _pad = 0
        assert_eq!(buf[6], 0);
        assert_eq!(buf[7], 0);
    }

    #[test]
    fn test_serialize_nazo_entry_empty() {
        // 빈 엔트리 (line2/line3 모두 없음)
        let buf = serialize_hook_entry(0, 0, 0, 0);
        assert_eq!(buf, [0u8; 8]);
    }

    #[test]
    fn test_serialize_nazo_entry_large_offset() {
        // u16 범위 경계 테스트
        let buf = serialize_hook_entry(0xFFFF, 7, 7, 0x1234);
        assert_eq!(u16::from_le_bytes([buf[0], buf[1]]), 0xFFFF);
        assert_eq!(buf[2], 7);
        assert_eq!(buf[3], 7);
        assert_eq!(u16::from_le_bytes([buf[4], buf[5]]), 0x1234);
    }

    #[test]
    fn test_build_hook_data_structure() {
        let enc = test_encoding();

        // 66개 엔트리 JSON 생성 (테스트용 미니 데이터)
        let mut entries = Vec::new();
        for tier in 0..22 {
            for mode in 1..=3 {
                let (line2, line3) = if tier == 0 && mode == 1 {
                    // 첫 번째 엔트리: 일반 텍스트
                    ("연쇄".to_string(), "해봐！".to_string())
                } else if tier == 11 && mode == 1 {
                    // 빈 line3 (H[11][1] 케이스)
                    ("연쇄".to_string(), String::new())
                } else {
                    // 나머지: 간단한 텍스트
                    ("색".to_string(), "해봐".to_string())
                };
                entries.push(serde_json::json!({
                    "id": format!("H[{}][{}]", tier, mode),
                    "r12": tier,
                    "mode": mode,
                    "ko_line2": line2,
                    "ko_line3": line3,
                }));
            }
        }
        let json_data = serde_json::json!({
            "D_label": { "ko": "문제" },
            "entries": entries,
        });

        // 임시 디렉토리에 JSON 쓰기
        let tmp = tempfile::tempdir().unwrap();
        let json_path = tmp.path().join("nazo_puyo_text.json");
        std::fs::write(&json_path, serde_json::to_string_pretty(&json_data).unwrap()).unwrap();

        let hook_data = build_hook_data(tmp.path(), &enc).unwrap();

        // entry_table 크기 검증: 66 × 8 = 528
        assert_eq!(hook_data.entry_table.len(), 66 * 8);

        // 첫 번째 엔트리 검증: "연쇄" (2셀) + "해봐！" (3셀)
        let e0 = &hook_data.entry_table[0..8];
        let line2_off = u16::from_le_bytes([e0[0], e0[1]]);
        let line2_len = e0[2];
        let line3_len = e0[3];
        let line3_off = u16::from_le_bytes([e0[4], e0[5]]);

        assert_eq!(line2_len, 2, "연쇄 = 2셀");
        assert_eq!(line3_len, 3, "해봐！ = 3셀 (해, 봐, ！)");
        assert_eq!(line2_off, 0, "첫 번째 line2는 cell_data 시작");
        assert_eq!(line3_off, 2, "line3는 line2(2셀) 뒤에");

        // cell_data 내용 검증
        // "연쇄" → [12, 13] (test_encoding에서 연=12, 쇄=13)
        assert_eq!(hook_data.cell_data[0], 12);
        assert_eq!(hook_data.cell_data[1], 13);
        // "해봐！" → [14, 5, 173] (해=14, 봐=5, ！=173)
        assert_eq!(hook_data.cell_data[2], 14);
        assert_eq!(hook_data.cell_data[3], 5);
        assert_eq!(hook_data.cell_data[4], CELL_EXCLAIM);

        // H[11][1] 빈 line3 검증 (엔트리 인덱스 = 11*3 + 0 = 33)
        let e33 = &hook_data.entry_table[33 * 8..34 * 8];
        let e33_line2_len = e33[2];
        let e33_line3_len = e33[3];
        assert_eq!(e33_line2_len, 2, "H[11][1] line2 = 연쇄 (2셀)");
        assert_eq!(e33_line3_len, 0, "H[11][1] line3 = 빈 문자열");
        let e33_line3_off = u16::from_le_bytes([e33[4], e33[5]]);
        assert_eq!(e33_line3_off, 0, "빈 line3 오프셋 = 0");

        // cell_data가 비어있지 않은지 확인
        assert!(!hook_data.cell_data.is_empty());
    }

    #[test]
    fn test_build_hook_data_entry_count_mismatch() {
        let enc = test_encoding();
        let json_data = serde_json::json!({
            "D_label": { "ko": "문제" },
            "entries": [
                { "id": "H[0][1]", "r12": 0, "mode": 1, "ko_line2": "연쇄", "ko_line3": "해봐" }
            ],
        });

        let tmp = tempfile::tempdir().unwrap();
        let json_path = tmp.path().join("nazo_puyo_text.json");
        std::fs::write(&json_path, serde_json::to_string_pretty(&json_data).unwrap()).unwrap();

        let result = build_hook_data(tmp.path(), &enc);
        assert!(result.is_err(), "66개가 아닌 entries는 에러");
    }

    #[test]
    fn test_build_hook_data_line_too_long() {
        let enc = test_encoding();
        // 8셀 초과 line2
        let mut entries = Vec::new();
        for tier in 0..22 {
            for mode in 1..=3 {
                let line2 = if tier == 0 && mode == 1 {
                    "연쇄해봐지워줘라보".to_string() // 9글자 > 7
                } else {
                    "색".to_string()
                };
                entries.push(serde_json::json!({
                    "id": format!("H[{}][{}]", tier, mode),
                    "r12": tier, "mode": mode,
                    "ko_line2": line2, "ko_line3": "해봐",
                }));
            }
        }
        let json_data = serde_json::json!({
            "D_label": { "ko": "문제" },
            "entries": entries,
        });

        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("nazo_puyo_text.json"),
            serde_json::to_string_pretty(&json_data).unwrap(),
        ).unwrap();

        let result = build_hook_data(tmp.path(), &enc);
        assert!(result.is_err(), "line2 > 7셀 시 에러");
    }

    #[test]
    fn test_build_hook_data_all_empty() {
        let enc = test_encoding();
        let mut entries = Vec::new();
        for tier in 0..22 {
            for mode in 1..=3 {
                entries.push(serde_json::json!({
                    "id": format!("H[{}][{}]", tier, mode),
                    "r12": tier, "mode": mode,
                    "ko_line2": "", "ko_line3": "",
                }));
            }
        }
        let json_data = serde_json::json!({
            "D_label": { "ko": "문제" },
            "entries": entries,
        });

        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("nazo_puyo_text.json"),
            serde_json::to_string_pretty(&json_data).unwrap(),
        ).unwrap();

        let hook_data = build_hook_data(tmp.path(), &enc).unwrap();
        assert_eq!(hook_data.entry_table.len(), 66 * 8);
        assert!(hook_data.cell_data.is_empty(), "모든 빈 엔트리 → cell_data 빈");
        // 모든 엔트리가 0으로 채워져야 함
        assert!(hook_data.entry_table.iter().all(|&b| b == 0));
    }

    // ─── 코드 케이브 생성 테스트 ───────────────────────────

    #[test]
    fn test_generate_hook_code() {
        let code = generate_hook_code(
            0x8C0D2000,  // cave_addr
            0x8C0D2100,  // table_addr
            0x8C0D2300,  // cells_addr
            0x8C07890A,  // s8_return
        ).unwrap();
        // 유효한 코드 생성
        assert!(code.len() > 20, "코드 케이브 너무 작음: {}B", code.len());
        assert!(code.len() < 512, "코드 케이브 너무 큼: {}B", code.len());
        // SH-4 명령어 정렬 (2바이트)
        assert_eq!(code.len() % 2, 0, "홀수 바이트 (SH-4 명령어 정렬)");
    }

    #[test]
    fn test_generate_hook_code_contains_return_addr() {
        let s8_addr = 0x8C07890Au32;
        let code = generate_hook_code(
            0x8C0D2000,
            0x8C0D2100,
            0x8C0D2300,
            s8_addr,
        ).unwrap();
        // 리터럴풀에 S8 복귀 주소 포함 확인
        let s8_bytes = s8_addr.to_le_bytes();
        let found = code.windows(4).any(|w| w == s8_bytes);
        assert!(found, "코드에 S8 복귀 주소 0x{:08X} 미발견", s8_addr);
    }

    #[test]
    fn test_generate_hook_code_contains_table_addr() {
        let table_addr = 0x8C0D2100u32;
        let cells_addr = 0x8C0D2300u32;
        let code = generate_hook_code(
            0x8C0D2000,
            table_addr,
            cells_addr,
            0x8C07890A,
        ).unwrap();
        // 리터럴풀에 table/cells 주소 포함
        let found_table = code.windows(4).any(|w| w == table_addr.to_le_bytes());
        let found_cells = code.windows(4).any(|w| w == cells_addr.to_le_bytes());
        assert!(found_table, "table_addr 리터럴 미발견");
        assert!(found_cells, "cells_addr 리터럴 미발견");
    }

    #[test]
    fn test_generate_hook_code_different_addrs() {
        // 다른 주소로도 성공하는지 확인
        let code1 = generate_hook_code(0x8C0D1000, 0x8C0D1200, 0x8C0D1400, 0x8C07890A).unwrap();
        let code2 = generate_hook_code(0x8C0D3000, 0x8C0D3200, 0x8C0D3400, 0x8C07890A).unwrap();
        // 리터럴풀 값만 다르므로 크기는 동일
        assert_eq!(code1.len(), code2.len(), "주소만 다른 경우 코드 크기 동일");
    }
}
