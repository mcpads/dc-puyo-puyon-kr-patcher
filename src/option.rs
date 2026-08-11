//! OPTION 메뉴 한글 패치.
//!
//! OPTION.CNX 텍스처의 문자 타일을 한글 음절로 교체하고,
//! 1ST_READ.BIN의 UV/advance width 배열을 갱신한다.
//!
//! ## 아키텍처
//!
//! 모든 OPTION 패치는 `OptionPatchConfig`를 통해 JSON(option_menu.json)에서
//! 한 번 로드한 설정을 공유한다. 이를 통해:
//! - inner desc 순서, title_sequences, 문자→스프라이트 매핑이 단일 소스에서 결정
//! - 텍스처 베이킹, UV 패치, 컴포지션 패치가 동일한 매핑 사용을 보장
//!
//! ## 텍스처 레이아웃
//!
//! JP 원본: 512×256 ARGB1555 Rectangle
//! - 타일 0-41: 48×48 히라가나/가타카나 (rows 0-4, 최대 10열)
//! - 타일 42-52: 32×32 보라색 영문 (NAME/SCORE 등, 위치 보존)
//!
//! 한글 패치: 동일 그리드에 한글 음절 타일 배치 (초록 채움 + 윤곽선).

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};

use crate::compression;
use crate::pvr;

// ── 텍스처 레이아웃 ──

/// 한글 타일 크기 (JP 원본과 동일).
#[cfg(test)]
const TILE_SIZE: u32 = 48;
/// 텍스처 폭 기준 타일 열 수 (512 / 48 ≈ 10).
#[allow(dead_code)]
const TILE_COLS: u32 = 10;


// ── 컴포지션 테이블 오프셋 ──

/// 타일 디스크립터 배열 (54 entries × 24B).
#[allow(dead_code)]
const DESC_OFFSET: usize = 0x11FC14;

// ── Inner Title 상수 ──

/// Inner title desc 슬롯 수.
#[allow(dead_code)]
const INNER_DESC_COUNT: usize = 8;
/// OPTION용 title_desc_ptr 슬롯 수 (ptr[0-8]). ptr[9-13]은 CONTINUE용.
#[allow(dead_code)]
const OPTION_PTR_COUNT: usize = 9;
/// Title desc pointer 배열 오프셋 (14 entries: 9 OPTION + 5 CONTINUE).
#[allow(dead_code)]
const TITLE_DESC_PTR_OFFSET: usize = 0x1201BC;
/// Inner X 좌표 배열 오프셋 (14 × f32).
#[allow(dead_code)]
const INNER_X_TABLE_OFFSET: usize = 0x120184;
/// 디스크립터 크기.
#[allow(dead_code)]
const DESC_SIZE: usize = 24;
/// JP 최대 타일 수 (좌표/포인터 배열 용량).
#[cfg(test)]
const MAX_TILES: usize = 37;
/// RAM 기준 주소.
#[allow(dead_code)]
const RAM_BASE: u32 = crate::addr::RAM_BASE;

// ── 렌더링 설정 ──

/// 알파 임계값.
const ALPHA_THRESH: u8 = 32;

// ═══════════════════════════════════════════════════════════════
// 중앙 설정 (single source of truth)
// ═══════════════════════════════════════════════════════════════

/// OPTION 타일 매핑 결과.
#[allow(dead_code)]
pub struct OptionTileMap {
    /// 한글 문자 → 스프라이트 인덱스 (0-based, 텍스처 타일 위치).
    pub char_to_sprite: BTreeMap<char, u32>,
    /// 배치된 한글 타일 수.
    pub count: u32,
    /// 각 sprite index의 (col, row) 위치 (GREEN_COLS 경계 준수).
    pub sprite_positions: Vec<(u32, u32)>,
}

/// Inner desc 슬롯 배치 (JSON inner.sprites 기반).
pub struct InnerDescEntry {
    /// desc 슬롯 번호 (0-7).
    #[allow(dead_code)]
    pub slot: usize,
    /// 문자 (None = 비활성 패딩 슬롯).
    pub ch: Option<char>,
}

/// OPTION 메뉴 전체 패치 설정 (option_menu.json에서 한 번 로드).
///
/// 모든 OPTION 패치 함수가 이 설정을 공유하여
/// 문자→스프라이트 매핑의 일관성을 보장한다.
pub struct OptionPatchConfig {
    /// Inner desc 배치 (JSON inner.sprites → desc[0-7]).
    #[allow(dead_code)]
    pub inner_descs: Vec<InnerDescEntry>,
    /// title_desc_ptr 시퀀스 (JSON inner.title_sequences).
    /// 각 항목: (모드명, desc 인덱스 배열).
    #[allow(dead_code)]
    pub title_sequences: Vec<(String, Vec<usize>)>,
    /// 텍스처에 렌더링할 고유 한글 문자 (등장순, 스프라이트 인덱스 = 위치).
    pub texture_chars: Vec<char>,
    /// mode_textures 번역: (CNX 파일명, 행별 한글 텍스트 배열).
    pub mode_translations: Vec<(String, Vec<String>)>,
    /// subtitle 번역: (CNX 파일명, 스트립 텍스트 목록).
    pub subtitle_translations: Vec<(String, Vec<String>)>,
    /// 세그먼트 한글 텍스트 (Outer desc 패치용).
    #[allow(dead_code)]
    pub segments: Vec<String>,
}

/// option_menu.json에서 전체 OPTION 패치 설정을 한 번에 로드한다.
///
/// 단일 JSON 파싱으로 inner desc 배치, title 시퀀스, 텍스처 문자 목록,
/// mode/subtitle 번역을 모두 추출한다.
pub fn load_option_config(translations_dir: &Path) -> Result<OptionPatchConfig> {
    let path = translations_dir.join("option_menu.json");
    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("option_menu.json 읽기 실패: {}", path.display()))?;
    let json: serde_json::Value =
        serde_json::from_str(&content).context("option_menu.json 파싱 실패")?;

    // 1. Inner desc 배치 (JSON inner.sprites 기반)
    let inner_descs = load_inner_descs(&json)?;

    // 2. Title sequences (JSON inner.title_sequences 기반)
    let title_sequences = load_title_sequences(&json)?;

    // 3. 텍스처 문자 수집 (inner → main_menu → segments → sub_menu 순)
    let texture_chars = collect_texture_chars(&json, &inner_descs)?;

    // 4. Mode 번역
    let mode_translations = load_mode_translations_from_json(&json)?;

    // 5. Subtitle 번역
    let subtitle_translations = load_subtitle_translations_from_json(&json)?;

    // 6. Segments (Outer desc 패치용)
    let segments = load_segments_from_json(&json);

    Ok(OptionPatchConfig {
        inner_descs,
        title_sequences,
        texture_chars,
        mode_translations,
        subtitle_translations,
        segments,
    })
}

/// JSON inner.sprites → InnerDescEntry 목록.
fn load_inner_descs(json: &serde_json::Value) -> Result<Vec<InnerDescEntry>> {
    let sprites = json
        .get("inner")
        .and_then(|v| v.get("sprites"))
        .and_then(|v| v.as_array())
        .context("inner.sprites 배열 없음")?;

    let mut entries = Vec::new();
    for sprite in sprites {
        let slot = sprite
            .get("index")
            .and_then(|v| v.as_u64())
            .context("inner.sprites[].index 필드 없음")? as usize;
        let ch = sprite.get("ko").and_then(|v| v.as_str()).and_then(|s| s.chars().next());
        entries.push(InnerDescEntry { slot, ch });
    }
    Ok(entries)
}

/// JSON inner.title_sequences → (모드명, desc 인덱스 배열) 목록.
fn load_title_sequences(json: &serde_json::Value) -> Result<Vec<(String, Vec<usize>)>> {
    let seqs = json
        .get("inner")
        .and_then(|v| v.get("title_sequences"))
        .and_then(|v| v.as_object())
        .context("inner.title_sequences 오브젝트 없음")?;

    let mut result = Vec::new();
    for (name, indices) in seqs {
        if name == "note" {
            continue;
        }
        let desc_indices: Vec<usize> = indices
            .as_array()
            .with_context(|| format!("title_sequences.{} 배열이 아님", name))?
            .iter()
            .filter_map(|v| v.as_u64().map(|n| n as usize))
            .collect();
        result.push((name.clone(), desc_indices));
    }
    Ok(result)
}

/// 텍스처에 렌더링할 고유 한글 문자를 등장순으로 수집.
///
/// 수집 순서: inner sprites (활성 문자만) → main_menu → segments → sub_menu.
/// inner sprites가 먼저 배치되어 sprite_index가 JSON 정의와 일치한다.
fn collect_texture_chars(
    json: &serde_json::Value,
    inner_descs: &[InnerDescEntry],
) -> Result<Vec<char>> {
    let mut chars = Vec::new();
    let mut seen = std::collections::HashSet::new();

    // inner sprites 먼저 (desc 순서대로 — sprite_index 보장)
    for entry in inner_descs {
        if let Some(ch) = entry.ch
            && is_hangul(ch) && seen.insert(ch) {
                chars.push(ch);
            }
    }

    // main_menu (추가 문자)
    if let Some(menu) = json.get("main_menu").and_then(|v| v.as_object()) {
        for ko in menu.values().filter_map(|v| v.as_str()) {
            for ch in ko.chars() {
                if is_hangul(ch) && seen.insert(ch) {
                    chars.push(ch);
                }
            }
        }
    }

    // segments
    if let Some(segs) = json.get("segments").and_then(|v| v.as_array()) {
        for seg in segs {
            if let Some(ko) = seg.get("ko").and_then(|v| v.as_str()) {
                for ch in ko.chars() {
                    if is_hangul(ch) && seen.insert(ch) {
                        chars.push(ch);
                    }
                }
            }
        }
    }

    // sub_menu
    if let Some(menu) = json.get("sub_menu").and_then(|v| v.as_object()) {
        for ko in menu.values().filter_map(|v| v.as_str()) {
            for ch in ko.chars() {
                if is_hangul(ch) && seen.insert(ch) {
                    chars.push(ch);
                }
            }
        }
    }

    Ok(chars)
}

fn load_mode_translations_from_json(json: &serde_json::Value) -> Result<Vec<(String, Vec<String>)>> {
    let mode_textures = json
        .get("mode_textures")
        .and_then(|v| v.as_object())
        .context("mode_textures 필드 없음")?;

    let mut result = Vec::new();
    for (key, val) in mode_textures {
        if key == "note" {
            continue;
        }
        let arr = val
            .as_array()
            .with_context(|| format!("mode_textures.{} 는 행 배열이어야 함", key))?;
        let lines: Vec<String> = arr
            .iter()
            .filter_map(|entry| entry.get("ko").and_then(|v| v.as_str()).map(String::from))
            .collect();
        anyhow::ensure!(!lines.is_empty(), "mode_textures.{} 한글 행이 비어있음", key);
        result.push((format!("{}.CNX", key), lines));
    }
    Ok(result)
}

fn load_subtitle_translations_from_json(
    json: &serde_json::Value,
) -> Result<Vec<(String, Vec<String>)>> {
    let mut results = Vec::new();
    if let Some(subs) = json.get("subtitles").and_then(|v| v.as_object()) {
        for (key, val) in subs {
            if key == "note" {
                continue;
            }
            if let Some(arr) = val.as_array() {
                let strips: Vec<String> = arr
                    .iter()
                    .filter_map(|v| v.get("ko").and_then(|k| k.as_str()).map(String::from))
                    .collect();
                results.push((format!("{}.CNX", key), strips));
            }
        }
    }
    Ok(results)
}

fn load_segments_from_json(json: &serde_json::Value) -> Vec<String> {
    json.get("segments")
        .and_then(|v| v.as_array())
        .map(|segs| {
            segs.iter()
                .filter_map(|seg| seg.get("ko").and_then(|v| v.as_str()).map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

// ═══════════════════════════════════════════════════════════════
// 공개 API (하위 호환 + 리팩토링된 버전)
// ═══════════════════════════════════════════════════════════════

/// config.texture_chars에서 OptionTileMap을 생성한다.
///
/// 보라색 타일 위치(GREEN_COLS 경계)를 건너뛰고
/// 나머지 위치에 문자를 순서대로 배치한다.
/// sprite 인덱스는 그리드 위치(row * TILE_COLS + col)를 사용한다.
#[allow(dead_code)]
pub fn build_tile_map(config: &OptionPatchConfig) -> OptionTileMap {
    let mut positions: Vec<(u32, u32)> = Vec::new();
    let mut char_to_sprite: BTreeMap<char, u32> = BTreeMap::new();
    let mut row = 0u32;
    let mut col = 0u32;

    for (i, &ch) in config.texture_chars.iter().enumerate() {
        // GREEN_COLS 경계 준수 (보라색 타일 영역 건너뛰기)
        while (row as usize) < GREEN_COLS.len() && col >= GREEN_COLS[row as usize] {
            row += 1;
            col = 0;
        }
        if (row as usize) >= GREEN_COLS.len() {
            eprintln!("  경고: build_tile_map 텍스처 영역 초과 ({} 번째)", i);
            break;
        }
        let sprite = row * TILE_COLS + col;
        char_to_sprite.insert(ch, sprite);
        positions.push((col, row));
        col += 1;
    }

    OptionTileMap {
        count: positions.len() as u32,
        char_to_sprite,
        sprite_positions: positions,
    }
}


/// Inner title (desc[0-7] + title_desc_ptr + X 좌표) 패치.
///
/// JSON inner.sprites에서 desc 배치를 결정하고,
/// tile_map에서 각 문자의 sprite_index를 조회한다.
///
/// 게임 메커니즘: desc[0-5] 순차표시 + desc[4,5] 사이클링 = 8자 렌더링.
/// → desc[4]=뿌, desc[5]=요 배치가 "뿌요뿌요" 사이클의 핵심.
#[allow(dead_code)]
pub fn patch_inner_title(
    bin: &mut [u8],
    config: &OptionPatchConfig,
    tile_map: &OptionTileMap,
) {
    // 1. desc[0-7] 기록 — JSON inner.sprites에서 순서 결정
    let mut active_count = 0usize;
    for entry in &config.inner_descs {
        if entry.slot >= INNER_DESC_COUNT {
            continue;
        }
        match entry.ch {
            Some(ch) => {
                let sprite = tile_map
                    .char_to_sprite
                    .get(&ch)
                    .copied()
                    .unwrap_or(0);
                write_descriptor(bin, entry.slot, sprite, 1);
                active_count += 1;
            }
            None => {
                // 비활성 패딩 슬롯 — draw=0으로 Inner 렌더에서 숨김.
                write_descriptor(bin, entry.slot, 0, 0);
            }
        }
    }

    // 2. title_desc_ptr 패치 — OPTION_PTR_COUNT(9)로 제한, CONTINUE ptr[9-13] 보존
    let mut ptr_pos = 0usize;
    for (_name, desc_indices) in &config.title_sequences {
        for &desc_idx in desc_indices {
            if ptr_pos >= OPTION_PTR_COUNT {
                break;
            }
            let ram_addr =
                RAM_BASE + DESC_OFFSET as u32 + (desc_idx as u32) * DESC_SIZE as u32;
            let off = TITLE_DESC_PTR_OFFSET + ptr_pos * 4;
            bin[off..off + 4].copy_from_slice(&ram_addr.to_le_bytes());
            ptr_pos += 1;
        }
    }

    // 3. inner X 좌표 재배치 — OPTION_PTR_COUNT로 제한
    let all_indices: Vec<usize> = config
        .title_sequences
        .iter()
        .flat_map(|(_, indices)| indices.iter().copied())
        .take(OPTION_PTR_COUNT)
        .collect();

    let ko_x_step: f32 = 32.0;
    let total_width = all_indices.len() as f32 * ko_x_step;
    let ko_x_start = (640.0 - total_width) / 2.0;

    for (i, _) in all_indices.iter().enumerate() {
        let x = ko_x_start + i as f32 * ko_x_step;
        let off = INNER_X_TABLE_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&x.to_le_bytes());
    }

    println!("  Inner title: {}개 활성 sprite, X 좌표 재배치", active_count);
}

/// MODE 텍스처 행 높이 (256px / 8행 = 32px).
const MODE_ROW_HEIGHT: usize = 32;
/// MODE 텍스처 행 수.
const MODE_ROW_COUNT: usize = 8;

/// mode01-04_1555.CNX 텍스처에 한글 텍스트 행들을 베이킹하여 새 CNX 바이트를 반환한다.
///
/// JP 원본은 8bpp Paletted Twiddled(type=0x07), 256×256, 8행×32px 그리드.
/// 각 행에 서브메뉴 항목이 순서대로 배치된다.
pub fn bake_mode_texture(
    jp_cnx_data: &[u8],
    ko_lines: &[String],
    font: &fontdue::Font,
    palette: &pvr::Palette256,
    mode_font_size: f32,
) -> Result<Vec<u8>> {
    bake_mode_texture_ex(jp_cnx_data, ko_lines, font, palette, mode_font_size, MODE_ROW_HEIGHT, MODE_ROW_COUNT)
}

/// MODE/RULEEDIT 텍스처에 한글 텍스트 행들을 베이킹 (행 높이/행 수 지정).
pub fn bake_mode_texture_ex(
    jp_cnx_data: &[u8],
    ko_lines: &[String],
    font: &fontdue::Font,
    palette: &pvr::Palette256,
    mode_font_size: f32,
    row_height: usize,
    row_count: usize,
) -> Result<Vec<u8>> {
    let pvr_data = compression::decompress(jp_cnx_data)
        .context("MODE CNX 해제 실패")?;
    let texture = pvr::PvrTexture::parse(&pvr_data)
        .context("MODE PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;

    anyhow::ensure!(
        texture.texture_type == pvr::TextureType::Pal8bppTwiddled,
        "MODE 텍스처가 8bpp Paletted Twiddled이 아님: {:?}",
        texture.texture_type
    );

    let mut rgba = vec![0u8; w * h * 4];

    // JP 레이아웃: 8행 × 32px, 좌측 정렬
    let font_size = mode_font_size;
    let outline_r = 2;

    let spacing = if font_size >= 26.0 { 4 } else { 2 };

    for (i, text) in ko_lines.iter().enumerate() {
        if i >= row_count {
            break;
        }
        let row_y = i * row_height;
        let center_y = row_y + row_height / 2;

        let text_style = TextRenderStyle {
            font_size, outline_r,
            fill_color: (255, 255, 255), outline_color: (0, 0, 0),
            spacing,
        };
        let mut canvas = pvr::RgbaCanvas::new(&mut rgba, w, h);
        render_text_line_spacing(
            &mut canvas, font, text,
            TextAlign::Left { pad: 2 },
            center_y,
            &text_style,
        );
    }

    let pvr_bytes = pvr::encode_pvr_pal8_twiddled(&rgba, w, h, palette);
    Ok(compression::compress(&pvr_bytes, b"bin"))
}

/// OPTION24_1/OPTION24_2 텍스처의 스트립들에 한글 텍스트를 베이킹한다.
///
/// JP 원본은 8bpp Paletted Twiddled(type=0x07). 동일 포맷으로 인코딩.
pub fn bake_subtitle_strips(
    jp_cnx_data: &[u8],
    strips: &[String],
    font: &fontdue::Font,
    font_size: f32,
    outline_r: i32,
    palette: &pvr::Palette256,
) -> Result<Vec<u8>> {
    let pvr_data = compression::decompress(jp_cnx_data).context("Subtitle CNX 해제 실패")?;
    let texture = pvr::PvrTexture::parse(&pvr_data).context("Subtitle PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;

    anyhow::ensure!(
        texture.texture_type == pvr::TextureType::Pal8bppTwiddled,
        "Subtitle 텍스처가 8bpp Paletted Twiddled이 아님: {:?}",
        texture.texture_type
    );

    // 빈 RGBA 캔버스 (투명)
    let mut rgba = vec![0u8; w * h * 4];

    let strip_height = 24u32; // 행 높이 고정 24px — 게임 렌더러가 고정 간격으로 읽음

    for (i, text) in strips.iter().enumerate() {
        let strip_y = i as u32 * strip_height;
        if strip_y as usize >= h {
            break;
        }
        let text_style = TextRenderStyle {
            font_size, outline_r,
            fill_color: (255, 255, 255), outline_color: (0, 0, 0),
            spacing: 0,
        };
        let mut canvas = pvr::RgbaCanvas::new(&mut rgba, w, h);
        render_text_line_spacing(
            &mut canvas, font, text,
            TextAlign::Left { pad: 4 },
            strip_y as usize + strip_height as usize / 2,
            &text_style,
        );
    }

    let pvr_bytes = pvr::encode_pvr_pal8_twiddled(&rgba, w, h, palette);
    Ok(compression::compress(&pvr_bytes, b"bin"))
}

// ═══════════════════════════════════════════════════════════════
// 내부 함수
// ═══════════════════════════════════════════════════════════════

/// 디스크립터 1개 기록.
#[allow(dead_code)]
fn write_descriptor(bin: &mut [u8], slot: usize, sprite: u32, draw: u32) {
    let off = DESC_OFFSET + slot * DESC_SIZE;
    bin[off..off + 4].copy_from_slice(&0u32.to_le_bytes()); // pad
    bin[off + 4..off + 8].copy_from_slice(&sprite.to_le_bytes()); // sprite_index
    bin[off + 8..off + 12].copy_from_slice(&draw.to_le_bytes()); // draw_flag
    bin[off + 12..off + 16].copy_from_slice(&(-2i32).to_le_bytes()); // sentinel
    bin[off + 16..off + 24].fill(0); // reserved
}

fn is_hangul(ch: char) -> bool {
    ('\u{AC00}'..='\u{D7AF}').contains(&ch) || ('\u{3131}'..='\u{318E}').contains(&ch)
}

/// 보라색 타일 영역 경계. Row 0: 6열, Row 1: 7열, Row 2-4: 전체 10열.
#[allow(dead_code)]
const GREEN_COLS: [u32; 5] = [6, 7, TILE_COLS, TILE_COLS, TILE_COLS];

/// green 문자 타일 영역만 클리어 (보라색 타일 보존).
#[cfg(test)]
fn clear_green_area(rgba: &mut [u8], stride: usize) {
    for row in 0..5u32 {
        let cols = GREEN_COLS[row as usize];
        for col in 0..cols {
            clear_rect(
                rgba,
                stride,
                (col * TILE_SIZE) as usize,
                (row * TILE_SIZE) as usize,
                TILE_SIZE as usize,
                TILE_SIZE as usize,
            );
        }
    }
}

/// RGBA 버퍼의 사각 영역을 투명으로 클리어.
#[cfg(test)]
fn clear_rect(rgba: &mut [u8], stride: usize, x: usize, y: usize, w: usize, h: usize) {
    let img_h = rgba.len() / (stride * 4);
    for py in y..(y + h).min(img_h) {
        for px in x..(x + w).min(stride) {
            let idx = (py * stride + px) * 4;
            rgba[idx] = 0;
            rgba[idx + 1] = 0;
            rgba[idx + 2] = 0;
            rgba[idx + 3] = 0;
        }
    }
}

// ── 통합 렌더링 ──

/// 텍스트 정렬 방식.
#[allow(dead_code)]
enum TextAlign {
    /// 이미지 너비 기준 중앙 정렬.
    Center { img_w: usize },
    /// 좌측 정렬 (패딩 px).
    Left { pad: i32 },
}

/// 텍스트 렌더링 스타일 (크기, 윤곽선, 색상, 자간).
struct TextRenderStyle {
    font_size: f32,
    outline_r: i32,
    fill_color: (u8, u8, u8),
    outline_color: (u8, u8, u8),
    spacing: i32,
}

/// 자간(spacing) 지정 가능한 텍스트 행 렌더링.
fn render_text_line_spacing(
    canvas: &mut pvr::RgbaCanvas,
    font: &fontdue::Font,
    text: &str,
    align: TextAlign,
    center_y: usize,
    style: &TextRenderStyle,
) {
    let font_size = style.font_size;
    let spacing = style.spacing;
    let fill_color = style.fill_color;
    let outline_color = style.outline_color;
    let outline_r = style.outline_r;
    let glyphs: Vec<(fontdue::Metrics, Vec<u8>)> = text
        .chars()
        .map(|ch| font.rasterize(ch, font_size))
        .collect();

    let char_advance = |m: &fontdue::Metrics| m.advance_width as i32 + spacing;

    let cursor_start = match align {
        TextAlign::Center { img_w: w } => {
            let total_width: i32 = glyphs.iter().map(|(m, _)| char_advance(m)).sum::<i32>() - spacing;
            ((w as i32 - total_width) / 2).max(0)
        }
        TextAlign::Left { pad } => pad,
    };
    let mut cursor_x = cursor_start;

    for (metrics, bitmap) in &glyphs {
        let gw = metrics.width as i32;
        let gh = metrics.height as i32;
        if gw == 0 || gh == 0 {
            cursor_x += char_advance(metrics);
            continue;
        }

        let gx = cursor_x + metrics.xmin;
        let gy = center_y as i32 - gh / 2;

        pvr::render_outlined_glyph(
            canvas,
            gx, gy, bitmap, gw, gh,
            fill_color, outline_color,
            outline_r, ALPHA_THRESH,
        );

        cursor_x += char_advance(metrics);
    }
}


// 팔레트 타입/함수는 pvr 모듈에 중앙화 (pvr::Palette256, pvr::mode_encode_palette 등)
// ARGB1555 Rectangle 인코딩은 pvr::encode_pvr_argb1555_rect() 사용

// ═══════════════════════════════════════════════════════════════
// SP_WIN 스킬 설명 텍스처 베이킹
// ═══════════════════════════════════════════════════════════════

/// 스킬 설명 1개의 번역 데이터.
pub struct SkillEntry {
    /// 한국어 텍스트 (\n = 개행, {c}...{/c} = 액센트 컬러).
    pub ko: String,
    /// 액센트 컬러 (R, G, B).
    pub color: (u8, u8, u8),
}

/// SP_WIN 스킬 텍스처 팔레트.
///
/// JP 원본 SP_WIN.dec 인덱스 + Flycast RGBA 덤프를 twiddle 좌표 보정
/// (detwiddle(511-y, x))으로 정확히 매칭하여 추출한 256색 팔레트.
pub fn sp_win_encode_palette() -> pvr::Palette256 {
    [
        (  0,  0,  0,  0), ( 24, 24, 82,255), ( 41, 24, 57,255), ( 41, 24, 66,255),
        ( 24, 24, 90,255), ( 41, 24, 82,255), ( 24, 41, 66,255), ( 41, 41, 41,255),
        ( 24, 41, 82,255), ( 41, 41, 57,255), ( 66, 24, 57,255), ( 41, 41, 66,255),
        ( 24, 41,107,255), ( 41, 41, 82,255), ( 41, 41, 90,255), ( 24, 57, 66,255),
        ( 24, 57, 90,255), ( 57, 41, 90,255), ( 41, 41,123,255), ( 57, 41,107,255),
        ( 66, 41, 82,255), ( 57, 57, 57,255), ( 57, 57, 82,255), ( 24, 66, 82,255),
        ( 41, 57,107,255), ( 57, 57, 90,255), ( 41, 66, 82,255), ( 57, 57,107,255),
        ( 82, 41,123,255), ( 66, 57, 90,255), ( 66, 57,107,255), (123, 41, 57,255),
        ( 66, 57,123,255), ( 57, 66, 90,255), ( 57, 57,148,255), ( 57, 66,107,255),
        ( 90, 57, 82,255), ( 66, 66, 82,255), ( 82, 66, 57,255), ( 66, 66, 90,255),
        ( 66, 66,107,255), ( 41, 82,123,255), (156, 41, 41,255), ( 90, 57,148,255),
        ( 82, 82, 82,255), ( 90, 66,123,255), ( 66, 82,123,255), ( 57, 66,189,255),
        ( 82, 82,107,255), ( 66, 90, 90,255), ( 41,107, 90,255), ( 90, 82,107,255),
        ( 66, 90,123,255), (156, 57, 82,255), ( 57,107,132,255), (123, 82, 90,255),
        (107, 82,132,255), ( 90, 90,107,255), ( 90, 90,123,255), ( 90, 90,132,255),
        ( 82,107,123,255), (107,107, 57,255), (148, 66,156,255), ( 66, 82,222,255),
        ( 82,107,132,255), (222, 57, 24,255), (107, 82,181,255), (123, 90,107,255),
        ( 82, 90,181,255), (107, 90,148,255), (214, 57, 82,255), ( 90,123, 66,255),
        ( 24,148,107,255), (123,107, 82,255), (107,107,123,255), (107,107,132,255),
        (132, 90,148,255), (189, 82, 82,255), (123,107,132,255), (156, 90,107,255),
        (189, 82,107,255), (123,107,148,255), (107,123,132,255), (132,123, 66,255),
        ( 82,107,222,255), (148, 90,173,255), ( 82,132,156,255), (222, 82, 57,255),
        (123,123,132,255), (156, 90,173,255), (214, 82,107,255), (123,123,148,255),
        ( 82,148,123,255), (156,107,132,255), (123,123,156,255), (189, 82,198,255),
        (132,123,148,255), (148,123,123,255), (107,132,156,255), (156,107,173,255),
        (132,132,107,255), ( 82,148,189,255), (222, 90, 82,255), (148,123,156,255),
        (107,132,181,255), (107,123,222,255), (132,123,189,255), (173,123, 90,255),
        ( 57,173,132,255), (107,148,132,255), (148,107,222,255), (132,132,148,255),
        (123,156, 57,255), (132,132,156,255), ( 57,189,107,255), (189,123,107,255),
        ( 57,173,189,255), (123,148,148,255), (148,132,148,255), (148,132,156,255),
        (222,107, 90,255), (189,107,198,255), (148,132,173,255), (214,107,132,255),
        (123,148,173,255), (132,148,156,255), (173,148, 66,255), (173,132,132,255),
        (123,156,148,255), ( 90,156,214,255), (107,156,198,255), (148,148,156,255),
        (189,132,132,255), (222,123,107,255), (148,148,173,255), (173,148,107,255),
        (148,156,123,255), ( 90,189,123,255), (173,132,189,255), (148,148,198,255),
        (156,148,173,255), (132,148,222,255), (148,156,173,255), (156,156,156,255),
        ( 90,189,198,255), (173,156,132,255), ( 90,198,132,255), (156,156,173,255),
        (198,132,198,255), ( 41,222,148,255), (123,173,214,255), (198,132,214,255),
        (156,156,189,255), (189,148,189,255), (173,156,156,255), (189,173, 57,255),
        (198,148,156,255), (173,148,222,255), (156,156,198,255), (173,156,173,255),
        (123,189,173,255), (132,173,222,255), (173,156,198,255), (148,173,198,255),
        (123,198,132,255), (214,148,156,255), (222,148,132,255), (156,189,107,255),
        (156,173,181,255), (198,173, 82,255), (173,173,156,255), ( 90,214,156,255),
        (156,173,198,255), (173,173,173,255), (198,173,107,255), (132,198,148,255),
        (173,173,189,255), (222,156,123,255), ( 82,222,156,255), (156,189,156,255),
        (156,173,222,255), (173,173,198,255), (148,189,198,255), (156,189,173,255),
        (148,189,214,255), (198,173,148,255), ( 66,222,222,255), (156,214, 57,255),
        (148,198,156,255), (222,148,222,255), (123,214,173,255), (198,173,173,255),
        (214,156,214,255), (107,214,222,255), (214,156,222,255), (198,173,198,255),
        (222,173,132,255), (156,198,173,255), (214,173,173,255), (198,173,214,255),
        (198,189,148,255), (173,214, 82,255), (189,189,189,255), (214,173,189,255),
        (222,156,222,255), (222,189, 90,255), (189,189,198,255), (123,222,173,255),
        (222,189,107,255), (189,189,214,255), (214,173,214,255), (173,198,189,255),
        (198,189,189,255), (214,173,222,255), (132,214,222,255), (214,189,156,255),
        (198,189,198,255), (173,198,214,255), (214,189,173,255), (198,189,214,255),
        (189,198,189,255), (214,189,189,255), (189,214,123,255), (222,173,222,255),
        (189,198,198,255), (214,189,198,255), (198,198,173,255), (214,189,214,255),
        (189,198,214,255), (222,214, 41,255), (189,214,148,255), (148,222,189,255),
        (198,198,189,255), (214,198,165,255), (198,198,198,255), (173,214,198,255),
        (214,198,173,255), (222,198,148,255), (198,198,214,255), (173,214,214,255),
        (222,214, 82,255), (214,198,189,255), (222,198,165,255), (214,198,198,255),
        (198,214,173,255), (222,214,107,255), (214,198,214,255), (198,214,189,255),
        (198,214,198,255), (214,214,173,255), (198,214,214,255), (222,214,148,255),
        (214,214,189,255), (214,214,198,255), (214,214,214,255), (  0,  0,  0,  0),
    ]
}

/// SP_WIN.CNX 스킬 설명 텍스처에 한글 텍스트 18개를 베이킹한다.
///
/// 레이아웃: 2열 × 9행, 각 셀 240×56px (512×512 텍스처 내).
pub fn bake_skill_texture(
    jp_cnx_data: &[u8],
    skills: &[SkillEntry],
    font: &fontdue::Font,
    font_size: f32,
    spacing: i32,
) -> Result<Vec<u8>> {
    let pvr_data = compression::decompress(jp_cnx_data)
        .context("SP_WIN CNX 해제 실패")?;
    let texture = pvr::PvrTexture::parse(&pvr_data)
        .context("SP_WIN PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;

    anyhow::ensure!(
        texture.texture_type == pvr::TextureType::Pal8bppTwiddled,
        "SP_WIN 텍스처가 Pal8bppTwiddled이 아님: {:?}",
        texture.texture_type
    );

    let mut rgba = vec![0u8; w * h * 4];

    let cell_w: usize = 240;
    let cell_h: usize = 56;
    let cols: usize = 2;
    let outline_r = 2;

    for (i, skill) in skills.iter().enumerate() {
        if i >= 18 { break; }
        let col = i % cols;
        let row = i / cols;
        let cell_x = col * cell_w;
        let cell_y = row * cell_h;

        // {c}...{/c} 파싱 → 세그먼트 분리
        let lines: Vec<&str> = skill.ko.split('\n').collect();
        let line_height = font_size as usize + 4; // 글리프 크기 + 여백
        let total_height = lines.len() * line_height;
        let top_y = cell_y + (cell_h.saturating_sub(total_height)) / 2 - 2;

        for (line_idx, line) in lines.iter().enumerate() {
            let line_y = top_y + line_idx * line_height;

            let skill_style = TextRenderStyle {
                font_size, outline_r,
                fill_color: (0, 0, 0), // 사용 안 됨 (render_skill_line 내부에서 결정)
                outline_color: (0, 0, 0),
                spacing,
            };
            let mut canvas = pvr::RgbaCanvas::new(&mut rgba, w, h);
            render_skill_line(
                &mut canvas, font, line,
                cell_x + 4, line_y,
                &skill_style,
                skill.color,
            );
        }
    }

    let palette = sp_win_encode_palette();
    let pvr_bytes = pvr::encode_pvr_pal8_twiddled(&rgba, w, h, &palette);
    Ok(compression::compress(&pvr_bytes, b"bin"))
}

/// 스킬 텍스트 1줄 렌더링 ({c}...{/c} = 액센트 컬러, 나머지 = 밝은 회색).
fn render_skill_line(
    canvas: &mut pvr::RgbaCanvas,
    font: &fontdue::Font,
    text: &str,
    start_x: usize,
    center_y: usize,
    style: &TextRenderStyle,
    accent_color: (u8, u8, u8),
) {
    let font_size = style.font_size;
    let outline_r = style.outline_r;
    let spacing = style.spacing;
    let fill_normal = (214u8, 214u8, 214u8);
    let outline_dark = (41u8, 41u8, 41u8);

    // {c}...{/c} 파싱
    let mut segments: Vec<(&str, bool)> = Vec::new();
    let mut rest = text;
    while !rest.is_empty() {
        if let Some(pos) = rest.find("{c}") {
            if pos > 0 {
                segments.push((&rest[..pos], false));
            }
            let after = &rest[pos + 3..];
            if let Some(end) = after.find("{/c}") {
                segments.push((&after[..end], true));
                rest = &after[end + 4..];
            } else {
                segments.push((after, true));
                break;
            }
        } else {
            segments.push((rest, false));
            break;
        }
    }

    let mut cursor_x = start_x as i32;
    for (segment, is_accent) in &segments {
        let fill = if *is_accent { accent_color } else { fill_normal };

        for ch in segment.chars() {
            let (metrics, bitmap) = font.rasterize(ch, font_size);
            let gw = metrics.width as i32;
            let gh = metrics.height as i32;
            if gw == 0 || gh == 0 {
                cursor_x += metrics.advance_width as i32;
                continue;
            }

            let gx = cursor_x + metrics.xmin;
            // baseline 정렬: 모든 글리프가 동일 baseline에 맞춰짐
            // fontdue: gy = baseline - height - ymin
            let baseline_y = center_y as i32 + font_size as i32;
            let gy = baseline_y - metrics.height as i32 - metrics.ymin;

            pvr::render_outlined_glyph(
                canvas,
                gx, gy, &bitmap, gw, gh,
                fill, outline_dark,
                outline_r, ALPHA_THRESH,
            );

            cursor_x += metrics.advance_width as i32 + spacing;
        }
    }
}

// ════════════════════════════════════════════════════════════
// Outer Segments 데이터 패치 (시스템 2)
// ════════════════════════════════════════════════════════════

/// Outer Segments 데이터 테이블 오프셋.
pub(crate) const BOUNDARY_OFF: usize = 0x12021C;
pub(crate) const COMPOSITION_OFF: usize = 0x120238;
const TILE_PTR_OFF: usize = 0x120360;

// ── CONTINUE sprite 확장: UV + Attr 재배치 ──

/// 확장 라우팅 데이터 뒤의 0 패딩에 배치하는 CONTINUE 확장 테이블.
pub const EXPANDED_UV_OFF: usize = 0x1B4B00;
const EXPANDED_UV_RAM: u32 = crate::patch::sh4::file_to_ram(EXPANDED_UV_OFF);
pub const EXPANDED_ATTR_OFF: usize = EXPANDED_UV_OFF + KO_SPRITE_COUNT * 16;
const EXPANDED_ATTR_RAM: u32 = crate::patch::sh4::file_to_ram(EXPANDED_ATTR_OFF);
pub const EXPANDED_DESC_OFF: usize = EXPANDED_ATTR_OFF + KO_SPRITE_COUNT * 4;
const EXPANDED_DESC_RAM: u32 = crate::patch::sh4::file_to_ram(EXPANDED_DESC_OFF);
pub const EXPANDED_TABLES_END: usize = EXPANDED_DESC_OFF + KO_EXTRA_SPRITES * 24;

/// 원본 CONTINUE 텍스처 정의.
pub const CONTINUE_DEF_OFF: usize = 0x0F6BB8;
const JP_UV_OFF: usize = 0x11F73C;
const JP_ATTR_OFF: usize = 0x11FB1C;
const JP_SPRITE_COUNT: usize = 62;
pub const KO_EXTRA_SPRITES: usize = 16;
pub const KO_SPRITE_COUNT: usize = JP_SPRITE_COUNT + KO_EXTRA_SPRITES;

/// CONTINUE sprite 확장: UV + Attr 테이블을 검증된 0 패딩에 재배치하고
/// sprite_count를 62→78로 확장. KO outer segment용 sprite 62-77 추가.
///
/// CONTINUE 텍스처 y=224~256 (빈 영역)에 KO 문자를 32px 셀 16개로 배치.
/// 기존 sprite 0-61은 완전히 불변 → PAUSE 안전.
pub fn expand_continue_sprites(bin: &mut [u8]) -> anyhow::Result<()> {
    anyhow::ensure!(
        EXPANDED_TABLES_END <= bin.len(),
        "CONTINUE 확장 테이블 범위 초과: 0x{EXPANDED_UV_OFF:06X}..0x{EXPANDED_TABLES_END:06X}"
    );
    anyhow::ensure!(
        bin[EXPANDED_UV_OFF..EXPANDED_TABLES_END]
            .iter()
            .all(|&byte| byte == 0),
        "CONTINUE 확장 테이블 대상이 0 패딩이 아님: 0x{EXPANDED_UV_OFF:06X}..0x{EXPANDED_TABLES_END:06X}"
    );

    // 1. JP UV table 복사 (62 entries)
    let jp_uv = bin[JP_UV_OFF..JP_UV_OFF + JP_SPRITE_COUNT * 16].to_vec();
    bin[EXPANDED_UV_OFF..EXPANDED_UV_OFF + jp_uv.len()].copy_from_slice(&jp_uv);

    // 2. KO UV entries 추가 (sprite 62-77: y=224, 32px cells)
    for i in 0..KO_EXTRA_SPRITES {
        let off = EXPANDED_UV_OFF + (JP_SPRITE_COUNT + i) * 16;
        let x1 = (i as u32) * 32;
        let y1 = 224u32;
        let x2 = x1 + 32;
        let y2 = 256u32;
        bin[off..off + 4].copy_from_slice(&x1.to_le_bytes());
        bin[off + 4..off + 8].copy_from_slice(&y1.to_le_bytes());
        bin[off + 8..off + 12].copy_from_slice(&x2.to_le_bytes());
        bin[off + 12..off + 16].copy_from_slice(&y2.to_le_bytes());
    }

    // 3. JP Attr table 복사 (62 entries × 4B)
    let jp_attr = bin[JP_ATTR_OFF..JP_ATTR_OFF + JP_SPRITE_COUNT * 4].to_vec();
    bin[EXPANDED_ATTR_OFF..EXPANDED_ATTR_OFF + jp_attr.len()].copy_from_slice(&jp_attr);
    // KO attr entries (16 × 4B = 64B): all zero
    for i in 0..KO_EXTRA_SPRITES {
        let off = EXPANDED_ATTR_OFF + (JP_SPRITE_COUNT + i) * 4;
        bin[off..off + 4].copy_from_slice(&0u32.to_le_bytes());
    }

    // 4. KO desc 구조체 생성 (sprite_idx 62-77)
    for i in 0..KO_EXTRA_SPRITES {
        let desc = make_desc((JP_SPRITE_COUNT + i) as u32);
        let off = EXPANDED_DESC_OFF + i * SEG_DESC_SIZE;
        bin[off..off + SEG_DESC_SIZE].copy_from_slice(&desc);
    }

    // 5. CONTINUE 텍스처 정의 패치 (sprite_count, uv_ptr, attr_ptr)
    // offset +16: sprite_count
    bin[CONTINUE_DEF_OFF + 16..CONTINUE_DEF_OFF + 20]
        .copy_from_slice(&(KO_SPRITE_COUNT as u32).to_le_bytes());
    // offset +20: uv_ptr
    bin[CONTINUE_DEF_OFF + 20..CONTINUE_DEF_OFF + 24]
        .copy_from_slice(&EXPANDED_UV_RAM.to_le_bytes());
    // offset +24: attr_ptr
    bin[CONTINUE_DEF_OFF + 24..CONTINUE_DEF_OFF + 28]
        .copy_from_slice(&EXPANDED_ATTR_RAM.to_le_bytes());

    println!("  CONTINUE sprite 확장: {} → {} sprites", JP_SPRITE_COUNT, KO_SPRITE_COUNT);
    println!("    UV table:  0x{:06X} ({}B)", EXPANDED_UV_OFF, KO_SPRITE_COUNT * 16);
    println!("    Attr table: 0x{:06X} ({}B)", EXPANDED_ATTR_OFF, KO_SPRITE_COUNT * 4);
    println!("    KO descs:  0x{:06X} ({}B)", EXPANDED_DESC_OFF, KO_EXTRA_SPRITES * SEG_DESC_SIZE);

    Ok(())
}

/// KO desc의 RAM 주소 (sprite 62+i).
pub fn ko_desc_ram(i: usize) -> u32 {
    EXPANDED_DESC_RAM + (i as u32) * SEG_DESC_SIZE as u32
}

/// 세그먼트 패치용 desc 저장 영역 (KO_CAVE 뒤).
#[allow(dead_code)] // 향후 세그먼트 패치 확장용
const SEG_DESC_OFF: usize = 0x1B8630; // KO_CAVE(0x1B8500) + 301 = 0x1B862D, 정렬
#[allow(dead_code)] // 향후 세그먼트 패치 확장용
const SEG_DESC_RAM: u32 = 0x8C1C8630;
const SEG_DESC_SIZE: usize = 24;
/// desc 필드 구조: [pad(4), sprite_idx(4), flags=1(4), 0xFFFFFFFE(4), 0(4), 0(4)]
fn make_desc(sprite_idx: u32) -> [u8; 24] {
    let mut d = [0u8; 24];
    d[4..8].copy_from_slice(&sprite_idx.to_le_bytes());
    d[8..12].copy_from_slice(&1u32.to_le_bytes()); // flags = 1
    d[12..16].copy_from_slice(&0xFFFFFFFEu32.to_le_bytes()); // boundary marker
    d
}

/// KO 세그먼트 정의: (KO_TILES 인덱스 배열)
/// seg0(0-6): JP 유지, seg1(7-9): JP 유지
/// seg2: "에디트모드를골라", seg3: "대전모드", seg4: "모드선택" (コース変更/Select Mode)
/// seg5(26-33): JP 유지 (인덱스 시프트)
#[allow(dead_code)] // 향후 세그먼트 패치 확장용
const KO_SEG2: &[u32] = &[28, 29, 30, 0, 1, 2, 3, 4]; // 에디트모드를골라
#[allow(dead_code)] // 향후 세그먼트 패치 확장용
const KO_SEG3: &[u32] = &[31, 32, 0, 1];               // 대전모드
#[allow(dead_code)] // 향후 세그먼트 패치 확장용
const KO_SEG4: &[u32] = &[0, 1, 34, 35];               // 모드선택 (コース変更/Select Mode)

/// Outer Segments 데이터 패치 적용.
///
/// seg2/3/4의 타일을 KO 스프라이트로 교체.
/// JP 세그먼트 타일 수: [7,3,9,5,5,8] = 37
/// KO 세그먼트 타일 수: [7,3,8,4,4,8] = 34
pub fn apply_outer_segment_patch(bin: &mut [u8], skip_tile_ptr: bool) -> anyhow::Result<()> {
    if skip_tile_ptr {
        println!("  ⊘ ABLATION: outer segments 건너뜀");
        return Ok(());
    }

    // JP tile_ptr 보존
    let jp_tile_ptrs: Vec<u32> = (0..37)
        .map(|i| u32::from_le_bytes([
            bin[TILE_PTR_OFF + i*4],
            bin[TILE_PTR_OFF + i*4 + 1],
            bin[TILE_PTR_OFF + i*4 + 2],
            bin[TILE_PTR_OFF + i*4 + 3],
        ]))
        .collect();

    // ── KO seg2/3/4: 확장 sprite 62-77 사용 ──
    // expand_continue_sprites()가 이미 KO desc를 생성.
    // tile_ptr을 KO desc 주소로 업데이트.
    // 기존 JP desc(sprite 0-61)는 불변 → PAUSE 안전.

    // KO 세그먼트 텍스트 (sprite 62+ 순서대로 할당)
    // seg2: "에디트모드를골라" = 8자 → sprite 62-69
    // seg3: "대전모드" = 4자 → sprite 70-73
    // seg4: "모드선택" = 4자 → sprite 74-77 (コース変更/Select Mode)

    // 새 boundary: [0, 7, 10, 18, 22, 26, 34]
    let ko_boundary: [u32; 7] = [0, 7, 10, 18, 22, 26, 34];
    for (i, &b) in ko_boundary.iter().enumerate() {
        bin[BOUNDARY_OFF + i*4..BOUNDARY_OFF + i*4 + 4]
            .copy_from_slice(&b.to_le_bytes());
    }

    let tile_x_start: f32 = 190.0;
    let tile_spacing: f32 = 32.0;

    let mut new_tile_ptrs: Vec<u32> = Vec::with_capacity(35);
    let mut new_comp: Vec<(f32, f32)> = Vec::with_capacity(34);

    // seg0 (0-6): JP 유지
    for (i, &ptr) in jp_tile_ptrs.iter().enumerate().take(7) {
        new_tile_ptrs.push(ptr);
        new_comp.push((tile_x_start + i as f32 * tile_spacing, 240.0));
    }
    // seg1 (7-9): JP 유지
    for i in 0..3 {
        new_tile_ptrs.push(jp_tile_ptrs[7 + i]);
        new_comp.push((tile_x_start + i as f32 * tile_spacing, 290.0));
    }
    // seg2 (10-17): KO sprite 62-69 → "에디트모드를골라"
    for i in 0..8 {
        new_tile_ptrs.push(ko_desc_ram(i));
        new_comp.push((tile_x_start + i as f32 * tile_spacing, 340.0));
    }
    // seg3 (18-21): KO sprite 70-73 → "대전모드"
    for i in 0..4 {
        new_tile_ptrs.push(ko_desc_ram(8 + i));
        new_comp.push((tile_x_start + i as f32 * tile_spacing, 340.0));
    }
    // seg4 (22-25): KO sprite 74-77 → "모드선택"
    for i in 0..4 {
        new_tile_ptrs.push(ko_desc_ram(12 + i));
        new_comp.push((tile_x_start + i as f32 * tile_spacing, 340.0));
    }
    // seg5 (26-33): JP tiles 29-36
    for (jp_idx, &ptr) in jp_tile_ptrs[29..37].iter().enumerate() {
        new_tile_ptrs.push(ptr);
        new_comp.push((tile_x_start + jp_idx as f32 * tile_spacing, 240.0));
    }
    new_tile_ptrs.push(0xFFFFFFFF); // sentinel

    // tile_ptr 기록 (35 entries + sentinel = 36 slots)
    for (i, &ptr) in new_tile_ptrs.iter().enumerate() {
        let off = TILE_PTR_OFF + i * 4;
        bin[off..off + 4].copy_from_slice(&ptr.to_le_bytes());
    }
    // ★ entries 35+ JP 원본 유지 (클리어 안 함)

    // composition 기록
    for (i, &(x, y)) in new_comp.iter().enumerate() {
        let off = COMPOSITION_OFF + i * 8;
        bin[off..off + 4].copy_from_slice(&x.to_le_bytes());
        bin[off + 4..off + 8].copy_from_slice(&y.to_le_bytes());
    }
    let comp_used = new_comp.len() * 8;
    let comp_total = 37 * 8;
    for i in comp_used..comp_total {
        bin[COMPOSITION_OFF + i] = 0;
    }

    println!("  Outer Segments (확장): sprite 62-77, seg2=8, seg3=4, seg4=4");
    Ok(())
}

#[cfg(test)]
#[path = "option_tests.rs"]
mod tests;
