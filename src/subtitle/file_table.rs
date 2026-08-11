//! 파일 로딩 테이블 구성.
//!
//! JP 11 엔트리를 복사 + entry[1-10] UV/status 확장.

use crate::opening;

use super::cave_builder::CaveBuilder;
use super::constants::*;

/// entry index → BakeResult 검색 헬퍼
fn find_baked(
    entry_idx: usize,
    uv_rects: &[(String, opening::BakeResult)],
) -> Option<&opening::BakeResult> {
    let scene_name = OPENING_ENTRY_MAP
        .iter()
        .find(|&&(_, idx)| idx == entry_idx)
        .map(|&(name, _)| name)?;
    uv_rects
        .iter()
        .find(|(key, _)| key == scene_name)
        .map(|(_, r)| r)
}

/// 파일 로딩 테이블을 CaveBuilder에 emit.
///
/// 1. entry[1-10] tex_desc/status 블록 (포인터 대상)
/// 2. 11 엔트리 테이블 (JP 복사 + 포인터 갱신)
pub fn emit_file_table(
    cave: &mut CaveBuilder,
    jp_bin: &[u8],
    uv_rects: &[(String, opening::BakeResult)],
) {
    // --- Phase 1: entry[1-10] tex_desc 블록 ---
    for (i, &(en_flags, regions)) in ENTRY_UV_DATA.iter().enumerate() {
        let entry_idx = i + 1;
        let sym = format!("entry_{}_tex_desc", entry_idx);
        // 원본 초기화 루틴은 이 포인터를 MOV.L로 읽는다. SH-4 실기에서는
        // 4바이트 미정렬 longword 접근이 Address Error Read가 된다.
        cave.align4();
        cave.begin_block(&sym);

        let baked = find_baked(entry_idx, uv_rects);

        if let Some(result) = baked {
            // 베이킹 결과: region[0]=배경(strip 영역 제외), region[1..N]=strips
            // region[0] = 텍스처 상단 ~ 첫 strip 시작 Y (strip 영역이 배경에 비치지 않도록)
            let bg_end_y = result.strips.first().map(|s| s.y).unwrap_or(result.texture_height);
            cave.emit_u32(0);
            cave.emit_u32(0);
            cave.emit_u32(result.texture_width);
            cave.emit_u32(bg_end_y);
            // region[1..N] = 각 strip
            for strip in &result.strips {
                cave.emit_u32(strip.x);
                cave.emit_u32(strip.y);
                cave.emit_u32(strip.x + strip.w);
                cave.emit_u32(strip.y + strip.h);
            }
        } else {
            // 하드코딩 UV 데이터 (폴백)
            assert_eq!(regions.len(), en_flags as usize);
            for region in regions {
                for &val in region {
                    cave.emit_u32(val);
                }
            }
        }
    }

    // --- Phase 2: entry[1-10] status 블록 ---
    // status = {u16 x, u16 y} × flags — 렌더러가 UV 매핑에 사용하는 half-size.
    for (i, status_bytes) in EN_ENTRY_STATUS.iter().enumerate() {
        let entry_idx = i + 1;
        let sym = format!("entry_{}_status", entry_idx);
        // 현재 레코드 크기는 4의 배수지만, 각 포인터 대상의 정렬 계약을
        // 레이아웃 변경과 무관하게 여기서 직접 보장한다.
        cave.align4();
        cave.begin_block(&sym);

        let baked = find_baked(entry_idx, uv_rects);

        if let Some(result) = baked {
            // region[0] 배경: status (0, 0)
            cave.emit_u16(0);
            cave.emit_u16(0);
            // region[1..N] 각 strip: half-size = (w/2, h/2)
            for strip in &result.strips {
                cave.emit_u16((strip.w / 2) as u16);
                cave.emit_u16((strip.h / 2) as u16);
            }
        } else {
            cave.emit(status_bytes);
        }
    }

    // --- Phase 3: 11 엔트리 테이블 ---
    cave.align4();
    cave.begin_block("file_table");

    let src = JP_FILE_TABLE_FILE;

    // entry[0]: JP 원본 그대로 복사
    cave.emit(&jp_bin[src..src + FILE_TABLE_ENTRY_SIZE]);

    // entry[1-10]: JP 복사 + flags/tex_desc_ptr/status_ptr 갱신
    for (i, _) in ENTRY_UV_DATA.iter().enumerate() {
        let entry_idx = i + 1;
        let jp_off = src + entry_idx * FILE_TABLE_ENTRY_SIZE;

        // status(4B) + fn_ptr(4B) + width(4B) + height(4B) = 16B
        cave.emit(&jp_bin[jp_off..jp_off + 16]);

        // flags — 베이킹 시 1+strips, 아니면 기본값
        let baked = find_baked(entry_idx, uv_rects);
        let flags = if let Some(result) = baked {
            (1 + result.strips.len()) as u32
        } else {
            ENTRY_UV_DATA[i].0
        };
        cave.emit_u32(flags);

        // tex_desc_ptr → entry_{N}_tex_desc 심볼
        let td_sym = format!("entry_{}_tex_desc", entry_idx);
        cave.emit_reloc(&td_sym);

        // status_ptr → entry_{N}_status 심볼
        let st_sym = format!("entry_{}_status", entry_idx);
        cave.emit_reloc(&st_sym);
    }

}
