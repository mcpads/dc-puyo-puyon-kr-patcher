//! FONTNAZO 한글 텍스처 생성.
//!
//! JP FONTNAZO(512×512 ARGB1555 SquareTwiddled, 32px 셀, 16×16=256슬롯)를
//! 한글 글리프로 교체. rows 0-9,12-14 한글, rows 10,11,15만 JP 보존.
//! 오버플로우 한글은 MODE_KAN(텍스처 67)에 배치하여 slot 256+로 참조.

use std::collections::{HashMap, HashSet};

use anyhow::{Context, Result};

use crate::compression;
use crate::font::{self, FontAtlas, FontConfig};
use crate::pvr;

/// FONTNAZO 그리드 상수
pub(crate) const TEX_W: u32 = 512;
pub(crate) const TEX_H: u32 = 512;
pub(crate) const CELL: u32 = 32;
pub(crate) const COLS: u32 = TEX_W / CELL; // 16
pub(crate) const ROWS: u32 = TEX_H / CELL; // 16
pub(crate) const TOTAL_SLOTS: usize = (COLS * ROWS) as usize; // 256

/// 한글 글리프를 배치할 행 (0-9 + 12-14 — 한글 전용)
const HANGUL_ROWS: [u32; 13] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 14];

/// JP 원본을 보존할 행 (버튼 아이콘 row 15만 — 비트맵 아이콘이라 폰트 렌더 불가)
const PRESERVE_ROWS: [u32; 1] = [15];

/// 우리 폰트로 렌더링하는 기호 행 (rows 10-11 — JP 복사 대신 KO 폰트 렌더)
/// FONTNAZO rows 10-11 기호 렌더링 (FONTNAZO OCR 기준, FONTDRAW와 다름!)
///
/// 퍼즐 렌더러(nazo_text)가 FONTNAZO를 읽으므로, CELL_QUESTION(172)=？ 등
/// nazo_text 상수와 일치해야 함.
const RENDER_SYMBOL_ROWS: [(u16, char); 32] = [
    // row 10 (160-175): ０１２３４５６７８９（）？！「」 (전각)
    (160, '０'), (161, '１'), (162, '２'), (163, '３'), (164, '４'),
    (165, '５'), (166, '６'), (167, '７'), (168, '８'), (169, '９'),
    (170, '（'), (171, '）'), (172, '？'), (173, '！'), (174, '「'), (175, '」'),
    // row 11 (176-191): "·ー~~….,○×♥★♪◁▷ (FONTNAZO OCR)
    (176, '"'), (177, '·'), (178, 'ー'), (179, '~'), (180, '~'),
    (181, '…'), (182, '.'), (183, ','), (184, '○'), (185, '×'),
    (186, '♥'), (187, '★'), (188, '♪'), (189, '◁'), (190, '▷'), (191, ' '),
];

/// 예약 슬롯 — 인코딩 바이트 충돌 + JP 아이콘 보존.
/// slot 0: 공백 (byte 0x01 → converter DT → slot 0 = blank cell)
/// slot 91: byte 92 = 0x5C (이스케이프 프리픽스)
/// slot 235-236: row 14 col 11-12 — 회전 아이콘 ↶↷
/// slot 237-239: row 14 col 13-15 — 미사용 (아이콘 후행 빈 셀)
pub(crate) const RESERVED_SLOTS: [u8; 7] = [0, 91, 235, 236, 237, 238, 239];

/// 고정 배치 슬롯 — 퍼즐 렌더러(sub_8C078260)가 하드코딩 참조하는 셀.
///
/// 코드의 MOV #imm / MOV.W 즉시값이 이 슬롯 번호를 직접 참조하므로,
/// FONTNAZO 텍스처의 해당 위치에 정확한 KO 문자를 배치해야 한다.
/// 코드 패치 불필요 — 텍스처 슬롯 내용만 교체.
///
/// 증거: docs/37_nazo_puyo_renderer_analysis.md
const PINNED_SLOTS: [(u16, char); 15] = [
    // MOV #imm8 하드코딩 (mode2 "ぷよ" 조립)
    ( 37, '요'),  // よ — MOV #37 @ 0x068702, 0x068736
    ( 68, '뿌'),  // ぷ — MOV #68 @ 0x068706, 0x068728
    // MOV.W 상수풀 참조 (조건 키워드)
    (194, '연'),  // 連 — 0x0686A6, 0x068782
    (195, '쇄'),  // 鎖 — 0x0686A8, 0x068784
    (196, '동'),  // 同 — 0x068786
    (197, '시'),  // 時 — 0x068788 (3곳 공유)
    (199, '색'),  // 色 — 0x06878A, 0x0688A2
    // 데이터 테이블 참조 (D/Score/ScoreLayout/E)
    (192, '문'),  // 問 ← D "문제" 라벨
    (193, '제'),  // 題 ← D
    (198, '소'),  // 消 ← H 대사
    (200, '개'),  // 個 ← ScoreLayout
    (201, '종'),  // 種 ← E 조건타입
    (208, '분'),  // 分 ← Score
    (210, '이'),  // 以 ← E 조건타입
    (212, '조'),  // 組 ← E 조건타입
];

/// 인코딩 테이블
pub struct FontNazoEncoding {
    /// 한글 char → 슬롯 인덱스 (0-255: FONTNAZO/FONTDRAW, 256+: MODE_KAN)
    pub char_to_slot: HashMap<char, u16>,
    /// FONTNAZO 슬롯 → char (디버그용, 256개)
    pub slot_chars: Vec<Option<char>>,
    /// FONTNAZO에 배치된 한글 수 (rows 0-9)
    pub hangul_capacity: usize,
}

/// 한글 글리프가 배치된 512×512 RGBA 버퍼 + 인코딩 테이블을 생성.
///
/// `generate_fontnazo()`와 `generate_fontdraw()`의 공유 코어.
/// JP 보존행 복사, 한글 글리프 렌더링, 인코딩 테이블 구축을 1회만 수행.
pub(crate) fn generate_fontnazo_rgba(
    font: &fontdue::Font,
    chars: &[char],
    jp_fontnazo_dec: &[u8],
    font_size: f32,
) -> Result<(Vec<u8>, FontNazoEncoding)> {
    let hangul_capacity = HANGUL_ROWS.len() * COLS as usize
        - RESERVED_SLOTS.len();
    // FONTNAZO 초과분은 MODE_KAN에 배치 — 여기서는 에러 안 냄

    // JP 원본 PVR → RGBA 디코딩 (보존 행 복사용)
    let jp_pvr = pvr::PvrTexture::parse(jp_fontnazo_dec)
        .context("JP FONTNAZO PVR 파싱 실패")?;
    let jp_rgba = jp_pvr.decode_rgba()
        .context("JP FONTNAZO RGBA 디코딩 실패")?;

    // 512×512 RGBA 버퍼 (투명 초기화)
    let mut rgba = vec![0u8; (TEX_W * TEX_H * 4) as usize];

    // 보존 행 복사 (JP 원본에서 행 10, 11, 15만 — 12-14는 한글로 교체)
    for &row in &PRESERVE_ROWS {
        let y_start = (row * CELL) as usize;
        let y_end = y_start + CELL as usize;
        for y in y_start..y_end {
            let off = y * TEX_W as usize * 4;
            let len = TEX_W as usize * 4;
            rgba[off..off + len].copy_from_slice(&jp_rgba[off..off + len]);
        }
    }
    // 한글 행 내 예약 셀 — 아이콘(235-239)만 JP 복사, 공백용(0,91)은 투명 유지
    for &slot in &RESERVED_SLOTS {
        if slot == 0 || slot == 91 { continue; } // 공백 셀 — 투명 유지
        let row = slot as u32 / COLS;
        let col = slot as u32 % COLS;
        if PRESERVE_ROWS.contains(&row) { continue; }
        if !HANGUL_ROWS.contains(&row) { continue; }
        let cx = (col * CELL) as usize;
        let cy = (row * CELL) as usize;
        for y in 0..CELL as usize {
            let off = ((cy + y) * TEX_W as usize + cx) * 4;
            let len = CELL as usize * 4;
            rgba[off..off + len].copy_from_slice(&jp_rgba[off..off + len]);
        }
    }

    // 기호 행 (rows 10-11) — 우리 폰트로 렌더링
    {
        let sym_config = crate::font::FontConfig {
            font_size,
            outline_px: 2,
            cell_size: CELL,
            alpha_threshold: 32,
        };
        for &(slot, ch) in &RENDER_SYMBOL_ROWS {
            let cell_rgba = crate::font::render_glyph_cell(font, ch, &sym_config);
            let row = slot as u32 / COLS;
            let col = slot as u32 % COLS;
            let cx = (col * CELL) as usize;
            let cy = (row * CELL) as usize;
            for y in 0..CELL as usize {
                let src_off = y * CELL as usize * 4;
                let dst_off = ((cy + y) * TEX_W as usize + cx) * 4;
                let len = CELL as usize * 4;
                rgba[dst_off..dst_off + len].copy_from_slice(&cell_rgba[src_off..src_off + len]);
            }
        }
    }

    // 한글 글리프 렌더링
    let config = FontConfig {
        font_size,
        outline_px: 2,
        cell_size: CELL,
        alpha_threshold: 32,
    };

    let mut encoding = FontNazoEncoding {
        char_to_slot: HashMap::new(),
        slot_chars: vec![None; TOTAL_SLOTS],
        hangul_capacity,
    };

    // 고정 배치 슬롯 셋 (순차 배치에서 제외)
    let pinned_set: HashSet<u16> = PINNED_SLOTS.iter().map(|&(s, _)| s).collect();
    // 1단계: 고정 슬롯에 한글 배치 (퍼즐 조건 타일)
    for &(slot, ch) in &PINNED_SLOTS {
        let col = slot % COLS as u16;
        let row = slot / COLS as u16;
        let cell_rgba = font::render_glyph_cell(font, ch, &config);
        let cx = (col as u32 * CELL) as usize;
        let cy = (row as u32 * CELL) as usize;
        for y in 0..CELL as usize {
            for x in 0..CELL as usize {
                let src = (y * CELL as usize + x) * 4;
                let dst = ((cy + y) * TEX_W as usize + cx + x) * 4;
                rgba[dst..dst + 4].copy_from_slice(&cell_rgba[src..src + 4]);
            }
        }
        encoding.char_to_slot.insert(ch, slot);
        encoding.slot_chars[slot as usize] = Some(ch);
    }

    // 2단계: 나머지 한글 순차 배치 — 예약/고정 슬롯 스킵
    let mut char_idx = 0;
    for &row in &HANGUL_ROWS {
        for col in 0..COLS {
            if char_idx >= chars.len() {
                break;
            }
            let slot = (row * COLS + col) as u16;
            if RESERVED_SLOTS.contains(&(slot as u8)) {
                continue;
            }
            if pinned_set.contains(&slot) {
                continue; // 고정 배치 슬롯 — 건너뜀
            }
            // 고정 배치에서 이미 등록된 문자 건너뜀
            while char_idx < chars.len() && encoding.char_to_slot.contains_key(&chars[char_idx]) {
                char_idx += 1;
            }
            if char_idx >= chars.len() {
                break;
            }
            let ch = chars[char_idx];

            // 32×32 셀 렌더링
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
            encoding.slot_chars[slot as usize] = Some(ch);
            char_idx += 1;
        }
    }

    // 오버플로우 글자는 MODE_KAN에서 처리 (fontnazo에서는 배치하지 않음)
    // char_idx가 chars.len()보다 작으면 나머지는 MODE_KAN에 배치 예정
    encoding.hangul_capacity = char_idx; // 실제 배치된 수

    Ok((rgba, encoding))
}

/// FONTNAZO 텍스처(ARGB1555 SquareTwiddled → CNX)를 생성하고 인코딩 테이블을 반환.
pub fn generate_fontnazo(
    font: &fontdue::Font,
    chars: &[char],
    jp_fontnazo_dec: &[u8],
    font_size: f32,
) -> Result<(Vec<u8>, FontNazoEncoding)> {
    let (rgba, encoding) = generate_fontnazo_rgba(font, chars, jp_fontnazo_dec, font_size)?;

    let atlas = FontAtlas {
        name: "FONTNAZO".to_string(),
        width: TEX_W,
        height: TEX_H,
        rgba,
        chars: encoding.slot_chars.clone(),
        columns: COLS,
        rows: ROWS,
    };

    let pvr_bytes = font::atlas_to_pvr_twiddled_bytes(&atlas);
    let cnx_bytes = compression::compress(&pvr_bytes, b"pvr");

    Ok((cnx_bytes, encoding))
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_hangul_capacity() {
        let cap = HANGUL_ROWS.len() * COLS as usize
            - RESERVED_SLOTS.len();
        // 13×16 - 7(reserved) = 201 가용 슬롯.
        // 고정 배치(PINNED_SLOTS) 43개는 이 중에서 사용.
        assert_eq!(cap, 201);
        assert_eq!(PINNED_SLOTS.len(), 15);
        assert_eq!(cap - PINNED_SLOTS.len(), 186);
    }

    #[test]
    fn test_preserve_rows_no_overlap() {
        for &hr in &HANGUL_ROWS {
            assert!(!PRESERVE_ROWS.contains(&hr), "행 {hr}이 보존/한글 양쪽에 포함");
        }
    }

    #[test]
    #[ignore] // ROM 파일 필요 (FONTNAZO.dec): cargo test -- --ignored
    fn test_generate_fontnazo() {
        let font_data = std::fs::read("assets/fonts/NEXONLv2Gothic.ttf")
            .expect("폰트 필요");
        let font = fontdue::Font::from_bytes(font_data.as_slice(), fontdue::FontSettings::default())
            .expect("폰트 로드 실패");
        let jp_dec = std::fs::read("out/extract_jp/FONTNAZO.dec")
            .expect("JP FONTNAZO.dec 필요");

        let chars: Vec<char> = "가나다라마바사".chars().collect();
        let (cnx, enc) = generate_fontnazo(&font, &chars, &jp_dec, 24.0).unwrap();

        assert!(cnx.starts_with(b"CNX"), "CNX 매직");
        assert_eq!(enc.char_to_slot.len(), 7);
        assert_eq!(enc.char_to_slot[&'가'], 1); // 행0, 열1 (slot 0은 예약)
        assert_eq!(enc.char_to_slot[&'나'], 2); // 행0, 열2
    }

    #[test]
    #[ignore] // ROM 파일 필요 (FONTDRAW.dec): cargo test -- --ignored
    fn test_generate_fontdraw() {
        let font_data = std::fs::read("assets/fonts/NEXONLv2Gothic.ttf")
            .expect("폰트 필요");
        let font = fontdue::Font::from_bytes(font_data.as_slice(), fontdue::FontSettings::default())
            .expect("폰트 로드 실패");

        // mode_encode_palette()로 테스트 팔레트 생성 (JP 바이너리 불필요)
        let palette = pvr::mode_encode_palette();

        let chars: Vec<char> = "가나다라마바사".chars().collect();
        let jp_fd_dec = std::fs::read("out/extract_jp/FONTDRAW.dec")
            .expect("JP FONTDRAW.dec 필요");
        let (cnx, enc) = crate::fontdraw::generate_fontdraw(&font, &chars, &jp_fd_dec, 24.0, &palette).unwrap();

        assert!(cnx.starts_with(b"CNX"), "CNX 매직");
        assert_eq!(enc.char_to_slot.len(), 7);
        assert_eq!(enc.char_to_slot[&'가'], 1); // 행0, 열1 (slot 0은 예약)
        assert!(cnx.len() > 100, "FONTDRAW CNX 크기 너무 작음: {}", cnx.len());
    }
}
