//! FONTDRAW / MODE_KAN 한글 텍스처 생성.
//!
//! FONTDRAW(512×512 Pal8 Twiddled, 32px 셀, 텍스처 68)는
//! UI 텍스트 렌더러(sub_8C0E3E00)가 실제로 사용하는 텍스처.
//! rows 0-9에 한글 배치, rows 10-11은 FONTDRAW 기호 렌더, rows 12-15는 JP 보존.
//!
//! ★ FONTNAZO와 독립적인 인코딩 테이블(FontDrawEncoding) 사용.
//! FONTNAZO의 PINNED_SLOTS, rows 12-14 한글은 퍼즐 전용 — FONTDRAW에는 없음.
//!
//! MODE_KAN(텍스처 67)은 FONTDRAW rows 0-9에 들어가지 못한 한글 오버플로우를 배치.

use std::collections::HashMap;

use anyhow::{Context, Result};

use crate::compression;
use crate::font::{self, FontConfig};
use crate::fontnazo;
use crate::pvr;

/// FONTDRAW 그리드 상수 (fontnazo와 공유)
const TEX_W: u32 = fontnazo::TEX_W;
const TEX_H: u32 = fontnazo::TEX_H;
const CELL: u32 = fontnazo::CELL;
const COLS: u32 = fontnazo::COLS;

/// FONTDRAW 한글 배치 행 — rows 0-9만 (12-15는 JP 보존)
const HANGUL_ROWS: [u32; 10] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9];

/// FONTDRAW rows 0-9 예약 슬롯.
/// slot 0: 공백 (byte 0x01 → converter DT → slot 0 = blank cell)
/// slot 91: byte 92 = 0x5C (이스케이프 프리픽스)
/// ★ FONTNAZO의 slots 235-239(row 14 아이콘)은 FONTDRAW에서 JP 보존이므로 불필요.
const RESERVED_SLOTS: [u8; 2] = [0, 91];

/// FONTDRAW 인코딩 테이블 (UI 텍스트 전용).
///
/// FONTNAZO와 독립적. rows 0-9 한글 + MODE_KAN 오버플로우(256+)만 포함.
/// PINNED 슬롯 없음 — 퍼즐 렌더러는 FontNazoEncoding 사용.
pub struct FontDrawEncoding {
    /// 한글 char → 슬롯 인덱스 (0-159: FONTDRAW rows 0-9, 256+: MODE_KAN)
    pub char_to_slot: HashMap<char, u16>,
    /// FONTDRAW rows 0-9에 배치된 한글 수
    pub hangul_capacity: usize,
}

/// FONTDRAW 기호 행 렌더링 (rows 10-11).
///
/// FONTDRAW OCR 기준 — FONTNAZO와 순서/내용이 다름!
/// row 10 (160-175): 1234567890!"#$%&
/// row 11 (176-191): ()?★☆♪○●×△□「」~。…
const FONTDRAW_RENDER_SYMBOLS: [(u16, char); 32] = [
    (160, '1'), (161, '2'), (162, '3'), (163, '4'), (164, '5'),
    (165, '6'), (166, '7'), (167, '8'), (168, '9'), (169, '0'),
    (170, '!'), (171, '"'), (172, '#'), (173, '$'), (174, '%'), (175, '&'),
    (176, '('), (177, ')'), (178, '?'), (179, '★'), (180, '☆'),
    (181, '♪'), (182, '○'), (183, '●'), (184, '×'), (185, '△'),
    (186, '□'), (187, '「'), (188, '」'), (189, '~'), (190, '。'), (191, '…'),
];

/// FONTDRAW용 한글 텍스처 + 인코딩 테이블 생성 (8bpp Pal8 Twiddled → CNX).
///
/// ★ FONTNAZO와 독립적으로 rows 0-9 한글을 렌더링.
/// rows 10-11: FONTDRAW 기호 (KO 폰트 렌더), rows 12-15: JP FONTDRAW 원본 보존.
pub fn generate_fontdraw(
    font: &fontdue::Font,
    chars: &[char],
    jp_fontdraw_dec: &[u8],
    font_size: f32,
    palette: &pvr::Palette256,
) -> Result<(Vec<u8>, FontDrawEncoding)> {
    // JP FONTDRAW 원본 디코딩 → 기반 RGBA (rows 10-15 보존)
    let fd_tex = pvr::PvrTexture::parse(jp_fontdraw_dec)
        .context("JP FONTDRAW PVR 파싱 실패")?;
    let mut rgba = fd_tex.decode_rgba_with_palette(palette)
        .map_err(|e| anyhow::anyhow!("JP FONTDRAW RGBA 디코딩 실패: {}", e))?;

    // rows 0-9: 투명 초기화 (한글 렌더링 전)
    for row in 0..10u32 {
        let y_start = (row * CELL) as usize;
        for y in y_start..y_start + CELL as usize {
            let off = y * TEX_W as usize * 4;
            let len = TEX_W as usize * 4;
            rgba[off..off + len].fill(0);
        }
    }

    let config = FontConfig {
        font_size,
        outline_px: 2,
        cell_size: CELL,
        alpha_threshold: 32,
    };

    // 인코딩 테이블 초기화
    let mut encoding = FontDrawEncoding {
        char_to_slot: HashMap::new(),
        hangul_capacity: 0,
    };

    // rows 0-9 한글 순차 배치 (PINNED 없음 — FONTDRAW 전용)
    let mut char_idx = 0;
    for &row in &HANGUL_ROWS {
        for col in 0..COLS {
            if char_idx >= chars.len() { break; }
            let slot = (row * COLS + col) as u16;
            if RESERVED_SLOTS.contains(&(slot as u8)) { continue; }

            let ch = chars[char_idx];
            let cell_rgba = font::render_glyph_cell(font, ch, &config);
            let cx = (col * CELL) as usize;
            let cy = (row * CELL) as usize;
            for y in 0..CELL as usize {
                for x in 0..CELL as usize {
                    let src = (y * CELL as usize + x) * 4;
                    let dst = ((cy + y) * TEX_W as usize + cx + x) * 4;
                    rgba[dst..dst + 4].copy_from_slice(&cell_rgba[src..src + 4]);
                }
            }
            encoding.char_to_slot.insert(ch, slot);
            char_idx += 1;
        }
    }
    encoding.hangul_capacity = char_idx;

    // rows 10-11: KO 폰트로 기호 렌더링 (FONTDRAW 기준)
    let sym_config = FontConfig {
        font_size,
        outline_px: 2,
        cell_size: CELL,
        alpha_threshold: 32,
    };
    for &(slot, ch) in FONTDRAW_RENDER_SYMBOLS.iter() {
        let cell_rgba = font::render_glyph_cell(font, ch, &sym_config);
        let row = slot as u32 / 16;
        let col = slot as u32 % 16;
        let cx = (col * CELL) as usize;
        let cy = (row * CELL) as usize;
        for y in 0..CELL as usize {
            let src_off = y * CELL as usize * 4;
            let dst_off = ((cy + y) * TEX_W as usize + cx) * 4;
            let len = CELL as usize * 4;
            rgba[dst_off..dst_off + len].copy_from_slice(&cell_rgba[src_off..src_off + len]);
        }
    }

    // rows 12-15: JP FONTDRAW 원본 이미 보존됨 (기반 RGBA에서 그대로)

    // RGBA → Pal8 Twiddled PVR → CNX
    let pvrt_bytes = pvr::encode_pvr_pal8_twiddled(
        &rgba, TEX_W as usize, TEX_H as usize, palette,
    );
    Ok((compression::compress(&pvrt_bytes, b"pvr"), encoding))
}

/// MODE_KAN 텍스처에 오버플로우 한글을 배치하고 FONTDRAW 인코딩 테이블을 갱신.
///
/// FONTDRAW rows 0-9에 들어가지 못한 한글(chars[encoding.hangul_capacity..])을
/// MODE_KAN의 교체 가능 셀에 렌더링한다. 슬롯 256+로 매핑.
pub fn generate_mode_kan_with_overflow(
    font: &fontdue::Font,
    chars: &[char],
    encoding: &mut FontDrawEncoding,
    jp_mode_kan_cnx: &[u8],
    palette: &pvr::Palette256,
    font_size: f32,
) -> Result<Vec<u8>> {
    let overflow_start = encoding.hangul_capacity;
    if overflow_start >= chars.len() {
        return Ok(jp_mode_kan_cnx.to_vec());
    }
    let overflow_chars = &chars[overflow_start..];

    let pvr_data = compression::decompress(jp_mode_kan_cnx)
        .context("MODE_KAN CNX 해제 실패")?;
    let texture = pvr::PvrTexture::parse(&pvr_data)
        .context("MODE_KAN PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;

    let mut rgba = texture.decode_rgba_with_palette(palette)
        .context("MODE_KAN RGBA 디코딩 실패")?;

    let config = FontConfig {
        font_size,
        outline_px: 2,
        cell_size: CELL,
        alpha_threshold: 32,
    };

    // MODE_KAN 오버플로우 사용 가능 행: rows 0-5, 8-10 (총 9행 × 16 = 144셀)
    // 사용 불가: row 6 (득점뿌요 등), row 7 (A,B), row 11-15 (C-Z, 아이콘, ◀▶ 등)
    const OVERFLOW_ROWS: &[u16] = &[0, 1, 2, 3, 4, 5, 8, 9, 10];

    let mut available: Vec<u16> = Vec::new();
    for &row in OVERFLOW_ROWS {
        for col in 0u16..16 {
            let cell = row * 16 + col;
            if cell == 255 { continue; }
            available.push(cell);
        }
    }

    anyhow::ensure!(
        overflow_chars.len() <= available.len(),
        "MODE_KAN 가용 셀 {}개 < 오버플로우 한글 {}개",
        available.len(), overflow_chars.len()
    );

    for (i, &ch) in overflow_chars.iter().enumerate() {
        let cell = available[i];
        let col = (cell % 16) as u32;
        let row = (cell / 16) as u32;
        let slot = 256 + cell;

        let cell_rgba = font::render_glyph_cell(font, ch, &config);
        let cx = (col * CELL) as usize;
        let cy = (row * CELL) as usize;
        for y in 0..CELL as usize {
            for x in 0..CELL as usize {
                let src = (y * CELL as usize + x) * 4;
                let dst = ((cy + y) * w + cx + x) * 4;
                rgba[dst..dst + 4].copy_from_slice(&cell_rgba[src..src + 4]);
            }
        }

        encoding.char_to_slot.insert(ch, slot);
    }

    println!("  MODE_KAN 오버플로우: {}자 배치 (총 셀 {}개 중 {}개 사용)",
        overflow_chars.len(), available.len(), overflow_chars.len());

    let pvr_bytes = pvr::encode_pvr_pal8_twiddled(&rgba, w, h, palette);
    Ok(compression::compress(&pvr_bytes, b"bin"))
}
