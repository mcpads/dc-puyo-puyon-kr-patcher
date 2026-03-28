//! OPTION 타이틀 한글 패치 — 텍스처 베이킹 + 바이너리 패치.
//!
//! OPTION.CNX 텍스처의 초록 버블체 문자 타일을 한글 음절로 교체하고,
//! 1ST_READ.BIN의 tile_ptr를 코드 케이브로 리다이렉트하여
//! KO desc/UV 테이블을 참조하게 한다.
//!
//! ## 리버스 엔지니어링 기반 (docs/patches/01_option_titles.md)
//!
//! - P1: tile_ptr 리다이렉트 (0x0B7274, 3B)
//! - P2: 코드 케이브 tile_ptr 테이블 (0x0D29B4)
//! - P3: desc sprite_index 재매핑
//! - P4/P5: 좌표 테이블 갱신

use anyhow::{Context, Result};

use crate::compression;
use crate::pvr;

// ── KO 타일 상수 ──

/// KO 고유 음절 33개 (OPTION.CNX 초록 타일 영역에 배치).
/// KO 타이틀 스프라이트 인덱스 → 글자 매핑.
/// **index 27 (0x1B) = 공백 마커와 충돌하므로 사용 불가 — 더미('\0')로 비움.**
pub const KO_TILES: &[char] = &[
    '모', '드', '를', '골', '라', '주', // idx 0-5 (row 0)
    '세', '요', '혼', '자', '서', '뿌', // idx 6-11 (row 1)
    '둘', '이', '무', '한', '퍼', '즐', '다', '같', '옵', // idx 12-20 (row 2)
    '션', '랭', '킹', '캐', '릭', '터', // idx 21-26 (row 3, col 0-5)
    '\0',                               // idx 27 — RESERVED (0x1B 공백 마커)
    '에', '디', '트', '대', '전', '편', // idx 28-33 (row 3, col 7 ~ row 4)
];

// ── 텍스처 레이아웃 ──

/// 타일 크기 (JP 원본과 동일).
const TILE_SIZE: u32 = 48;
/// 텍스처 전체 폭 (테스트에서 경계 검증용).
#[cfg(test)]
const TEX_WIDTH: u32 = 512;
/// 텍스처 전체 높이 (테스트에서 경계 검증용).
#[cfg(test)]
const TEX_HEIGHT: u32 = 256;

/// 보라 타일 영역 (원본 보존).
const PURPLE_X_START: u32 = 288;
const PURPLE_Y_END: u32 = 96; // row 0-1만

// ── 렌더링 스타일 ──

/// 옵션 타이틀 3D 글리프 스타일 (JP 원본 색상 매칭).
fn option_title_style() -> pvr::GlyphStyle3D {
    pvr::GlyphStyle3D {
        fill: (57, 180, 123),            // JP 메인 색상 #39B47B (녹청색)
        outline: (8, 65, 24),            // JP 아웃라인 색상 #084118
        outline_r: 1,                     // 아웃라인 1px
        shadow: Some((0, 33, 8)),        // JP보다 더 어두운 섀도우
        shadow_offset: (1, 1),            // 우하단 1px
        shadow_outline_r: 3,             // 섀도우 아웃라인 3px
        highlight: Some(((120, 255, 200), 0.35)), // 상단 35% 하이라이트
        alpha_thresh: 32,
    }
}

// ── 유틸 ──

/// KO 타일의 텍스처 좌표 (px).
pub fn tile_position(tile_idx: usize) -> (u32, u32) {
    let (row, col) = if tile_idx < 6 {
        (0, tile_idx)
    } else if tile_idx < 12 {
        (1, tile_idx - 6)
    } else {
        let offset = tile_idx - 12;
        (2 + offset / 10, offset % 10)
    };
    (col as u32 * TILE_SIZE, row as u32 * TILE_SIZE)
}

// ── 텍스처 베이킹 ──

/// OPTION.CNX 텍스처에 KO 타일을 렌더링.
///
/// JP CNX → 해제 → PVR → RGBA → 초록 클리어 → KO 렌더 → PVR → CNX.
pub fn bake_option_texture(
    jp_cnx_data: &[u8],
    font: &fontdue::Font,
    font_size: f32,
) -> Result<Vec<u8>> {
    let pvr_data =
        compression::decompress(jp_cnx_data).context("OPTION CNX 해제 실패")?;
    let texture =
        pvr::PvrTexture::parse(&pvr_data).context("OPTION PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;
    let mut rgba = texture
        .decode_rgba()
        .context("OPTION 텍스처 RGBA 디코딩 실패")?;

    // 초록 영역 클리어 (보라 타일 보존)
    clear_green_area(&mut rgba, w, h);

    // KO 글리프 렌더
    for (i, &ch) in KO_TILES.iter().enumerate() {
        let (tx, ty) = tile_position(i);
        let mut canvas = pvr::RgbaCanvas::new(&mut rgba, w, h);
        render_tile(&mut canvas, font, ch, tx as i32, ty as i32, TILE_SIZE, font_size);
    }

    println!(
        "  OPTION 텍스처: {} KO 타일 렌더링 완료",
        KO_TILES.len()
    );

    // RGBA → PVR(ARGB1555 Rectangle) → CNX
    let pvr_bytes = pvr::encode_pvr_argb1555_rect(&rgba, w, h);
    let cnx_bytes = compression::compress(&pvr_bytes, b"bin");
    Ok(cnx_bytes)
}

/// 초록 영역 클리어 (보라 타일 보존).
fn clear_green_area(rgba: &mut [u8], w: usize, h: usize) {
    for py in 0..h {
        for px in 0..w {
            let in_purple =
                px as u32 >= PURPLE_X_START && (py as u32) < PURPLE_Y_END;
            if !in_purple {
                let idx = (py * w + px) * 4;
                if idx + 3 < rgba.len() {
                    rgba[idx] = 0;
                    rgba[idx + 1] = 0;
                    rgba[idx + 2] = 0;
                    rgba[idx + 3] = 0;
                }
            }
        }
    }
}

/// 48×48 셀에 한글 문자 1개 렌더링 (3D 효과: 드롭 섀도우 + 아웃라인 + 본체).
fn render_tile(
    canvas: &mut pvr::RgbaCanvas,
    font: &fontdue::Font,
    ch: char,
    cell_x: i32,
    cell_y: i32,
    cell_size: u32,
    font_size: f32,
) {
    let (metrics, bitmap) = font.rasterize(ch, font_size);
    let gw = metrics.width as i32;
    let gh = metrics.height as i32;
    if gw == 0 || gh == 0 {
        return;
    }

    let gx = cell_x + (cell_size as i32 - gw) / 2;
    let gy = cell_y + (cell_size as i32 - gh) / 2;
    let style = option_title_style();

    pvr::render_glyph_3d(
        canvas, gx, gy, &bitmap, gw, gh, &style,
    );
}


// ── 바이너리 패치 v5: Rust ASM 생성 ──
//
// option_title_engine.rs가 렌더링 엔진 SH-4 코드를 Assembler로 생성.
// 바이너리 블롭 의존성 완전 제거 — Rust ASM 생성으로 대체.
//
// 구조:
//   0x0C01CC~0x0C1044: 렌더링 엔진 + 데이터 (ASM 생성 + const 배열)
//   KO_CAVE (0x1B8500): 메타데이터 + 포인터 + 시퀀스

/// 렌더링 엔진 파일 오프셋 시작 (tracked region 등록용).
pub(crate) const ENGINE_FILE_START: usize = 0x0C01CC;
/// 렌더링 엔진 파일 오프셋 끝 (청크 9 끝까지 포함).
pub(crate) const ENGINE_FILE_END: usize = 0x0C1100;

/// KO 코드 케이브.
pub(crate) const KO_CAVE: usize = 0x1B8500;
pub(crate) const KO_CAVE_RAM: u32 = 0x8C1C8500;
/// KO 코드 케이브 총 크기 (메타 + 포인터 + per-sprite + blob).
pub(crate) const KO_CAVE_TOTAL_SIZE: usize = 301; // BLOB_OFFSET(240) + KO_TITLE_BLOB(61)

// 코드 케이브 내부 레이아웃
pub(crate) const META_OFFSET: usize = 0;          // +0x00: X advance (10B)
pub(crate) const META_CHARCOUNT: usize = 10;       // +0x0A: 문자 수 (10B)
pub(crate) const META_YPOS: usize = 20;            // +0x14: Y좌표 (10×u16 = 20B)
pub(crate) const PTR_TABLE_OFFSET: usize = 40;     // +0x28: 2차 포인터 (10×u32 = 40B)
pub(crate) const PERCHAR_X_OFFSET: usize = 80;     // +0x50: per-sprite X 오프셋 (53B)
pub(crate) const PERCHAR_Y_OFFSET: usize = 133;    // +0x85: per-sprite Y 오프셋 (53B)
pub(crate) const PERCHAR_W_OFFSET: usize = 186;    // +0xBA: per-sprite 폭 (53B)
pub(crate) const BLOB_OFFSET: usize = 240;         // +0xF0: sprite 시퀀스

// 1차 포인터(0x0C0310): ASM 리터럴풀이 올바른 값을 배치하므로 직접 사용 안 함.

/// UV 배열 (53 entries × 16B).
pub(crate) const UV_ARRAY: usize = 0x12293C;
pub(crate) const UV_ENTRY: usize = 16;

/// 아틀라스 좌표 (48 entries × 16B).
#[allow(dead_code)] // 참조용 — CONTINUE UV와 공유 테이블, 갱신 금지
pub(crate) const ATLAS_ARRAY: usize = 0x11F84C;
#[allow(dead_code)] // 참조용
pub(crate) const ATLAS_ENTRY: usize = 16;

// ── KO 타이틀 데이터 ──

/// KO 타이틀 sprite 시퀀스 (연속 배치, 오버래핑 포인터).
/// KO 타이틀 sprite 시퀀스 (연속 배치, 오버래핑 포인터).
/// 공백(0x1B)은 count를 감소시키지 않음 → count = 비공백 스프라이트 수.
const KO_TITLE_BLOB: &[u8] = &[
    // [0] 모드를 골라주세요 (9B, 비공백 8)
    0, 1, 2, 0x1B, 3, 4, 5, 6, 7,
    // [1] 혼자서 뿌요뿌요 (8B, 비공백 7)
    8, 9, 10, 0x1B, 11, 7, 11, 7,
    // [2] 둘이서 뿌요뿌요 + [3] 에디트모드 (13B)
    // 에=28, 디=29, 트=30 (idx 27은 0x1B 공백 마커와 충돌하므로 건너뜀)
    12, 13, 10, 0x1B, 11, 7, 11, 7,   28, 29, 30, 0, 1,
    // [4] 캐릭터를 골라주세요 (10B, 비공백 9)
    24, 25, 26, 2, 0x1B, 3, 4, 5, 6, 7,
    // [5] 무한뿌요 + [6] 퍼즐뿌요 + [7] 다같이뿌요 (16B)
    14, 15, 0x1B, 11, 7,   16, 17, 0x1B, 11, 7,   18, 19, 13, 0x1B, 11, 7,
    // [8] 옵션 + [9] 랭킹 (5B)
    20, 21, 0x1B, 22, 23,
];

/// 각 포인터 슬롯의 blob 내 오프셋.
const KO_PTR_OFFSETS: [usize; 10] = [0, 9, 17, 25, 30, 40, 45, 50, 56, 59];

/// 각 타이틀의 문자 수 (렌더링 엔진이 읽는 길이).
/// 각 타이틀의 렌더링 반복 횟수 = 비공백 스프라이트 수.
/// 공백(0x1B)은 handle_space에서 count 감소 없이 위치만 전진.
const KO_CHAR_COUNTS: [u8; 10] = [8, 7, 7, 5, 9, 4, 4, 5, 2, 2];

/// X advance (문자 간격 스케일). 기본값: 전체 2.
const KO_X_ADVANCE: [u8; 10] = [2, 2, 2, 2, 2, 2, 2, 2, 2, 2];

/// Y 좌표 (각 타이틀 화면 위치).
const KO_Y_POSITIONS: [u16; 10] = [135, 145, 136, 165, 63, 117, 126, 135, 145, 155];

// ── 패치 적용 ──

/// OPTION 타이틀 바이너리 패치를 1ST_READ.BIN에 적용.
pub fn apply_title_patches(bin: &mut [u8]) -> Result<()> {
    println!("\nOPTION 타이틀 바이너리 패치 v5 (ASM 생성)...");

    // 1. 렌더링 엔진 + 데이터 청크 생성 및 설치
    let chunks = crate::option_title_engine::generate_title_engine_chunks(KO_CAVE_RAM)?;
    for (offset, data) in &chunks {
        bin[*offset..*offset + data.len()].copy_from_slice(data);
    }
    println!("  렌더링 엔진: {}개 청크 설치 (ASM 생성)", chunks.len());

    // 2. KO 코드 케이브에 메타데이터 + 포인터 + 시퀀스 기록
    write_ko_cave_data(bin)?;

    // 3. KO UV + 아틀라스 갱신 (48px 균일 그리드)
    update_ko_uv_atlas(bin);

    Ok(())
}

/// KO 코드 케이브에 메타데이터 + 포인터 + 시퀀스 기록.
fn write_ko_cave_data(bin: &mut [u8]) -> Result<()> {
    let cave = KO_CAVE;

    // 메타데이터
    bin[cave + META_OFFSET..cave + META_OFFSET + 10].copy_from_slice(&KO_X_ADVANCE);
    bin[cave + META_CHARCOUNT..cave + META_CHARCOUNT + 10].copy_from_slice(&KO_CHAR_COUNTS);
    for (i, &y) in KO_Y_POSITIONS.iter().enumerate() {
        let off = cave + META_YPOS + i * 2;
        bin[off..off + 2].copy_from_slice(&y.to_le_bytes());
    }

    // per-sprite 오프셋 테이블 (53 entries each, KO는 균일값)
    // per-sprite 오프셋 균일값 (HITL 검증 완료).
    let perchar_x = cave + PERCHAR_X_OFFSET;
    for i in 0..53 {
        bin[perchar_x + i] = 24;
    }
    let perchar_y = cave + PERCHAR_Y_OFFSET;
    for i in 0..53 {
        bin[perchar_y + i] = 0;
    }
    let perchar_w = cave + PERCHAR_W_OFFSET;
    for i in 0..53 {
        bin[perchar_w + i] = 24;
    }

    // 2차 포인터 테이블
    let blob_ram = KO_CAVE_RAM + BLOB_OFFSET as u32;
    for (slot, &off) in KO_PTR_OFFSETS.iter().enumerate() {
        let target = blob_ram + off as u32;
        let ptr_off = cave + PTR_TABLE_OFFSET + slot * 4;
        bin[ptr_off..ptr_off + 4].copy_from_slice(&target.to_le_bytes());
    }

    // sprite 시퀀스 blob
    let blob_file = cave + BLOB_OFFSET;
    bin[blob_file..blob_file + KO_TITLE_BLOB.len()].copy_from_slice(KO_TITLE_BLOB);

    // 1차 포인터(PRIMARY_PTR_TABLE) 쓰기 삭제 — ASM 생성 리터럴풀이 이미 올바른 값 배치.
    // 이전에는 리터럴풀이 0x0C0310 고정이었으나, ASM 풀 레이아웃이 다르므로
    // 이 쓰기가 풀 엔트리를 덮어쓰는 충돌을 유발했음.

    println!("  KO 코드 케이브: 메타{}+포인터{}+시퀀스{}B at 0x{:06X}",
        40, 40, KO_TITLE_BLOB.len(), cave);
    Ok(())
}

/// KO UV를 48px 균일 그리드로 갱신.
///
/// **ATLAS_ARRAY(0x11F84C)는 갱신 금지** — CONTINUE 텍스처 UV와 공유 테이블.
/// 아틀라스를 덮어쓰면 포즈 메뉴 CONTINUE 텍스처 렌더링이 깨짐.
fn update_ko_uv_atlas(bin: &mut [u8]) {
    for i in 0..KO_TILES.len() {
        let (x, y) = tile_position(i);
        // UV만 갱신 (아틀라스 보존)
        let uv = UV_ARRAY + i * UV_ENTRY;
        bin[uv..uv + 4].copy_from_slice(&x.to_le_bytes());
        bin[uv + 4..uv + 8].copy_from_slice(&y.to_le_bytes());
        bin[uv + 8..uv + 12].copy_from_slice(&(x + TILE_SIZE).to_le_bytes());
        bin[uv + 12..uv + 16].copy_from_slice(&(y + TILE_SIZE).to_le_bytes());
    }
    // 미사용 슬롯 (33~41) — UV만 클리어 (아틀라스 보존)
    for i in KO_TILES.len()..42 {
        bin[UV_ARRAY + i * UV_ENTRY..UV_ARRAY + i * UV_ENTRY + UV_ENTRY].fill(0);
    }
    println!("  UV: {} KO 갱신 (아틀라스 보존)", KO_TILES.len());
}

// ── 검증 ──

pub fn verify_title_patches(bin: &[u8]) -> Result<()> {
    println!("\n=== OPTION 타이틀 패치 검증 v4 ===");

    // 2차 포인터 범위
    let blob_ram = KO_CAVE_RAM + BLOB_OFFSET as u32;
    for i in 0..10 {
        let off = KO_CAVE + PTR_TABLE_OFFSET + i * 4;
        let ptr = u32::from_le_bytes(bin[off..off + 4].try_into().unwrap());
        anyhow::ensure!(ptr >= blob_ram && ptr < blob_ram + 256, "2차 ptr[{i}] 범위 밖");
    }
    println!("  2차 포인터 ✓");
    println!("  검증 완료 ✓");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ko_tiles() {
        assert_eq!(KO_TILES.len(), 34); // 33글자 + 1더미(idx 27)
        assert_eq!(KO_TILES[27], '\0', "idx 27은 0x1B 공백 마커 예약");
        let mut seen = std::collections::HashSet::new();
        for &ch in KO_TILES {
            if ch == '\0' { continue; }
            assert!(seen.insert(ch), "중복: {}", ch);
        }
    }

    #[test]
    fn test_tile_positions() {
        for i in 0..KO_TILES.len() {
            let (x, y) = tile_position(i);
            assert!(x + TILE_SIZE <= TEX_WIDTH);
            assert!(y + TILE_SIZE <= TEX_HEIGHT);
            assert!(!(x >= PURPLE_X_START && y < PURPLE_Y_END), "보라 침범");
        }
    }

    #[test]
    fn test_ko_blob() {
        for &b in KO_TITLE_BLOB {
            if b == 0x1B { continue; }
            assert!((b as usize) < KO_TILES.len(), "index {} >= {}", b, KO_TILES.len());
        }
        for &off in &KO_PTR_OFFSETS {
            assert!(off < KO_TITLE_BLOB.len());
        }
    }
}
