//! 시스템 UI 텍스처 한글 베이킹.
//!
//! SYS01, SYS02, CALEE, RENSA_BIG, SPECIAL_FIGURE, CONTINUE 등
//! 인게임 HUD/메뉴 텍스처의 JP 텍스트를 KO로 교체한다.
//!
//! 공통 접근: JP PVR 디코딩 → RGBA → 텍스트 영역 클리어 → KO 렌더링 → PVR 재인코딩 → CNX 압축.

use std::path::Path;

use anyhow::{Context, Result};

use crate::compression;
use crate::pvr;

/// 베이킹 결과 — CNX 바이트 + 비교 PNG용 RGBA.
pub struct BakeResult {
    pub cnx: Vec<u8>,
    pub jp_rgba: Vec<u8>,
    pub ko_rgba: Vec<u8>,
    pub width: usize,
    pub height: usize,
}

/// 텍스트 교체 영역 정의.
struct TextRegion {
    /// JP 텍스트 클리어 영역 (x, y, w, h)
    clear: (u32, u32, u32, u32),
    /// KO 텍스트 렌더링 위치 (x, y)
    pos: (i32, i32),
    /// KO 텍스트
    text: String,
    /// 폰트 크기
    font_size: f32,
    /// 채움 색상 (R, G, B)
    fill: (u8, u8, u8),
    /// 윤곽선 색상 (R, G, B)
    outline: (u8, u8, u8),
    /// 윤곽선 두께
    outline_px: i32,
    /// 자간 추가 (픽셀, 기본 0)
    letter_spacing: i32,
    /// 고정 셀 폭 (0이면 advance_width 사용, >0이면 각 글자를 이 폭으로 배치)
    cell_width: i32,
    /// 클리어 색상 (None이면 투명, Some이면 지정 색상으로 채움)
    clear_color: Option<(u8, u8, u8, u8)>,
    /// 드롭 섀도우 색상 (None이면 섀도우 없음)
    shadow: Option<(u8, u8, u8)>,
    /// 드롭 섀도우 오프셋 (dx, dy). 양수 = 우하단
    shadow_offset: (i32, i32),
    /// 고정 줄 높이 (0이면 폰트 메트릭 기반, >0이면 고정값 사용)
    line_height_override: i32,
}

impl Default for TextRegion {
    fn default() -> Self {
        Self {
            clear: (0, 0, 0, 0),
            pos: (0, 0),
            text: String::new(),
            font_size: 24.0,
            fill: (255, 255, 255),
            outline: (0, 0, 0),
            outline_px: 1,
            letter_spacing: 0,
            cell_width: 0,
            clear_color: Some((0, 0, 0, 0)),
            shadow: None,
            shadow_offset: (2, 2),
            line_height_override: 0,
        }
    }
}

/// RGBA 버퍼의 지정 영역을 클리어. color=None이면 투명, Some이면 지정 색상.
fn clear_region(rgba: &mut [u8], img_w: usize, x: u32, y: u32, w: u32, h: u32) {
    clear_region_color(rgba, img_w, x, y, w, h, None);
}

fn clear_region_color(rgba: &mut [u8], img_w: usize, x: u32, y: u32, w: u32, h: u32, color: Option<(u8, u8, u8, u8)>) {
    for row in y..(y + h) {
        // clear_color 지정 시: 고정색, "sample"(None)이면 행별 좌측 배경 샘플링 불가 → 투명
        let (r, g, b, a) = color.unwrap_or_default();
        for col in x..(x + w) {
            let i = (row as usize * img_w + col as usize) * 4;
            if i + 3 < rgba.len() {
                rgba[i] = r;
                rgba[i + 1] = g;
                rgba[i + 2] = b;
                rgba[i + 3] = a;
            }
        }
    }
}

/// 그라데이션 배경 보존 클리어 — 텍스트(어두운) 픽셀만 주변 배경으로 보간.
fn clear_region_sample_bg(rgba: &mut [u8], img_w: usize, x: u32, y: u32, w: u32, h: u32) {
    let dark_thresh = 80u16; // 이보다 어두운 픽셀 = 텍스트

    for row in y..(y + h) {
        // 1단계: 행 내 각 픽셀이 텍스트인지 배경인지 판별
        let w = w as usize;
        let x = x as usize;
        let mut is_text = vec![false; w];
        for (col, text_flag) in is_text.iter_mut().enumerate() {
            let i = (row as usize * img_w + x + col) * 4;
            if i + 3 >= rgba.len() { continue; }
            let brightness = rgba[i] as u16 + rgba[i + 1] as u16 + rgba[i + 2] as u16;
            // 어두운 픽셀 = 텍스트 (밝기 합 < thresh*3)
            *text_flag = brightness < dark_thresh * 3;
        }

        // 2단계: 텍스트 픽셀을 좌/우 가장 가까운 배경 픽셀로 보간
        // 좌측/우측 경계 밖 픽셀도 배경으로 사용
        for col in 0..w {
            if !is_text[col] { continue; }
            let i = (row as usize * img_w + x + col) * 4;
            if i + 3 >= rgba.len() { continue; }

            // 좌측 배경 찾기
            let mut left_col = None;
            let mut left_rgba = [0u8; 4];
            for lc in (0..col).rev() {
                if !is_text[lc] {
                    let li = (row as usize * img_w + x + lc) * 4;
                    left_rgba.copy_from_slice(&rgba[li..li + 4]);
                    left_col = Some(lc);
                    break;
                }
            }
            if left_col.is_none() && x > 0 {
                // clear rect 왼쪽 바깥 픽셀
                let li = (row as usize * img_w + x - 1) * 4;
                if li + 3 < rgba.len() {
                    left_rgba.copy_from_slice(&rgba[li..li + 4]);
                    left_col = Some(0); // 가상 위치
                }
            }

            // 우측 배경 찾기
            let mut right_col = None;
            let mut right_rgba = [0u8; 4];
            for (offset, &text_flag) in is_text[(col + 1)..].iter().enumerate() {
                let rc = col + 1 + offset;
                if !text_flag {
                    let ri = (row as usize * img_w + x + rc) * 4;
                    right_rgba.copy_from_slice(&rgba[ri..ri + 4]);
                    right_col = Some(rc);
                    break;
                }
            }
            if right_col.is_none() {
                // clear rect 오른쪽 바깥 픽셀
                let ri = (row as usize * img_w + x + w) * 4;
                if ri + 3 < rgba.len() {
                    right_rgba.copy_from_slice(&rgba[ri..ri + 4]);
                    right_col = Some(w); // 가상 위치
                }
            }

            // 보간
            match (left_col, right_col) {
                (Some(lc), Some(rc)) if rc > lc => {
                    let t = (col - lc) as f32 / (rc - lc) as f32;
                    for ch in 0..4 {
                        rgba[i + ch] = (left_rgba[ch] as f32 * (1.0 - t) + right_rgba[ch] as f32 * t) as u8;
                    }
                }
                (Some(_), _) => rgba[i..i + 4].copy_from_slice(&left_rgba),
                (_, Some(_)) => rgba[i..i + 4].copy_from_slice(&right_rgba),
                _ => {} // 양쪽 모두 없으면 원본 유지
            }
        }
    }
}

/// 텍스트 영역들을 KO로 교체하여 RGBA 버퍼에 렌더링.
/// outline이 clear rect 밖으로 bleeding하지 않도록 클리핑 적용.
fn apply_text_regions(
    rgba: &mut [u8],
    img_w: usize,
    img_h: usize,
    font: &fontdue::Font,
    regions: &[TextRegion],
    alpha_threshold: u8,
) {
    for region in regions {
        let (cx, cy, cw, ch) = region.clear;
        let bleed = region.outline_px.unsigned_abs() as usize + 1;

        // outline bleed 영역 원본 픽셀 저장
        let save_x = (cx as usize).saturating_sub(bleed);
        let save_y = (cy as usize).saturating_sub(bleed);
        let save_w = ((cw as usize) + 2 * bleed).min(img_w.saturating_sub(save_x));
        let save_h = ((ch as usize) + 2 * bleed).min(img_h.saturating_sub(save_y));
        let mut saved = vec![0u8; save_w * save_h * 4];
        for row in 0..save_h {
            for col in 0..save_w {
                let src = ((save_y + row) * img_w + (save_x + col)) * 4;
                let dst = (row * save_w + col) * 4;
                if src + 3 < rgba.len() {
                    saved[dst..dst + 4].copy_from_slice(&rgba[src..src + 4]);
                }
            }
        }

        // clear_color: None=clear 안 함, Some((0,0,0,1))=배경샘플링, Some(r,g,b,a)=고정색
        if let Some(cc) = region.clear_color {
            if cc == (0, 0, 0, 1) {
                clear_region_sample_bg(rgba, img_w, cx, cy, cw, ch);
            } else {
                clear_region_color(rgba, img_w, cx, cy, cw, ch, Some(cc));
            }
        }
        // None = clear 안 함 (bg PNG 기반 텍스처용, 향후 사용)

        // ascent 기반 Y 배치 — font_size 대신 실제 ascent 사용으로 top padding 제거
        let ascent = font.horizontal_line_metrics(region.font_size)
            .map(|m| m.ascent as i32)
            .unwrap_or(region.font_size as i32);

        // 줄바꿈 지원: \n 시 cursor_x 리셋 + line_y 증가
        let descent = font.horizontal_line_metrics(region.font_size)
            .map(|m| m.descent.abs() as i32)
            .unwrap_or(region.font_size as i32 / 4);
        let line_height = if region.line_height_override > 0 {
            region.line_height_override
        } else {
            ascent + descent + 2 // ascent + descent + 2px 여유
        };

        let mut cursor_x = region.pos.0;
        let mut line_y = 0i32;
        for ch in region.text.chars() {
            if ch == '\n' {
                cursor_x = region.pos.0;
                line_y += line_height;
                continue;
            }
            // cell_width 모드에서는 공백 건너뜀 (24px 그리드 유지)
            if region.cell_width > 0 && ch == ' ' {
                continue;
            }
            let (metrics, bitmap) = font.rasterize(ch, region.font_size);
            if metrics.width == 0 || metrics.height == 0 {
                if region.cell_width <= 0 {
                    cursor_x += (region.font_size * 0.3) as i32;
                }
                continue;
            }
            let gx = cursor_x + metrics.xmin;
            let gy = region.pos.1 + line_y + (ascent - metrics.height as i32 - metrics.ymin);
            {
                let mut canvas = pvr::RgbaCanvas::new(rgba, img_w, img_h);
                if region.shadow.is_some() {
                    let style = pvr::GlyphStyle3D {
                        fill: region.fill,
                        outline: region.outline,
                        outline_r: region.outline_px,
                        shadow: region.shadow,
                        shadow_offset: region.shadow_offset,
                        shadow_outline_r: region.outline_px,
                        highlight: None,
                        alpha_thresh: alpha_threshold,
                    };
                    pvr::render_glyph_3d(
                        &mut canvas,
                        gx, gy,
                        &bitmap, metrics.width as i32, metrics.height as i32,
                        &style,
                    );
                } else {
                    pvr::render_outlined_glyph(
                        &mut canvas,
                        gx, gy,
                        &bitmap, metrics.width as i32, metrics.height as i32,
                        region.fill, region.outline, region.outline_px, alpha_threshold,
                    );
                }
            }
            if region.cell_width > 0 {
                cursor_x += region.cell_width;
            } else {
                cursor_x += metrics.advance_width as i32 + region.letter_spacing;
            }
        }

        // clear rect 밖으로 bleeding된 픽셀 복원
        let clip_x = cx as usize;
        let clip_y = cy as usize;
        let clip_r = clip_x + cw as usize;
        let clip_b = clip_y + ch as usize;
        for row in 0..save_h {
            for col in 0..save_w {
                let px = save_x + col;
                let py = save_y + row;
                if px >= clip_x && px < clip_r && py >= clip_y && py < clip_b {
                    continue; // clear rect 내부 — 건너뜀
                }
                let src = (row * save_w + col) * 4;
                let dst = (py * img_w + px) * 4;
                if dst + 3 < rgba.len() {
                    rgba[dst..dst + 4].copy_from_slice(&saved[src..src + 4]);
                }
            }
        }
    }
}

/// JSON에서 텍스처별 번역 맵을 로드.
pub fn load_translations(translations_dir: &Path) -> Result<serde_json::Value> {
    let path = translations_dir.join("system_textures.json");
    let content = std::fs::read_to_string(&path)
        .with_context(|| format!("system_textures.json 읽기 실패: {}", path.display()))?;
    serde_json::from_str(&content).context("system_textures.json 파싱 실패")
}

/// 번역 맵에서 특정 키의 KO 텍스트를 가져옴.
fn tr(json: &serde_json::Value, section: &str, jp: &str) -> String {
    json[section][jp].as_str().unwrap_or(jp).to_string()
}

/// JP/KO 비교 PNG 저장 (좌: JP, 우: KO, 빨간 구분선).
/// `save_rgba_comparison_png`에 위임.
pub fn save_comparison_png(result: &BakeResult, output_dir: &Path, name: &str) -> Result<()> {
    save_rgba_comparison_png(&result.jp_rgba, &result.ko_rgba, result.width, result.height, output_dir, name)
}

/// JP/KO RGBA 버퍼로 직접 비교 PNG 저장 (폰트 텍스처 등 BakeResult 없이).
pub fn save_rgba_comparison_png(
    jp_rgba: &[u8],
    ko_rgba: &[u8],
    width: usize,
    height: usize,
    output_dir: &Path,
    name: &str,
) -> Result<()> {
    std::fs::create_dir_all(output_dir)?;
    // 실제 버퍼에 맞게 높이 클램프 (JP/KO 크기 다를 수 있음)
    let jp_h = jp_rgba.len() / (width * 4);
    let ko_h = ko_rgba.len() / (width * 4);
    let w = width;
    let h = height.min(jp_h).min(ko_h);
    let sep = 4;
    let cw = w * 2 + sep;
    let mut combined = vec![0u8; cw * h * 4];

    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * 4;
            let dst = (y * cw + x) * 4;
            combined[dst..dst + 4].copy_from_slice(&jp_rgba[src..src + 4]);
        }
        for dx in 0..sep {
            let dst = (y * cw + w + dx) * 4;
            combined[dst] = 255; combined[dst + 1] = 0; combined[dst + 2] = 0; combined[dst + 3] = 255;
        }
        for x in 0..w {
            let src = (y * w + x) * 4;
            let dst = (y * cw + w + sep + x) * 4;
            combined[dst..dst + 4].copy_from_slice(&ko_rgba[src..src + 4]);
        }
    }

    let path = output_dir.join(format!("{}_comparison.png", name));
    let file = std::fs::File::create(&path)
        .with_context(|| format!("비교 PNG 생성 실패: {}", path.display()))?;
    let mut encoder = png::Encoder::new(file, cw as u32, h as u32);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().context("PNG 헤더 쓰기 실패")?;
    writer.write_image_data(&combined).context("PNG 데이터 쓰기 실패")?;
    Ok(())
}

/// PVR 인코딩 방식.
#[allow(dead_code)] // Argb4444Rect — 향후 ARGB4444 텍스처 베이킹용
enum PvrFormat { Rect, SqTwiddled, Argb4444Rect }

/// 공용 베이킹 코어: CNX → JP RGBA → KO RGBA → 재인코딩 → BakeResult.
fn bake_core(
    jp_cnx: &[u8],
    font: &fontdue::Font,
    regions: Vec<TextRegion>,
    format: PvrFormat,
    label: &str,
) -> Result<BakeResult> {
    let dec = compression::decompress(jp_cnx)
        .with_context(|| format!("{} CNX 해제 실패", label))?;
    let tex = pvr::PvrTexture::parse(&dec)
        .with_context(|| format!("{} PVR 파싱 실패", label))?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba()
        .with_context(|| format!("{} RGBA 디코딩 실패", label))?;

    let mut ko_rgba = jp_rgba.clone();
    apply_text_regions(&mut ko_rgba, w, h, font, &regions, 32);

    let pvr_bytes = match format {
        PvrFormat::Rect => pvr::encode_pvr_argb1555_rect(&ko_rgba, w, h),
        PvrFormat::SqTwiddled => pvr::encode_pvr_argb1555_sq_twiddled(&ko_rgba, w, h),
        PvrFormat::Argb4444Rect => pvr::encode_pvr_argb4444_rect(&ko_rgba, w, h),
    };
    let cnx = compression::compress(&pvr_bytes, b"pvr");

    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

// ════════════════════════════════════════════════════════════
// SYS01_1555 — 상쇄/연쇄 + 숫자 + 별 이펙트
// ════════════════════════════════════════════════════════════

pub fn bake_sys01(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    // 영역 좌표: JP 원본 바운딩 박스 분석 기반
    // "相殺": x=1 y=192 63×64px
    // "れんさ": x=385 y=193 46×14px (숫자 우측, 작은 글씨)
    let regions = vec![
        TextRegion {
            clear: (64, 192, 96, 64), pos: (64, 200),
            text: tr(json, "SYS01_1555", "相殺"),
            font_size: font_json.sys01.title_size, outline_px: 3,
            ..Default::default()
        },
        TextRegion {
            clear: (384, 192, 50, 18), pos: (384, 192),
            text: tr(json, "SYS01_1555", "れんさ"),
            font_size: font_json.sys01.small_size,
            ..Default::default()
        },
    ];
    bake_core(jp_cnx, font, regions, PvrFormat::Rect, "SYS01")
}

// ════════════════════════════════════════════════════════════
// SYS02_1555 — 난이도 라벨 + 연쇄보정/뿌요색수
// ════════════════════════════════════════════════════════════

pub fn bake_sys02(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    let s = "SYS02_1555";
    // CALEE와 동일 카레 레이아웃 + 대사창 속 연쇄보정/뿌요색수
    // 모든 pos = clear 시작점 (margin/padding 0)
    let ol = font_json.sys02.outline;
    let ls = font_json.sys02.label_size;
    let regions = vec![
        // Row 1: 5 맛 라벨 — 카레(80×48) 아래, 64×32 셀
        TextRegion { clear: (0, 48, 64, 32), pos: (0, 48), text: tr(json, s, "激甘"),
            font_size: ls, fill: (255, 200, 200), outline: (128, 0, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (80, 48, 64, 32), pos: (80, 48), text: tr(json, s, "甘口"),
            font_size: ls, fill: (255, 220, 180), outline: (128, 64, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (160, 48, 64, 32), pos: (160, 48), text: tr(json, s, "中辛"),
            font_size: ls, fill: (255, 240, 200), outline: (128, 96, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (240, 48, 64, 32), pos: (240, 48), text: tr(json, s, "辛口"),
            font_size: ls, fill: (255, 180, 160), outline: (128, 32, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (320, 48, 64, 32), pos: (320, 48), text: tr(json, s, "激辛"),
            font_size: ls, fill: (255, 140, 140), outline: (128, 0, 0), outline_px: ol, ..Default::default() },
        // 연쇄보정/뿌요색수 헤더 — x=192 y=72, 24×24 한자, 간격 없음
        // clear는 JP 원본 텍스트 전체 커버 (y=68~)
        TextRegion { clear: (192, 80, 200, 24), pos: (192, 80), text: tr(json, s, "連鎖補正") + &tr(json, s, "ぷよ色数"),
            font_size: font_json.sys02.sub_label_size, fill: (240, 240, 240), outline: (32, 32, 32), outline_px: 1, cell_width: 24, ..Default::default() },
        // Row 2: 핵맛 라벨 — 96×32 셀, 간격 없음
        TextRegion { clear: (0, 128, 96, 32), pos: (0, 128), text: tr(json, s, "超激甘"),
            font_size: font_json.sys02.large_size, fill: (255, 200, 220), outline: (128, 0, 64), outline_px: ol, ..Default::default() },
        TextRegion { clear: (96, 128, 96, 32), pos: (96, 128), text: tr(json, s, "超激辛"),
            font_size: font_json.sys02.large_size, fill: (255, 160, 160), outline: (128, 0, 0), outline_px: ol, ..Default::default() },
        // 대사창 속 라벨 — 핵맛 바로 아래, 16px 좌측 + 8px 상단 마진, 24×24 한자 4글자씩
        TextRegion { clear: (16, 166, 96, 24), pos: (16, 166), text: tr(json, s, "連鎖補正"),
            font_size: font_json.sys02.sub_label_size, fill: (16, 16, 16), outline: (16, 16, 16), outline_px: 0, cell_width: 24,
            clear_color: Some((0, 0, 0, 1)), ..Default::default() },
        TextRegion { clear: (16, 190, 96, 24), pos: (16, 190), text: tr(json, s, "ぷよ色数"),
            font_size: font_json.sys02.sub_label_size, fill: (16, 16, 16), outline: (16, 16, 16), outline_px: 0, cell_width: 24,
            clear_color: Some((0, 0, 0, 1)), ..Default::default() },
    ];
    bake_core(jp_cnx, font, regions, PvrFormat::Rect, "SYS02")
}

// ════════════════════════════════════════════════════════════
// CALEE — 난이도 라벨 + 공격보정/뿌요색수 + 캐릭터 아이콘
// ════════════════════════════════════════════════════════════

pub fn bake_calee(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    let s = "CALEE";
    let ls = font_json.calee.label_size;
    let ss = font_json.calee.sub_label_size;
    let ol = font_json.calee.outline as i32;
    // 레이아웃: 카레 80×48, 맛 라벨 64×32 (단어간 16px 간격), 핵맛 96×32 (간격 없음)
    // 모든 pos = clear 시작점 (margin/padding 0)
    let regions = vec![
        // Row 1: 5 맛 라벨 — 카레(80×48) 아래, 64×32 셀, x=0/80/160/240/320
        TextRegion { clear: (0, 48, 64, 32), pos: (0, 48), text: tr(json, s, "激甘"),
            font_size: ls, fill: (255, 200, 200), outline: (128, 0, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (80, 48, 64, 32), pos: (80, 48), text: tr(json, s, "甘口"),
            font_size: ls, fill: (255, 220, 180), outline: (128, 64, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (160, 48, 64, 32), pos: (160, 48), text: tr(json, s, "中辛"),
            font_size: ls, fill: (255, 240, 200), outline: (128, 96, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (240, 48, 64, 32), pos: (240, 48), text: tr(json, s, "辛口"),
            font_size: ls, fill: (255, 180, 160), outline: (128, 32, 0), outline_px: ol, ..Default::default() },
        TextRegion { clear: (320, 48, 64, 32), pos: (320, 48), text: tr(json, s, "激辛"),
            font_size: ls, fill: (255, 140, 140), outline: (128, 0, 0), outline_px: ol, ..Default::default() },
        // 공격보정/뿌요색수 헤더 — x=192 y=72, 24×24 한자, 간격 없음
        TextRegion { clear: (192, 80, 200, 24), pos: (192, 80), text: tr(json, s, "攻撃補正") + &tr(json, s, "ぷよ色数"),
            font_size: ss, fill: (200, 160, 120), outline: (80, 40, 0), cell_width: 24, ..Default::default() },
        // Row 2: 핵맛 라벨 — 카레 2열(80×48) 아래, 96×32 셀, 간격 없음
        TextRegion { clear: (0, 128, 96, 32), pos: (0, 128), text: tr(json, s, "超激甘"),
            font_size: ls, fill: (255, 200, 220), outline: (128, 0, 64), outline_px: ol, ..Default::default() },
        TextRegion { clear: (96, 128, 96, 32), pos: (96, 128), text: tr(json, s, "超激辛"),
            font_size: ls, fill: (255, 160, 160), outline: (128, 0, 0), outline_px: ol, ..Default::default() },
    ];
    bake_core(jp_cnx, font, regions, PvrFormat::Rect, "CALEE")
}

// ════════════════════════════════════════════════════════════
// RENSA_BIG1555 — 대형 "연쇄" 표시 (SquareTwiddled)
// ════════════════════════════════════════════════════════════

pub fn bake_rensa_big(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    // JP 레이아웃: x=0 y=192, れんさ!(3글자 64×64 + ! 40×64 = 232×64)
    // KO "연쇄!" 전체를 렌더링하여 "!" 위치 일치시킴
    let regions = vec![
        TextRegion {
            clear: (0, 192, 232, 64), pos: (0, 192),
            text: tr(json, "RENSA_BIG1555", "れんさ") + "!",
            font_size: font_json.rensa_big.size, fill: (200, 40, 40), outline: (80, 0, 0), outline_px: 3,
            ..Default::default()
        },
    ];
    bake_core(jp_cnx, font, regions, PvrFormat::SqTwiddled, "RENSA_BIG")
}

// ════════════════════════════════════════════════════════════
// FONT_1P2P_B — 인게임 결과 라벨 (8×8 그리드, 32×32셀)
// ════════════════════════════════════════════════════════════

/// FONT_1P2P_B.CNX 글리프 아틀라스 한글 교체.
///
/// 256×256 ARGB1555 SquareTwiddled, 8×8 그리드(32×32셀, 64슬롯).
/// 보존: 캐릭터 얼굴 아이콘 (slots 16,20,24,28), 숫자 (32-41), ♥ (14).
/// 교체: JP 텍스트 글리프를 KO로 1:1 슬롯 교체.
pub fn bake_font_1p2p_b(
    jp_cnx: &[u8],
    font: &fontdue::Font,
    font_json: &crate::font_config::FontConfigJson,
) -> Result<BakeResult> {
    let dec = compression::decompress(jp_cnx).context("FONT_1P2P_B CNX 해제 실패")?;
    let tex = pvr::PvrTexture::parse(&dec).context("FONT_1P2P_B PVR 파싱 실패")?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba().context("FONT_1P2P_B RGBA 디코딩 실패")?;

    let mut ko_rgba = jp_rgba.clone();

    // 슬롯→KO 문자 매핑 (None = 보존, Some(ch) = 교체, Some(' ') = 클리어만)
    // 행 0-1: "서포트 캐릭터를 골라주세요"
    // 행 2-3: 캐릭터 이름 (아이콘 보존)
    // 행 4-5: 숫자(보존) + 보너스
    // 행 6-7: 연쇄방해뿌요타임슬롯
    let slot_map: [(u8, Option<char>); 46] = [
        // 행 0: サポートキャラを → 서포트 캐릭터를
        (0, Some('서')), (1, Some('포')), (2, Some('트')), (3, Some(' ')),
        (4, Some('캐')), (5, Some('릭')), (6, Some('터')), (7, Some('를')),
        // 행 1: えらんでね♥ → 골라주세요♥(보존)
        (9, Some('골')), (10, Some('라')), (11, Some('주')),
        (12, Some('세')), (13, Some('요')),
        // 행 2: 캐릭터 이름 (아이콘 16,20 보존)
        (17, Some('드')), (18, Some('라')), (19, Some('코')),
        (21, Some('세')), (22, Some('리')), (23, Some('리')),
        // 행 3: 캐릭터 이름 (아이콘 24,28 보존)
        (25, Some('위')), (26, Some('치')), (27, Some(' ')),
        (29, Some('치')), (30, Some('코')), (31, Some(' ')),
        // 행 4-5: 숫자 32-41 보존, 42-47: ボーナスツル
        (42, Some('보')), (43, Some('너')), (44, Some('스')),
        (45, Some(' ')), (46, Some(' ')), (47, Some(' ')),
        // 행 6: 連鎖おじゃまぷよ → 연쇄방해뿌요 (공백 재배치)
        // 렌더링 슬롯 시퀀스: [50,51,52,53,54,55] + [42,43,44,45]
        // "방해 뿌요 보너스" → 공백을 52와 55에 배치
        (48, Some('연')), (49, Some('쇄')), (50, Some('방')), (51, Some('해')),
        (52, Some(' ')), (53, Some('뿌')), (54, Some('요')), (55, Some(' ')),
        // 행 7: タイムスロ → 타임 슬롯 + 합계
        (56, Some('타')), (57, Some('임')), (58, Some(' ')),
        (59, Some('슬')), (60, Some('롯')),
        // 행 7 확장: 합계 (slot 61-62)
        (61, Some('합')), (62, Some('계')),
    ];

    let cell = 32usize;
    let grid_cols = 8usize;
    let font_size = font_json.font_1p2p_b.size;
    let glyph_outline_px = font_json.font_1p2p_b.outline as i32;

    for &(slot, opt_ch) in &slot_map {
        let col = slot as usize % grid_cols;
        let row = slot as usize / grid_cols;
        let cx = col * cell;
        let cy = row * cell;

        // 셀 클리어
        clear_region(&mut ko_rgba, w, cx as u32, cy as u32, cell as u32, cell as u32);

        // 문자 렌더링 (공백이면 클리어만)
        if let Some(ch) = opt_ch {
            if ch == ' ' { continue; }
            let (metrics, bitmap) = font.rasterize(ch, font_size);
            if metrics.width == 0 || metrics.height == 0 { continue; }
            let gx = cx as i32 + (cell as i32 - metrics.width as i32) / 2;
            let gy = cy as i32 + (cell as i32 - metrics.height as i32) / 2;
            let mut canvas = pvr::RgbaCanvas::new(&mut ko_rgba, w, h);
            pvr::render_outlined_glyph(
                &mut canvas,
                gx, gy,
                &bitmap, metrics.width as i32, metrics.height as i32,
                (220, 220, 220), (40, 40, 40), glyph_outline_px, 32,
            );
        }
    }

    let pvr_bytes = pvr::encode_pvr_argb1555_sq_twiddled(&ko_rgba, w, h);
    let cnx = compression::compress(&pvr_bytes, b"pvr");

    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

// ════════════════════════════════════════════════════════════
// SP_WIN_4444 — 에디트모드 하단 "Ⓐ캐릭터 선택→" 라벨
// ════════════════════════════════════════════════════════════

/// SP_WIN_4444.CNX 텍스처의 JP 텍스트를 KO로 교체.
///
/// 256×128 ARGB4444 Rectangle. 둥근 파란 박스 + 하단 텍스트.
/// 보존: Ⓐ 버튼 아이콘 (좌측 ~30px)
/// 교체: キャラ選択へ→ → 캐릭터 선택→
pub fn bake_sp_win_4444(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    let dec = compression::decompress(jp_cnx).context("SP_WIN_4444 CNX 해제 실패")?;
    let tex = pvr::PvrTexture::parse(&dec).context("SP_WIN_4444 PVR 파싱 실패")?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba().context("SP_WIN_4444 RGBA 디코딩 실패")?;

    let ko_text = tr(json, "SP_WIN_4444", "キャラ選択へ→");
    let font_size = font_json.sp_win.size;
    let letter_spacing = 3i32;
    let outline_px = 2i32;
    let pos = (40i32, 78i32);

    let mut ko_rgba = jp_rgba.clone();
    // 원본 JP 라벨 전체를 고정 영역으로 클리어한다. KO 텍스트 bbox 기준으로 지우면
    // KO가 짧을 때 오른쪽의 "へ→" 같은 JP 잔상이 남는다. 좌측 A 버튼과 상단 박스 테두리는 보존.
    clear_region(&mut ko_rgba, w, 32, 80, 224, 36);

    // 텍스트 렌더링
    let mut cursor_x = pos.0;
    for ch in ko_text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, font_size);
        if metrics.width == 0 || metrics.height == 0 {
            cursor_x += (font_size * 0.3) as i32;
            continue;
        }
        let gx = cursor_x + metrics.xmin;
        let gy = pos.1 + (font_size as i32 - metrics.height as i32 - metrics.ymin);
        {
            let mut canvas = pvr::RgbaCanvas::new(&mut ko_rgba, w, h);
            pvr::render_outlined_glyph(
                &mut canvas,
                gx, gy,
                &bitmap, metrics.width as i32, metrics.height as i32,
                (255, 255, 255), (40, 40, 60), outline_px, 32,
            );
        }
        cursor_x += metrics.advance_width as i32 + letter_spacing;
    }

    let pvr_bytes = pvr::encode_pvr_argb4444_rect(&ko_rgba, w, h);
    let cnx = compression::compress(&pvr_bytes, b"pvr");
    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

// ════════════════════════════════════════════════════════════
// CONTINUE — 인게임 일시정지/계속 메뉴
// ════════════════════════════════════════════════════════════

/// CONTINUE.CNX 텍스처의 JP 메뉴 라벨을 KO로 교체.
///
/// 512×256 ARGB1555 Rectangle.
/// 보존: CONTINUE?/YES/NO/GAMEOVER/PAUSE/PLAYER 1234 (영어), ☞ 아이콘
///
/// ## 렌더링 구조
/// 게임이 ATLAS_ARRAY(0x11F84C) UV 테이블에서 sprite 인덱스로 개별 셀을
/// 읽어 메뉴 텍스트를 조립한다. 각 KO 문자를 해당 JP 셀의 정확한 UV 위치에
/// 배치해야 한다. 순차 배치가 아닌 sprite-cell 1:1 매핑 방식.
///
/// ## 공유 sprite 충돌
/// JP는 ー(spr24), る(spr22) 등을 여러 단어에서 재사용.
/// KO는 재사용 불가 → 포즈 화면 우선으로 배치 (ゲームをつづける, おわる).
pub fn bake_continue(
    jp_cnx: &[u8],
    font: &fontdue::Font,
    _json: &serde_json::Value,
    font_json: &crate::font_config::FontConfigJson,
) -> Result<BakeResult> {
    let dec = compression::decompress(jp_cnx).context("CONTINUE CNX 해제 실패")?;
    let tex = pvr::PvrTexture::parse(&dec).context("CONTINUE PVR 파싱 실패")?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba().context("CONTINUE RGBA 디코딩 실패")?;

    let mut ko_rgba = jp_rgba.clone();

    let cell = 32u32;
    let font_size = font_json.continue_texture.cell_size;
    let [fr, fg, fb] = font_json.continue_texture.fill;
    let fill = (fr, fg, fb);
    let [or, og, ob] = font_json.continue_texture.outline_color;
    let outline = (or, og, ob);

    // Sprite → (x, y, KO char) 매핑.
    // UV 테이블 (0x11F73C) 기준, sprite 16-45가 텍스트 셀.
    //
    // 게임 메뉴 조립 시퀀스 (sprite index):
    //   ゲームをつづける [44,24,45,18,19,20,21,22] → 게임을계속한다_
    //   おわる           [41,42,43]                 → 종료_
    //   対戦をつづける   [16,17,18,19,20,21,22]     → 대전계속한다__
    //   ルール変更       [23,24,23,26,27]           → 룰(임)룰경_  ← spr24 충돌
    //   キャラ           [28,29,30]                 → 캐릭터
    //   タイト           [31,32,33]                 → 타이틀
    //   にもどる         [34,35,36,22]              → 로돌아_  ← spr22 충돌
    //   サイズ           [37,32,38]                 → 크(이)기 ← spr32 충돌
    //   コース           [39,24,40]                 → 코(임)스 ← spr24 충돌
    //   おわる           [41,42,43]                 → 종료_
    //   ゲーム           [44,24,45]                 → 게임을  ← spr45=을
    //
    // 충돌 요약:
    //   spr22(る): ゲームをつづける 8번째(blank) vs にもどる 4번째(감) → blank 우선
    //   spr24(ー): ゲーム 2번째(임) vs ルール/コース → 임 우선
    //   spr32(イ): タイト 2번째(이) vs サイズ 2번째(기) → 이 우선
    // sprite → KO 문자 매핑 (디버그 빌드로 확인된 시퀀스):
    //   ゲームをつづける [44,24,45,18,19,20,21,22] → 게임을계속한다_
    //   おわる           [41,42,43]                 → 종료_
    //   Row 3 (コース変更=seg4) → spr39(コ),24(ー),40(ス),26(変),27(更)
    //
    // 공유 sprite 충돌:
    //   spr22(る): Row1 8th=blank, にもどる 4th=감 → blank 우선 (Row1 확정)
    //   spr24(ー): ゲーム 2nd=임, コース/ルール=? → 임 우선
    //   spr32(イ): タイト 2nd=이, サイズ 2nd=기 → 이 우선
    let cell_map: &[(u32, u32, Option<char>)] = &[
        // Row 1 (y=56): sprite 16-27
        (  0, 56, Some('대')), // spr16: 対→대
        ( 32, 56, Some('전')), // spr17: 戦→전
        ( 64, 56, Some('계')), // spr18: を→계 (Row1 pos4)
        ( 96, 56, Some('속')), // spr19: つ→속
        (128, 56, Some('한')), // spr20: づ→한
        (160, 56, Some('다')), // spr21: け→다
        (192, 56, None),       // spr22: る→blank (Row1 8th)
        (224, 56, Some('룰')), // spr23: ル→룰
        (256, 56, Some('임')), // spr24: ー→임 (ゲーム 우선)
        (288, 56, Some('변')), // spr25: /→변
        (320, 56, Some('경')), // spr26: 変→경
        (352, 56, None),       // spr27: 更→blank

        // Row 2 (y=88): sprite 28-43
        (  0, 88, Some('캐')), // spr28: キ→캐
        ( 32, 88, Some('릭')), // spr29: ャ→릭
        ( 64, 88, Some('터')), // spr30: ラ→터
        ( 96, 88, Some('타')), // spr31: タ→타
        (128, 88, Some('이')), // spr32: イ→이
        (160, 88, Some('틀')), // spr33: ト→틀
        (192, 88, Some('로')), // spr34: に→로
        (224, 88, Some('돌')), // spr35: も→돌
        (256, 88, Some('아')), // spr36: ど→아
        (288, 88, Some('크')), // spr37: サ→크
        (320, 88, Some('기')), // spr38: ズ→기
        (352, 88, Some('코')), // spr39: コ→코
        (384, 88, Some('스')), // spr40: ス→스
        (416, 88, Some('종')), // spr41: お→종
        (448, 88, Some('료')), // spr42: わ→료
        (480, 88, None),       // spr43: る→blank

        // ゲム area (y=120): sprite 44-45
        (384, 120, Some('게')), // spr44: ゲ→게
        (416, 120, Some('을')), // spr45: ム→을 (Row1 pos3)
    ];

    // 각 셀을 클리어하고 KO 문자 렌더링
    for &(cx, cy, opt_ch) in cell_map {
        clear_region(&mut ko_rgba, w, cx, cy, cell, cell);
        if let Some(ch) = opt_ch {
            let mut canvas = pvr::RgbaCanvas::new(&mut ko_rgba, w, h);
            render_cell(&mut canvas, font, ch,
                        cx, cy, cell, font_size, fill, outline);
        }
    }

    // ── KO Outer Segments: y=224~256 영역에 16자 베이킹 ──
    // sprite 62-69: "에디트모드를골라" (seg2)
    // sprite 70-73: "대전모드" (seg3)
    // sprite 74-77: "모드선택" (seg4 = コース変更/Select Mode)
    let outer_chars: &[char] = &[
        '에', '디', '트', '모', '드', '를', '골', '라', // seg2
        '대', '전', '모', '드',                         // seg3
        '모', '드', '선', '택',                         // seg4
    ];
    let outer_fill = (100u8, 230, 100);   // 녹색 (OPTION 텍스트 색상)
    let outer_outline = (20u8, 80, 20);   // 어두운 녹색
    // seg4(sprite 74-77)는 PAUSE에서도 사용 → 흰색으로 렌더링
    let pause_fill = fill;       // (220, 220, 220) — PAUSE 텍스트와 동일
    let pause_outline = outline;  // (40, 40, 40)
    for (i, &ch) in outer_chars.iter().enumerate() {
        let cx = (i as u32) * cell;
        let cy = 224u32;
        clear_region(&mut ko_rgba, w, cx, cy, cell, cell);
        let (f, o) = if i >= 12 { (pause_fill, pause_outline) } else { (outer_fill, outer_outline) };
        let mut canvas = pvr::RgbaCanvas::new(&mut ko_rgba, w, h);
        render_cell(&mut canvas, font, ch,
                    cx, cy, cell, font_size, f, o);
    }

    let pvr_bytes = pvr::encode_pvr_argb1555_rect(&ko_rgba, w, h);
    let cnx = compression::compress(&pvr_bytes, b"pvr");
    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

// ════════════════════════════════════════════════════════════
// SPECIAL_FIGURE — 꽈당큐~/야호!/싹쓸이 이펙트 텍스처
// ════════════════════════════════════════════════════════════

/// SPECIAL_FIGURE.CNX 이펙트 텍스처 한글 교체.
///
/// 512×256 ARGB1555 Rectangle. 복잡한 그라데이션/불꽃 효과라서
/// 프로그래밍 렌더링 불가 — 외부 PNG 에셋을 직접 합성.
/// 에셋: assets/kr_special_figures/SPECIAL_FIGURE_KO.png (512×256 RGBA)
pub fn bake_special_figure(jp_cnx: &[u8], ko_png_path: &std::path::Path) -> Result<BakeResult> {
    let dec = compression::decompress(jp_cnx).context("SPECIAL_FIGURE CNX 해제 실패")?;
    let tex = pvr::PvrTexture::parse(&dec).context("SPECIAL_FIGURE PVR 파싱 실패")?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba().context("SPECIAL_FIGURE RGBA 디코딩 실패")?;

    // KO PNG 로드
    let ko_png_data = std::fs::read(ko_png_path)
        .with_context(|| format!("KO PNG 로드 실패: {}", ko_png_path.display()))?;
    let decoder = png::Decoder::new(std::io::Cursor::new(&ko_png_data));
    let mut reader = decoder.read_info()
        .with_context(|| format!("KO PNG 파싱 실패: {}", ko_png_path.display()))?;
    let mut ko_png_buf = vec![0u8; reader.output_buffer_size()];
    let info = reader.next_frame(&mut ko_png_buf)
        .with_context(|| format!("KO PNG 프레임 읽기 실패: {}", ko_png_path.display()))?;

    anyhow::ensure!(
        info.width as usize == w && info.height as usize == h,
        "KO PNG 크기 불일치: {}×{} (expected {}×{})",
        info.width, info.height, w, h
    );

    // JP 텍스처를 투명으로 클리어하고 KO 이미지 합성
    let mut ko_rgba = vec![0u8; w * h * 4]; // 투명 배경

    // KO PNG → ko_rgba (RGBA 채널 복사, 알파 기반)
    let channels = if info.color_type == png::ColorType::Rgba { 4 } else { 3 };
    for y in 0..h {
        for x in 0..w {
            let src = (y * w + x) * channels;
            let dst = (y * w + x) * 4;
            if src + channels <= ko_png_buf.len() && dst + 3 < ko_rgba.len() {
                ko_rgba[dst] = ko_png_buf[src];         // R
                ko_rgba[dst + 1] = ko_png_buf[src + 1]; // G
                ko_rgba[dst + 2] = ko_png_buf[src + 2]; // B
                ko_rgba[dst + 3] = if channels == 4 { ko_png_buf[src + 3] } else { 255 }; // A
            }
        }
    }

    let pvr_bytes = pvr::encode_pvr_argb1555_rect(&ko_rgba, w, h);
    let cnx = compression::compress(&pvr_bytes, b"pvr");

    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

/// 단일 셀에 글리프 1자 중앙 렌더링.
#[allow(clippy::too_many_arguments)]
fn render_cell(
    canvas: &mut pvr::RgbaCanvas,
    font: &fontdue::Font, ch: char,
    cx: u32, cy: u32, cell: u32, font_size: f32,
    fill: (u8, u8, u8), outline: (u8, u8, u8),
) {
    let (metrics, bitmap) = font.rasterize(ch, font_size);
    if metrics.width == 0 || metrics.height == 0 { return; }
    let gx = cx as i32 + (cell as i32 - metrics.width as i32) / 2;
    let gy = cy as i32 + (cell as i32 - metrics.height as i32) / 2;
    pvr::render_outlined_glyph(
        canvas,
        gx, gy,
        &bitmap, metrics.width as i32, metrics.height as i32,
        fill, outline, 1, 32,
    );
}

// ════════════════════════════════════════════════════════════
// RULE1~6 — 게임 룰 설명 텍스처
// ════════════════════════════════════════════════════════════

/// RULE 텍스처용 공통 색상/스타일.
/// 실측: fill (231,231,231), outline (0,0,0), outline ~3px
/// 본문: line height 27px, line spacing 32px, char width ~22px
const RULE_TITLE_FILL: (u8, u8, u8) = (231, 231, 231);
const RULE_TITLE_OUTLINE: (u8, u8, u8) = (0, 0, 0);
const RULE_BODY_FILL: (u8, u8, u8) = (231, 231, 231);
const RULE_BODY_OUTLINE: (u8, u8, u8) = (0, 0, 0);

/// RULE 텍스처 영역 정의 — clear/pos/text_key/is_title 로 간결 표현.
struct RuleRegionDef {
    clear: (u32, u32, u32, u32),
    pos: (i32, i32),
    text_key: &'static str,
    /// true=title(title_size/TITLE색상), false=body(body_size/BODY색상)
    is_title: bool,
    /// font_size override (None=is_title에 따라 자동)
    font_size_override: Option<f32>,
}

/// RULE 공통 베이킹 — rule_key로 JSON 섹션, region_defs로 영역 정의, format으로 PVR 인코딩.
fn bake_rule(
    jp_cnx: &[u8],
    font: &fontdue::Font,
    json: &serde_json::Value,
    font_json: &crate::font_config::FontConfigJson,
    rule_key: &str,
    region_defs: &[RuleRegionDef],
    format: PvrFormat,
) -> Result<BakeResult> {
    let rc = &font_json.rule;
    let ol = rc.outline as i32;
    let regions: Vec<TextRegion> = region_defs.iter().map(|d| {
        let (fill, outline_color, font_size) = if d.is_title {
            (RULE_TITLE_FILL, RULE_TITLE_OUTLINE, d.font_size_override.unwrap_or(rc.title_size))
        } else {
            (RULE_BODY_FILL, RULE_BODY_OUTLINE, d.font_size_override.unwrap_or(rc.body_size))
        };
        TextRegion {
            clear: d.clear, pos: d.pos,
            text: tr(json, rule_key, d.text_key),
            font_size, fill, outline: outline_color, outline_px: ol,
            letter_spacing: 2,
            shadow: Some((0, 0, 0)),
            shadow_offset: (2, 2),
            line_height_override: 32,
            ..Default::default()
        }
    }).collect();
    bake_core(jp_cnx, font, regions, format, rule_key)
}

pub fn bake_rule1(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    bake_rule(jp_cnx, font, json, font_json, "RULE1", &[
        RuleRegionDef { clear: (0, 0, 104, 52), pos: (2, 2), text_key: "title", is_title: true, font_size_override: None },
        // subtitle (상쇄 별 이미지 위) — JP 원본 유지, KO 교체 안 함
        RuleRegionDef { clear: (0, 64, 484, 100), pos: (4, 66), text_key: "body", is_title: false, font_size_override: None },
    ], PvrFormat::SqTwiddled)
}

pub fn bake_rule2(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    bake_rule(jp_cnx, font, json, font_json, "RULE2", &[
        RuleRegionDef { clear: (0, 0, 240, 56), pos: (2, 2), text_key: "title", is_title: true, font_size_override: None },
        RuleRegionDef { clear: (0, 60, 464, 68), pos: (4, 64), text_key: "body1", is_title: false, font_size_override: None },
        RuleRegionDef { clear: (0, 368, 480, 104), pos: (4, 372), text_key: "body2", is_title: false, font_size_override: None },
    ], PvrFormat::SqTwiddled)
}

pub fn bake_rule3(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    bake_rule(jp_cnx, font, json, font_json, "RULE3", &[
        RuleRegionDef { clear: (0, 0, 284, 52), pos: (2, 2), text_key: "title", is_title: true, font_size_override: None },
        RuleRegionDef { clear: (0, 68, 420, 132), pos: (4, 70), text_key: "body1", is_title: false, font_size_override: None },
        RuleRegionDef { clear: (0, 208, 300, 68), pos: (4, 212), text_key: "body2", is_title: false, font_size_override: None },
    ], PvrFormat::SqTwiddled)
}

pub fn bake_rule4(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    bake_rule(jp_cnx, font, json, font_json, "RULE4", &[
        RuleRegionDef { clear: (0, 0, 244, 52), pos: (2, 2), text_key: "title", is_title: true, font_size_override: None },
        RuleRegionDef { clear: (0, 64, 528, 68), pos: (4, 68), text_key: "body", is_title: false, font_size_override: None },
        RuleRegionDef { clear: (0, 128, 416, 100), pos: (4, 132), text_key: "body2", is_title: false, font_size_override: None },
    ], PvrFormat::Rect)
}

pub fn bake_rule5(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    bake_rule(jp_cnx, font, json, font_json, "RULE5", &[
        RuleRegionDef { clear: (0, 0, 196, 52), pos: (4, 4), text_key: "title", is_title: true, font_size_override: None },
        RuleRegionDef { clear: (4, 64, 348, 96), pos: (8, 68), text_key: "body1", is_title: false, font_size_override: None },
        RuleRegionDef { clear: (0, 300, 372, 64), pos: (4, 304), text_key: "body2", is_title: false, font_size_override: None },
    ], PvrFormat::SqTwiddled)
}

pub fn bake_rule6(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    bake_rule(jp_cnx, font, json, font_json, "RULE6", &[
        // 좌측 본문 (큰 블록)
        RuleRegionDef { clear: (0, 0, 324, 256), pos: (2, 4), text_key: "body", is_title: false, font_size_override: None },
        // 우측 하단 "특기" (라벨: 769,191)
        RuleRegionDef { clear: (768, 188, 104, 56), pos: (772, 192), text_key: "title", is_title: true, font_size_override: None },
        // 우측 상단 "특기!" (폭발 이미지) — JP 원본 유지, 클리어/렌더 안 함
    ], PvrFormat::Rect)
}

// ════════════════════════════════════════════════════════════
// HYAKU — 百人戦 UI 라벨 (4종 동일 레이아웃)
// ════════════════════════════════════════════════════════════

pub fn bake_hyaku(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, label: &str, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    let s = "HYAKU";
    let fs = font_json.hyaku.size;
    let ol = font_json.hyaku.outline as i32;
    // 실측: fill ≈ (181,74,0) 갈색, outline ≈ (41,16,0) 어두운 갈색
    let fill = (181, 74, 0);
    let outline = (41, 16, 0);

    // JP PVR 디코딩 (비교 PNG용)
    let dec = compression::decompress(jp_cnx)
        .with_context(|| format!("{} CNX 해제 실패", label))?;
    let tex = pvr::PvrTexture::parse(&dec)
        .with_context(|| format!("{} PVR 파싱 실패", label))?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba()
        .with_context(|| format!("{} RGBA 디코딩 실패", label))?;

    // 깨끗한 배경 PNG 로드 → KO 베이스
    let bg_path = format!("assets/textures/{}_bg.png", label);
    let (bg_rgba, _bw, _bh) = pvr::load_png_rgba(Path::new(&bg_path))
        .with_context(|| format!("{} 배경 PNG 로드 실패", bg_path))?;
    let mut ko_rgba = bg_rgba;

    // KO 텍스트 렌더링 (bg PNG 기반 → clear_color: None = clear 안 함)
    let regions = vec![
        TextRegion { clear: (308, 214, 200, 24), pos: (308, 217), text: tr(json, s, "予告ぷよ"),
            font_size: fs, fill, outline, outline_px: ol, clear_color: None, ..Default::default() },
        TextRegion { clear: (308, 271, 96, 24), pos: (308, 274), text: tr(json, s, "レベル"),
            font_size: fs, fill, outline, outline_px: ol, clear_color: None, ..Default::default() },
        TextRegion { clear: (406, 271, 96, 24), pos: (406, 274), text: tr(json, s, "消去数"),
            font_size: fs, fill, outline, outline_px: ol, clear_color: None, ..Default::default() },
        TextRegion { clear: (308, 329, 200, 24), pos: (308, 332), text: tr(json, s, "連鎖のとくてん"),
            font_size: fs, fill, outline, outline_px: ol, clear_color: None, ..Default::default() },
        TextRegion { clear: (308, 383, 200, 24), pos: (308, 386), text: tr(json, s, "とくてん"),
            font_size: fs, fill, outline, outline_px: ol, clear_color: None, ..Default::default() },
    ];
    apply_text_regions(&mut ko_rgba, w, h, font, &regions, 32);

    // PVR 재인코딩
    let pvr_bytes = pvr::encode_pvr_argb1555_sq_twiddled(&ko_rgba, w, h);
    let cnx = compression::compress(&pvr_bytes, b"pvr");

    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

// ════════════════════════════════════════════════════════════
// HYKU_B — 百人戦 결과 "最大連鎖" 라벨 (256×512, 단일 패널)
// ════════════════════════════════════════════════════════════

pub fn bake_hyku_b(jp_cnx: &[u8], font: &fontdue::Font, json: &serde_json::Value, font_json: &crate::font_config::FontConfigJson) -> Result<BakeResult> {
    let s = "HYKU_B";
    let fs = font_json.hyku_b.size;
    let ol = font_json.hyku_b.outline as i32;
    // HYAKU A와 동일: fill ≈ (181,74,0) 갈색, outline ≈ (41,16,0) 어두운 갈색
    let fill = (181, 74, 0);
    let outline = (41, 16, 0);

    // JP PVR 디코딩 (비교 PNG용)
    let dec = compression::decompress(jp_cnx)
        .with_context(|| "HYKU_B CNX 해제 실패")?;
    let tex = pvr::PvrTexture::parse(&dec)
        .with_context(|| "HYKU_B PVR 파싱 실패")?;
    let w = tex.width as usize;
    let h = tex.height as usize;
    let jp_rgba = tex.decode_rgba()
        .with_context(|| "HYKU_B RGBA 디코딩 실패")?;

    // 깨끗한 배경 PNG 로드 → KO 베이스
    let bg_path = "assets/textures/HYKU_B_bg.png";
    let (bg_rgba, _bw, _bh) = pvr::load_png_rgba(Path::new(bg_path))
        .with_context(|| format!("{} 배경 PNG 로드 실패", bg_path))?;
    let mut ko_rgba = bg_rgba;

    // KO 텍스트 렌더링 — 단일 패널
    // JP 실측: x=[0,83] y=[274,295], "最大連鎖" 84×22px
    let text = tr(json, s, "最大連鎖");
    let regions = vec![
        TextRegion { clear: (0, 272, 90, 28), pos: (2, 276), text,
            font_size: fs, fill, outline, outline_px: ol, clear_color: None, ..Default::default() },
    ];
    apply_text_regions(&mut ko_rgba, w, h, font, &regions, 32);

    // PVR 재인코딩 (256×512, ARGB1555, Rectangle)
    let pvr_bytes = pvr::encode_pvr_argb1555_rect(&ko_rgba, w, h);
    let cnx = compression::compress(&pvr_bytes, b"pvr");

    Ok(BakeResult { cnx, jp_rgba, ko_rgba, width: w, height: h })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clear_region_basic() {
        // 4x4 RGBA 이미지, 모든 픽셀 0xFF
        let img_w = 4;
        let img_h = 4;
        let mut rgba = vec![0xFF_u8; img_w * img_h * 4];

        // (1,1) 위치에서 2x2 영역 클리어 (투명 = 0)
        clear_region(&mut rgba, img_w, 1, 1, 2, 2);

        // 클리어된 영역 검증
        for row in 1..3u32 {
            for col in 1..3u32 {
                let i = (row as usize * img_w + col as usize) * 4;
                assert_eq!(rgba[i], 0, "R at ({col},{row})");
                assert_eq!(rgba[i + 1], 0, "G at ({col},{row})");
                assert_eq!(rgba[i + 2], 0, "B at ({col},{row})");
                assert_eq!(rgba[i + 3], 0, "A at ({col},{row})");
            }
        }

        // 클리어되지 않은 영역 검증 (0,0)
        assert_eq!(rgba[0], 0xFF);
        assert_eq!(rgba[1], 0xFF);
        assert_eq!(rgba[2], 0xFF);
        assert_eq!(rgba[3], 0xFF);

        // 클리어되지 않은 영역 검증 (3,3)
        let i = (3 * img_w + 3) * 4;
        assert_eq!(rgba[i], 0xFF);
    }

    #[test]
    fn test_clear_region_color() {
        let img_w = 4;
        let img_h = 4;
        let mut rgba = vec![0x00_u8; img_w * img_h * 4];

        // 빨간색(255,0,0,255)으로 (0,0)~(2,2) 영역 채우기
        clear_region_color(&mut rgba, img_w, 0, 0, 2, 2, Some((255, 0, 0, 255)));

        for row in 0..2u32 {
            for col in 0..2u32 {
                let i = (row as usize * img_w + col as usize) * 4;
                assert_eq!(rgba[i], 255, "R at ({col},{row})");
                assert_eq!(rgba[i + 1], 0, "G at ({col},{row})");
                assert_eq!(rgba[i + 2], 0, "B at ({col},{row})");
                assert_eq!(rgba[i + 3], 255, "A at ({col},{row})");
            }
        }

        // 채워지지 않은 영역은 원래 값(0) 유지
        let i = (2 * img_w + 2) * 4;
        assert_eq!(rgba[i], 0);
    }

    #[test]
    fn test_clear_region_boundary() {
        // 작은 이미지에서 가장자리까지 클리어 — 패닉 없어야 함
        let img_w = 3;
        let img_h = 3;
        let mut rgba = vec![0xAA_u8; img_w * img_h * 4];

        // 이미지 전체 클리어
        clear_region(&mut rgba, img_w, 0, 0, 3, 3);
        assert!(rgba.iter().all(|&b| b == 0), "전체 클리어 후 모든 바이트 0");

        // 경계 밖까지 요청 — bounds check (i + 3 < rgba.len())으로 패닉 없이 스킵
        let mut rgba = vec![0xBB_u8; img_w * img_h * 4];
        clear_region(&mut rgba, img_w, 1, 1, 10, 10); // w=10, h=10 > 이미지 크기

        // (1,1)~(2,2) 범위만 클리어됨 (범위 내 유효 픽셀)
        let i = (1 * img_w + 1) * 4;
        assert_eq!(rgba[i], 0, "경계 넘는 요청에서 유효 픽셀은 클리어");
        // (0,0)은 범위 밖이므로 원래 값 유지
        assert_eq!(rgba[0], 0xBB);
    }
}
