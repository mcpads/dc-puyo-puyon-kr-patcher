//! 한글 폰트 아틀라스 생성.
//!
//! TTF → 32×32 글리프 셀 → PVR(ARGB1555) 텍스처 생성.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use crate::pvr::twiddle_index;

/// 폰트 생성 설정.
pub struct FontConfig {
    pub font_size: f32,
    pub outline_px: u32,
    pub cell_size: u32,
    pub alpha_threshold: u8,
}

impl Default for FontConfig {
    fn default() -> Self {
        Self {
            font_size: 24.0,
            outline_px: 2,
            cell_size: 32,
            alpha_threshold: 32,
        }
    }
}

/// 생성된 텍스처 아틀라스.
pub struct FontAtlas {
    pub name: String,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
    pub chars: Vec<Option<char>>,
    pub columns: u32,
    pub rows: u32,
}

// ---------------------------------------------------------------------------
// 폰트 뱅크 레이아웃 — 모든 슬롯/인덱스/텍스처 상수의 단일 소스
// ---------------------------------------------------------------------------

/// 뱅크별 슬롯 수: [HIRA, KATA, KANJI].
/// 텍스처 크기에서 파생: cols(=width/cell) × rows(=height/cell).
pub const BANK_SIZES: [usize; 3] = [80, 80, 128];

/// 뱅크별 텍스처 크기: [(width, height); 3].
pub const BANK_TEXTURES: [(u32, u32); 3] = [(512, 256), (512, 256), (512, 256)];

/// 뱅크별 글리프 인덱스 시작 오프셋 (누적합).
pub const BANK_OFFSETS: [u16; 3] = [0, 80, 160];

/// NUMBER 텍스처 글리프 인덱스 시작 = BANK_SIZES 합계.
/// 렌더러 바이너리의 뱅크 경계 테이블 [4]와 일치해야 함.
pub const NUMBER_BASE: u16 = (BANK_SIZES[0] + BANK_SIZES[1] + BANK_SIZES[2]) as u16;

// ---------------------------------------------------------------------------
// 확장 슬롯 상수 — 추가 텍스처 등록 없이 기존 물리 슬롯 재사용
// ---------------------------------------------------------------------------

/// 원본 NUMBER 라우팅 엔트리 수.
pub const NUMBER_ORIGINAL_SLOTS: usize = 44;

/// HIRA 숨은 물리 슬롯 시작. 원본은 0-79만 쓰지만 텍스처는 128칸이다.
pub const HIDDEN_BANK_SLOT_START: usize = 80;

/// HIRA ext 시작 인덱스 (원본 332개 라우팅 엔트리 뒤).
pub const HIRA_EXT_BASE: u16 = NUMBER_BASE + NUMBER_ORIGINAL_SLOTS as u16;

/// HIRA ext 슬롯 수 (HIRA 512×256 하반부, rows 5-7).
pub const HIRA_EXT_SLOTS: usize = 48;

/// KATA ext 시작 인덱스.
pub const KATA_EXT_BASE: u16 = HIRA_EXT_BASE + HIRA_EXT_SLOTS as u16;

/// KATA ext 슬롯 수 (KATA 512×256 하반부, rows 5-7).
pub const KATA_EXT_SLOTS: usize = 48;

/// NUMBER ext 시작 인덱스.
pub const NUMBER_EXT_BASE: u16 = KATA_EXT_BASE + KATA_EXT_SLOTS as u16;

/// NUMBER ext 슬롯 수. 원본 NUMBER의 안전한 빈 영역은 row 5 col 4 이후뿐이다.
pub const NUMBER_EXT_SLOTS: usize = 20;

/// 스토리 렌더러의 공백 글리프. `0x013C = NUMBER_BASE + 28`.
pub const NUMBER_SPACE_SLOT: usize = 28;

/// NUMBER ext가 사용할 물리 슬롯.
/// 원본 기호/특수 글리프가 직접 참조하는 slot 0-43은 모두 보존한다.
pub const NUMBER_EXT_PHYSICAL_SLOTS: [usize; NUMBER_EXT_SLOTS] = [
    44, 45, 46, 47, 48, 49, 50, 51,
    52, 53, 54, 55, 56, 57, 58, 59,
    60, 61, 62, 63,
];

/// NUMBER에서 원본 픽셀 대신 KO 폰트로 다시 그릴 일반 문자 슬롯.
/// 숫자/구두점/공백/말줄임표는 한글 글리프와 스타일을 맞추고,
/// 하트/별/음표/도형/이모지 아이콘 영역(slot 30-43)은 원본을 보존한다.
pub const NUMBER_FONT_REBUILD_PHYSICAL_SLOTS: [usize; 30] = [
    0, 1, 2, 3, 4, 5, 6, 7,
    8, 9, 10, 11, 12, 13, 14, 15,
    16, 17, 18, 19, 20, 21, 22, 23,
    24, 25, 26, 27, 28, 29,
];

/// 확장 후 라우팅 테이블 엔트리 수.
pub const ROUTED_GLYPH_COUNT: usize = NUMBER_EXT_BASE as usize + NUMBER_EXT_SLOTS;

/// 한글 전체 용량 (NUMBER 제외).
pub const TOTAL_KO_CAPACITY: usize =
    BANK_SIZES[0] + BANK_SIZES[1] + BANK_SIZES[2]
    + HIRA_EXT_SLOTS + KATA_EXT_SLOTS + NUMBER_EXT_SLOTS;

/// 원본 ROM의 뱅크 레이아웃 (패치 전 검증용).
pub mod original {
    /// 원본 뱅크 크기: HIRA 80 + KATA 80 + KANJI 128 = 288.
    pub const BANK_SIZES: [usize; 3] = [80, 80, 128];
    /// 원본 NUMBER 시작 인덱스 (뱅크 경계 테이블 [4]).
    pub const NUMBER_START: u32 = 320;
    /// 원본 KANJI 텍스처 높이.
    pub const KANJI_HEIGHT: u32 = 256;
    /// 원본 KANJI 슬롯 수 (Type A [6]).
    pub const KANJI_SLOTS: u32 = 128;
}

/// 글리프 인덱스 ↔ 유니코드 문자 양방향 매핑.
pub struct GlyphMapping {
    pub char_to_index: HashMap<char, u16>,
    pub index_to_char: HashMap<u16, char>,
}

impl GlyphMapping {
    /// 아틀라스 배치 결과 + 특수 문자로 매핑 생성.
    ///
    /// 원본 뱅크(HIRA 0-79, KATA 80-159, KANJI 160-287)에 더해
    /// HIRA/KATA 숨은 행과 NUMBER 재사용 슬롯도 매핑한다.
    pub fn from_atlases(atlases: &[FontAtlas], number_atlas: &FontAtlas) -> Self {
        let mut char_to_index = HashMap::new();
        let mut index_to_char = HashMap::new();

        // 원본 뱅크 매핑
        for (tex_idx, atlas) in atlases.iter().enumerate() {
            let bank_size = BANK_SIZES[tex_idx];
            let bank_offset = BANK_OFFSETS[tex_idx];
            for slot in 0..bank_size.min(atlas.chars.len()) {
                if let Some(ch) = atlas.chars[slot] {
                    let index = bank_offset + slot as u16;
                    char_to_index.entry(ch).or_insert(index);
                    index_to_char.entry(index).or_insert(ch);
                }
            }
        }

        // HIRA ext: atlas[0] slots 80-127 → glyph index 332+
        if !atlases.is_empty() {
            let hira = &atlases[0];
            for i in 0..HIRA_EXT_SLOTS.min(hira.chars.len().saturating_sub(HIDDEN_BANK_SLOT_START)) {
                let slot = HIDDEN_BANK_SLOT_START + i;
                if let Some(ch) = hira.chars[slot] {
                    let index = HIRA_EXT_BASE + i as u16;
                    char_to_index.entry(ch).or_insert(index);
                    index_to_char.entry(index).or_insert(ch);
                }
            }
        }

        // KATA ext: atlas[1] slots 80-127 → glyph index 380+
        if atlases.len() > 1 {
            let kata = &atlases[1];
            for i in 0..KATA_EXT_SLOTS.min(kata.chars.len().saturating_sub(HIDDEN_BANK_SLOT_START)) {
                let slot = HIDDEN_BANK_SLOT_START + i;
                if let Some(ch) = kata.chars[slot] {
                    let index = KATA_EXT_BASE + i as u16;
                    char_to_index.entry(ch).or_insert(index);
                    index_to_char.entry(index).or_insert(ch);
                }
            }
        }

        // NUMBER ext: selected physical slots → glyph index 428+
        for (i, &slot) in NUMBER_EXT_PHYSICAL_SLOTS.iter().enumerate() {
            if let Some(Some(ch)) = number_atlas.chars.get(slot) {
                let index = NUMBER_EXT_BASE + i as u16;
                char_to_index.entry(*ch).or_insert(index);
                index_to_char.entry(index).or_insert(*ch);
            }
        }

        // 특수 문자 (GlyphTable 기반)
        char_to_index.insert(' ', 0x013C);
        char_to_index.insert('…', 0x8000);
        char_to_index.insert('！', 0x8001);

        // NUMBER 텍스처 역매핑 (원본 ROM에 이미 존재하는 글리프)
        for &(slot, ch) in NUMBER_SLOTS {
            if NUMBER_EXT_PHYSICAL_SLOTS.contains(&slot) {
                continue;
            }
            let index = NUMBER_BASE + slot as u16;
            char_to_index.entry(ch).or_insert(index);
            index_to_char.entry(index).or_insert(ch);
        }

        Self { char_to_index, index_to_char }
    }
}

/// 번역 JSON의 ko 필드에서 렌더링 대상 문자를 수집한다.
/// ctrl 태그 `{ctrl:...}` 내부, `%s` 포맷, `\\n` `\\0` `\\1` 이스케이프는 제외.
///
/// 사용 빈도 내림차순으로 정렬하여, 슬롯 초과 시 가장 드문 글자가 잘리도록 한다.
pub fn collect_render_chars(translations_dir: &Path) -> Result<Vec<char>> {
    use std::collections::HashMap;
    let mut freq: HashMap<char, usize> = HashMap::new();

    for subdir in &["needs_review", "needs_human_review", "complete"] {
        let dir = translations_dir.join(subdir);
        if !dir.exists() {
            continue;
        }
        for entry in std::fs::read_dir(&dir)? {
            let entry = entry?;
            let path = entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let content = std::fs::read_to_string(&path)?;
            if let Ok(json) = serde_json::from_str::<serde_json::Value>(&content) {
                extract_render_chars_from_json_freq(&json, &mut freq);
            }
        }
    }

    // 빈도 내림차순 → 동일 빈도면 문자 코드 오름차순
    let mut sorted: Vec<char> = freq.keys().copied().collect();
    sorted.sort_by(|a, b| {
        freq[b].cmp(&freq[a]).then(a.cmp(b))
    });
    Ok(sorted)
}

/// NUMBER 텍스처에 있는 기호/숫자 또는 엔진 특수코드.
/// 이들은 HIRA/KATA/KANJI가 아닌 NUMBER 텍스처에서 렌더링된다.
pub fn is_number_or_special(ch: char) -> bool {
    matches!(ch,
        '0'..='9' | '!' | '"' | '#' | '$' | '%' | '&' | '(' | ')' | '?' |
        '「' | '」' | '~' | '.' | ',' | '・' | '-' |
        '♥' | '☆' | '★' | '♪' | '○' | '●' | '×' | '△' | '□' |
        '…' | '！'
    )
}

/// ko 문자열에서 렌더링 대상 문자의 빈도를 카운트.
/// NUMBER 텍스처 기호와 엔진 특수코드는 제외.
fn extract_visible_chars_freq(ko: &str, freq: &mut std::collections::HashMap<char, usize>) {
    let mut it = ko.chars().peekable();
    while let Some(ch) = it.next() {
        match ch {
            '{' => {
                for c in it.by_ref() {
                    if c == '}' { break; }
                }
            }
            '%' => { it.next(); }
            '\\' => { it.next(); }
            ' ' | '\t' | '\n' | '\r' => {}
            _ => {
                if !is_number_or_special(ch) {
                    *freq.entry(ch).or_insert(0) += 1;
                }
            }
        }
    }
}

fn extract_render_chars_from_json_freq(
    val: &serde_json::Value,
    freq: &mut std::collections::HashMap<char, usize>,
) {
    match val {
        serde_json::Value::Object(map) => {
            if let Some(serde_json::Value::String(ko)) = map.get("ko") {
                extract_visible_chars_freq(ko, freq);
            }
            for v in map.values() {
                extract_render_chars_from_json_freq(v, freq);
            }
        }
        serde_json::Value::Array(arr) => {
            for v in arr {
                extract_render_chars_from_json_freq(v, freq);
            }
        }
        _ => {}
    }
}

/// TTF 폰트를 로드하고 HIRA/KATA/KANJI/NUMBER 아틀라스를 생성한다.
///
/// 뱅크 레이아웃 (원본 + 확장):
/// - HIRA: 80슬롯 (인덱스 0-79) + ext 48슬롯 (인덱스 332-379), 512×256
/// - KATA: 80슬롯 (인덱스 80-159) + ext 48슬롯 (인덱스 380-427), 512×256
/// - KANJI: 128슬롯 (인덱스 160-287), 512×256
/// - NUMBER: 원본 기호 + ext 20슬롯 (인덱스 428-447), 256×256
///   총 404슬롯. 추가 텍스처 등록은 하지 않는다.
pub fn generate_atlases(
    font: &fontdue::Font,
    chars: &[char],
    config: &FontConfig,
) -> Result<(Vec<FontAtlas>, FontAtlas, GlyphMapping)> {

    let tex_names = ["HIRA", "KATA", "KANJI"];
    let original_capacity: usize = BANK_SIZES.iter().sum();

    // Phase 1: 원본 뱅크 (HIRA 80, KATA 80, KANJI 128)
    let mut atlases = Vec::new();
    let mut char_cursor = 0usize;

    for (tex_idx, &name) in tex_names.iter().enumerate() {
        let (tex_w, tex_h) = BANK_TEXTURES[tex_idx];
        let cols = tex_w / config.cell_size;
        let rows = tex_h / config.cell_size;
        let physical_slots = (cols * rows) as usize;
        let bank_size = BANK_SIZES[tex_idx];
        let chars_to_place = bank_size.min(chars.len().saturating_sub(char_cursor));

        let mut rgba = vec![0u8; (tex_w * tex_h * 4) as usize];
        let mut slot_chars = vec![None; physical_slots];

        for slot in 0..chars_to_place {
            let ch = chars[char_cursor + slot];
            let cell = render_glyph_cell(font, ch, config);
            let col = (slot as u32) % cols;
            let row = (slot as u32) / cols;
            blit_cell(&mut rgba, tex_w, col * config.cell_size, row * config.cell_size,
                      &cell, config.cell_size);
            slot_chars[slot] = Some(ch);
        }

        atlases.push(FontAtlas {
            name: name.to_string(),
            width: tex_w,
            height: tex_h,
            rgba,
            chars: slot_chars,
            columns: cols,
            rows,
        });

        println!("  {} — {}개 글리프 배치 ({}×{}, {}슬롯 중 {}개 사용)",
            name, chars_to_place, tex_w, tex_h, bank_size, chars_to_place);
        char_cursor += chars_to_place;
    }

    // Phase 2: HIRA ext (chars[288..336] → HIRA atlas slots 80-127)
    place_bank_ext(
        font,
        config,
        chars,
        &mut char_cursor,
        &mut atlases[0],
        HIDDEN_BANK_SLOT_START,
        HIRA_EXT_SLOTS,
        "HIRA ext",
    );

    // Phase 3: KATA ext (chars[336..384] → KATA atlas slots 80-127)
    place_bank_ext(
        font,
        config,
        chars,
        &mut char_cursor,
        &mut atlases[1],
        HIDDEN_BANK_SLOT_START,
        KATA_EXT_SLOTS,
        "KATA ext",
    );

    // Phase 4: NUMBER ext (chars[384..404] → safe NUMBER blank tail slots)
    let number_ext_count = NUMBER_EXT_SLOTS.min(chars.len().saturating_sub(char_cursor));
    let number_ext_chars: Vec<char> =
        chars[char_cursor..char_cursor + number_ext_count].to_vec();
    char_cursor += number_ext_count;
    let number_atlas = generate_number_atlas(font, config, &number_ext_chars)
        .context("NUMBER 아틀라스 생성 실패")?;

    if chars.len() > TOTAL_KO_CAPACITY {
        let overflow = chars.len() - TOTAL_KO_CAPACITY;
        eprintln!("  경고: {}개 글자가 {}슬롯을 초과합니다!", overflow, TOTAL_KO_CAPACITY);
    } else {
        let placed = char_cursor.min(chars.len());
        println!("  총 {}개 글리프 배치 / {}슬롯 가용 (원본 {} + 확장 {})",
            placed, TOTAL_KO_CAPACITY, original_capacity,
            HIRA_EXT_SLOTS + KATA_EXT_SLOTS + NUMBER_EXT_SLOTS);
    }

    let mapping = GlyphMapping::from_atlases(&atlases, &number_atlas);
    Ok((atlases, number_atlas, mapping))
}

fn place_bank_ext(
    font: &fontdue::Font,
    config: &FontConfig,
    chars: &[char],
    char_cursor: &mut usize,
    atlas: &mut FontAtlas,
    start_slot: usize,
    capacity: usize,
    label: &str,
) {
    let count = capacity.min(chars.len().saturating_sub(*char_cursor));
    if count == 0 {
        return;
    }

    let cols = atlas.columns;
    for i in 0..count {
        let ch = chars[*char_cursor + i];
        let slot = start_slot + i;
        let cell = render_glyph_cell(font, ch, config);
        let col = (slot as u32) % cols;
        let row = (slot as u32) / cols;
        blit_cell(&mut atlas.rgba, atlas.width,
                  col * config.cell_size, row * config.cell_size,
                  &cell, config.cell_size);
        atlas.chars[slot] = Some(ch);
    }
    println!("  {} — {}개 글리프 배치 (슬롯 {}~{})",
        label, count, start_slot, start_slot + count - 1);
    *char_cursor += count;
}

/// 단일 글리프를 32×32 RGBA 셀로 렌더링 (흰색 채움 + 검은 윤곽선).
///
/// `pvr::render_outlined_glyph()`에 위임하여 3중 복제를 방지한다.
pub fn render_glyph_cell(
    font: &fontdue::Font,
    ch: char,
    config: &FontConfig,
) -> Vec<u8> {
    let cs = config.cell_size;
    let mut cell = vec![0u8; (cs * cs * 4) as usize];

    let (metrics, bitmap) = font.rasterize(ch, config.font_size);
    if metrics.width == 0 || metrics.height == 0 {
        return cell;
    }

    let gw = metrics.width as i32;
    let gh = metrics.height as i32;

    // X: 수평 중앙 배치
    let gx = ((cs as i32 - gw) / 2).max(0);

    // Y: 베이스라인 기준 배치 (기호가 셀 중간에 뜨는 문제 방지)
    let gy = if let Some(lm) = font.horizontal_line_metrics(config.font_size) {
        let ascent = lm.ascent.ceil() as i32;
        let descent = (-lm.descent).ceil() as i32;
        let font_height = ascent + descent;
        let pad = ((cs as i32 - font_height) / 2).max(0);
        let baseline = pad + ascent;
        (baseline - metrics.ymin - gh).max(0)
    } else {
        ((cs as i32 - gh) / 2).max(0) // fallback: 중앙 배치
    };

    let mut canvas = crate::pvr::RgbaCanvas::new(&mut cell, cs as usize, cs as usize);
    crate::pvr::render_outlined_glyph(
        &mut canvas,
        gx, gy,
        &bitmap, gw, gh,
        (255, 255, 255),   // 흰색 채움
        (0, 0, 0),         // 검은 윤곽선
        config.outline_px as i32,
        config.alpha_threshold,
    );

    cell
}

fn blit_cell(dst: &mut [u8], dst_w: u32, dx: u32, dy: u32, cell: &[u8], cs: u32) {
    for y in 0..cs {
        for x in 0..cs {
            let si = ((y * cs + x) * 4) as usize;
            let di = (((dy + y) * dst_w + dx + x) * 4) as usize;
            if di + 3 < dst.len() {
                dst[di] = cell[si];
                dst[di + 1] = cell[si + 1];
                dst[di + 2] = cell[si + 2];
                dst[di + 3] = cell[si + 3];
            }
        }
    }
}

// ── PVR 인코딩 ─────────────────────────────────────────

/// GBIX 헤더 (16바이트): 게임 PVR 로더가 GBIX+PVRT 형식을 기대.
/// global_index=0, JP 원본과 동일한 포맷.
const GBIX_HEADER: [u8; 16] = [
    b'G', b'B', b'I', b'X', // magic
    0x08, 0x00, 0x00, 0x00, // size = 8 (global_index 이후 PVRT까지)
    0x00, 0x00, 0x00, 0x00, // global_index = 0
    0x20, 0x20, 0x20, 0x20, // padding (JP 원본과 동일)
];

pub(crate) use crate::pvr::rgba_to_argb1555;

/// FontAtlas를 PVR(ARGB1555 Rectangle) 바이트 데이터로 변환.
pub fn atlas_to_pvr_bytes(atlas: &FontAtlas) -> Vec<u8> {
    let pixel_count = (atlas.width * atlas.height) as usize;
    let data_size = pixel_count * 2; // 16bpp

    // GBIX 헤더 (16바이트) + PVRT 헤더 (16바이트) + 픽셀 데이터
    let pvrt_total = 8 + data_size; // data_size 필드 이후의 크기 (8 + pixel data)
    let mut buf = Vec::with_capacity(GBIX_HEADER.len() + 16 + data_size);

    // GBIX 헤더 (게임 로더가 GBIX+PVRT 형식을 기대)
    buf.extend_from_slice(&GBIX_HEADER);

    // PVRT 매직
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    // pixel_format: ARGB1555 (0x00)
    buf.push(0x00);
    // texture_type: Rectangle (0x09)
    buf.push(0x09);
    // padding
    buf.extend_from_slice(&0u16.to_le_bytes());
    // width, height
    buf.extend_from_slice(&(atlas.width as u16).to_le_bytes());
    buf.extend_from_slice(&(atlas.height as u16).to_le_bytes());

    // 픽셀 데이터 (리니어, row-major)
    for i in 0..pixel_count {
        let si = i * 4;
        let r = atlas.rgba[si];
        let g = atlas.rgba[si + 1];
        let b = atlas.rgba[si + 2];
        let a = atlas.rgba[si + 3];
        let pixel = rgba_to_argb1555(r, g, b, a);
        buf.extend_from_slice(&pixel.to_le_bytes());
    }

    buf
}

/// FontAtlas를 PVR(ARGB1555 SquareTwiddled) 바이트 데이터로 변환.
/// 정사각형 텍스처용 (NUMBER 256×256 등).
pub fn atlas_to_pvr_twiddled_bytes(atlas: &FontAtlas) -> Vec<u8> {
    assert_eq!(atlas.width, atlas.height, "twiddled PVR은 정사각형이어야 합니다");
    let w = atlas.width as usize;
    let h = atlas.height as usize;
    let pixel_count = w * h;
    let data_size = pixel_count * 2; // 16bpp

    let pvrt_total = 8 + data_size;
    let mut buf = Vec::with_capacity(GBIX_HEADER.len() + 16 + data_size);

    // GBIX 헤더 (게임 로더가 GBIX+PVRT 형식을 기대)
    buf.extend_from_slice(&GBIX_HEADER);

    // PVRT 헤더
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x00); // pixel_format: ARGB1555
    buf.push(0x01); // texture_type: SquareTwiddled
    buf.extend_from_slice(&0u16.to_le_bytes()); // padding
    buf.extend_from_slice(&(atlas.width as u16).to_le_bytes());
    buf.extend_from_slice(&(atlas.height as u16).to_le_bytes());

    // twiddled 픽셀 데이터
    let mut twiddled = vec![0u16; pixel_count];
    for y in 0..h {
        for x in 0..w {
            let si = (y * w + x) * 4;
            let pixel = rgba_to_argb1555(
                atlas.rgba[si],
                atlas.rgba[si + 1],
                atlas.rgba[si + 2],
                atlas.rgba[si + 3],
            );
            let ti = twiddle_index(x, y);
            if ti < pixel_count {
                twiddled[ti] = pixel;
            }
        }
    }
    for pixel in &twiddled {
        buf.extend_from_slice(&pixel.to_le_bytes());
    }

    buf
}

// twiddle_index는 crate::pvr::twiddle_index 사용

/// NUMBER 텍스처용 슬롯 배치 정보.
pub const NUMBER_SLOTS: &[(usize, char)] = &[
    (0, '1'), (1, '2'), (2, '3'), (3, '4'), (4, '5'),
    (5, '6'), (6, '7'), (7, '8'), (8, '9'), (9, '0'),
    (10, '!'), (11, '"'), (12, '#'), (13, '$'), (14, '%'), (15, '&'),
    (16, '('), (17, ')'), (18, '?'), (19, '「'), (20, '」'),
    (21, '~'), (22, '.'), (23, ','), (24, '・'),
    (25, '"'), (26, '~'),
    (27, '-'), (28, ' '), (29, '…'), (30, '♥'), (31, '☆'),
    (32, '★'), (33, '♪'), (34, '○'), (35, '●'), (36, '×'),
    (37, '△'), (38, '□'),
];

/// NUMBER 텍스처를 한글 폰트로 리렌더링.
/// 256×256, 8×8 그리드(32×32 셀), 64 슬롯.
/// 원본 기호/특수 글리프 영역을 보존하고, 안전한 빈 tail 20슬롯만 한글 ext로 재사용한다.
pub fn generate_number_atlas(
    font: &fontdue::Font,
    config: &FontConfig,
    ext_chars: &[char],
) -> Result<FontAtlas> {

    let tex_w = 256u32;
    let tex_h = 256u32;
    let cols = tex_w / config.cell_size; // 8
    let rows = tex_h / config.cell_size; // 8
    let total_slots = (cols * rows) as usize; // 64

    let mut rgba = vec![0u8; (tex_w * tex_h * 4) as usize];
    let mut slot_chars = vec![None; total_slots];

    let mut rendered = 0;
    for &(slot, ch) in NUMBER_SLOTS {
        if NUMBER_EXT_PHYSICAL_SLOTS.contains(&slot) {
            continue;
        }
        if slot >= total_slots {
            continue;
        }
        let cell = render_glyph_cell(font, ch, config);
        let col = (slot as u32) % cols;
        let row = (slot as u32) / cols;
        let dx = col * config.cell_size;
        let dy = row * config.cell_size;
        blit_cell(&mut rgba, tex_w, dx, dy, &cell, config.cell_size);
        slot_chars[slot] = Some(ch);
        rendered += 1;
    }

    let mut ext_rendered = 0;
    for (i, &ch) in ext_chars.iter().take(NUMBER_EXT_SLOTS).enumerate() {
        let slot = NUMBER_EXT_PHYSICAL_SLOTS[i];
        if slot >= total_slots {
            continue;
        }
        let cell = render_glyph_cell(font, ch, config);
        let col = (slot as u32) % cols;
        let row = (slot as u32) / cols;
        let dx = col * config.cell_size;
        let dy = row * config.cell_size;
        blit_cell(&mut rgba, tex_w, dx, dy, &cell, config.cell_size);
        slot_chars[slot] = Some(ch);
        ext_rendered += 1;
    }

    println!("  NUMBER — {}개 기호 보존 + {}개 ext 렌더링 ({}×{}, {}슬롯)",
        rendered, ext_rendered, tex_w, tex_h, total_slots);

    Ok(FontAtlas {
        name: "NUMBER".to_string(),
        width: tex_w,
        height: tex_h,
        rgba,
        chars: slot_chars,
        columns: cols,
        rows,
    })
}

/// FontAtlas를 PVR(ARGB1555 Rectangle) 파일로 저장.
pub fn save_pvr(atlas: &FontAtlas, path: &Path) -> Result<()> {
    let buf = atlas_to_pvr_bytes(atlas);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    std::fs::write(path, &buf)?;
    Ok(())
}

/// FontAtlas를 PNG로 저장 (검증용).
pub fn save_png(atlas: &FontAtlas, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(path)?;
    let w = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, atlas.width, atlas.height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().context("PNG 헤더 쓰기 실패")?;
    writer.write_image_data(&atlas.rgba).context("PNG 데이터 쓰기 실패")?;
    Ok(())
}

/// 글리프 매핑 JSON 저장.
pub fn save_mapping(atlas: &FontAtlas, config: &FontConfig, path: &Path) -> Result<()> {
    let mut entries = Vec::new();
    for (i, ch) in atlas.chars.iter().enumerate() {
        let col = (i as u32) % atlas.columns;
        let row = (i as u32) / atlas.columns;
        entries.push(serde_json::json!({
            "index": i,
            "row": row,
            "col": col,
            "x": col * config.cell_size,
            "y": row * config.cell_size,
            "char": ch.map(|c| c.to_string()).unwrap_or_default(),
            "empty": ch.is_none(),
        }));
    }

    let used = atlas.chars.iter().filter(|c| c.is_some()).count();
    let map = serde_json::json!({
        "texture": atlas.name,
        "texture_width": atlas.width,
        "texture_height": atlas.height,
        "pixel_format": "Argb1555",
        "texture_type": "Rectangle",
        "cell_size": config.cell_size,
        "columns": atlas.columns,
        "rows": atlas.rows,
        "total_slots": atlas.chars.len(),
        "used_slots": used,
        "font_size": config.font_size,
        "outline_px": config.outline_px,
        "glyphs": entries,
    });

    let json = serde_json::to_string_pretty(&map)?;
    std::fs::write(path, json)?;
    Ok(())
}

#[cfg(test)]
#[path = "font_tests.rs"]
mod tests;
