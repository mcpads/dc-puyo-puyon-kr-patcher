//! 1ST_READ.BIN 바이트 단위 diff + chunk 그룹핑.

use super::{BinDiff, DiffChunk, RegionType};
use crate::disasm::AddressSpace;
use crate::sh4;

use crate::addr::RAM_BASE;

/// 알려진 기능 영역 정의.
/// (시작 file offset, 끝 file offset, 라벨)
/// gap_analysis.md + 구현 현황 기반.
const KNOWN_REGIONS: &[(usize, usize, &str)] = &[
    // ── KO 구현 완료 ──
    (0x0C01CC, 0x0C1100, "title_render_engine (KO 구현)"),
    (0x124D00, 0x130000, "story_text (KO 완료)"),
    (0x123000, 0x124D00, "glyph_data (KO 부분)"),

    // ── KO 구현 예정 (블로커: SJIS 렌더러) ──
    (0x0D1400, 0x0D3E00, "sjis_converter"),
    (0x0D3E00, 0x0D4000, "sjis_renderer"),
    (0x0F6BE8, 0x0F8000, "ui_text (Shift-JIS)"),
    (0x0F5200, 0x0F6BE8, "texture_desc"),

    // ── OPTION 관련 ──
    (0x0B0000, 0x0C0000, "option_menu_code"),
    (0x11F800, 0x120000, "option_menu_data"),

    // ── 폰트/이름/비트맵 ──
    (0x0F8000, 0x100000, "ui_misc_gap"),
    (0x100000, 0x11F800, "embedded_bitmap"),
    (0x120000, 0x122700, "name_coords"),
    (0x122700, 0x123000, "char_names"),

    // ── 게임플레이/씬 ──
    (0x000000, 0x065000, "code_early"),
    (0x065000, 0x0B0000, "gameplay"),
    (0x0C1100, 0x0D1400, "misc_code_b"),
    (0x0D8900, 0x0DA000, "opening_data"),
    (0x0DA000, 0x0F5200, "scene_loader"),
    (0x130000, 0x1C0000, "post_data"),
];

/// chunk의 region_type을 코드/데이터로 판별.
/// A 쪽 바이너리의 SH-4 디코딩 결과로 유효 명령어 비율 50% 이상이면 Code.
pub fn annotate_chunks(chunks: &mut [DiffChunk], space: &AddressSpace) {
    for chunk in chunks.iter_mut() {
        if chunk.size < 2 {
            continue;
        }
        chunk.region_type = classify_region(space, chunk.dc_addr, chunk.size);
    }
}

/// chunk에 알려진 영역 라벨을 부여.
pub fn annotate_known_regions(chunks: &mut [DiffChunk]) {
    for chunk in chunks.iter_mut() {
        let offset = chunk.file_offset;
        for &(start, end, label) in KNOWN_REGIONS {
            if offset >= start && offset < end {
                chunk.region_label = Some(label);
                break;
            }
        }
    }
}

fn classify_region(space: &AddressSpace, start: u32, size: usize) -> RegionType {
    let end = start + size as u32;
    let mut total = 0u32;
    let mut valid = 0u32;
    let mut pc = start;
    if !pc.is_multiple_of(2) { pc += 1; }
    while pc + 1 < end {
        if let Some(opcode) = space.read_u16_le(pc) {
            let inst = sh4::classify_game_word(opcode);
            total += 1;
            if matches!(inst, sh4::DecodedWord::Instruction(_)) {
                valid += 1;
            }
        }
        pc += 2;
    }
    if total == 0 { return RegionType::Data; }
    if valid as f64 / total as f64 >= 0.5 { RegionType::Code } else { RegionType::Data }
}

/// 두 바이너리를 바이트 단위 비교하여 변경 영역을 그룹핑한다.
pub fn compare_binaries(a: &[u8], b: &[u8], merge_gap: usize) -> BinDiff {
    let common_len = a.len().min(b.len());
    let mut raw_chunks: Vec<(usize, usize)> = Vec::new();

    let mut i = 0;
    while i < common_len {
        if a[i] != b[i] {
            let start = i;
            while i < common_len && a[i] != b[i] {
                i += 1;
            }
            raw_chunks.push((start, i));
        } else {
            i += 1;
        }
    }

    // gap 기반 병합
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for chunk in raw_chunks {
        if let Some(last) = merged.last_mut() {
            if chunk.0 - last.1 <= merge_gap {
                last.1 = chunk.1;
            } else {
                merged.push(chunk);
            }
        } else {
            merged.push(chunk);
        }
    }

    let mut chunks: Vec<DiffChunk> = merged.into_iter().map(|(start, end)| {
        DiffChunk {
            file_offset: start,
            dc_addr: RAM_BASE + start as u32,
            size: end - start,
            region_type: RegionType::Data,
            region_label: None,
            bytes_a: a[start..end].to_vec(),
            bytes_b: b[start..end].to_vec(),
        }
    }).collect();

    // trailing chunk (크기 다른 경우)
    if a.len() != b.len() {
        let (longer, is_b_longer) = if a.len() > b.len() { (a, false) } else { (b, true) };
        let trailing_start = common_len;
        let trailing_end = longer.len();
        if trailing_end > trailing_start {
            let trailing_bytes = longer[trailing_start..trailing_end].to_vec();
            chunks.push(DiffChunk {
                file_offset: trailing_start,
                dc_addr: RAM_BASE + trailing_start as u32,
                size: trailing_end - trailing_start,
                region_type: RegionType::Data,
                region_label: None,
                bytes_a: if is_b_longer { vec![] } else { trailing_bytes.clone() },
                bytes_b: if is_b_longer { trailing_bytes } else { vec![] },
            });
        }
    }

    let total_changed_bytes = chunks.iter().map(|c| c.size).sum();

    BinDiff {
        size_a: a.len(),
        size_b: b.len(),
        chunks,
        total_changed_bytes,
    }
}

#[cfg(test)]
#[path = "binary_tests.rs"]
mod tests;
