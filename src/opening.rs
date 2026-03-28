//! 오프닝 자막 베이킹.
//!
//! JP 오프닝 PVR 텍스처에 한글 자막을 렌더링하여 새 PVR 바이트를 생성한다.

use anyhow::{Context, Result};
use std::collections::HashMap;
use std::path::Path;

use crate::compression;
use crate::pvr;

/// 자막 베이킹 설정.
pub struct SubtitleConfig {
    /// 폰트 크기 (px).
    pub font_size: f32,
    /// 윤곽선 두께 (px).
    pub outline_px: u32,
    /// 알파 임계값 (0-255).
    pub alpha_threshold: u8,
    /// 반투명 배경 알파값 (0-255).
    #[allow(dead_code)]
    pub bg_alpha: u8,
    /// 행간 (px).
    pub line_gap: u32,
    /// 하단 여백 (px).
    pub bottom_margin: u32,
    /// 자간 (px). 양수=넓게, 음수=좁게.
    pub spacing: f32,
}

impl Default for SubtitleConfig {
    fn default() -> Self {
        Self {
            font_size: 20.0,
            outline_px: 3,
            alpha_threshold: 32,
            bg_alpha: 0,
            line_gap: 6,
            bottom_margin: 20,
            spacing: 0.0,
        }
    }
}

/// 자막 JSON 로드.
pub fn load_subtitles(path: &Path) -> Result<HashMap<String, String>> {
    let content = std::fs::read_to_string(path)
        .with_context(|| format!("오프닝 자막 파일 읽기 실패: {}", path.display()))?;
    let json: serde_json::Value = serde_json::from_str(&content)
        .with_context(|| format!("오프닝 자막 JSON 파싱 실패: {}", path.display()))?;

    let subs = json
        .get("subtitles")
        .and_then(|v| v.as_object())
        .context("subtitles 필드 없음")?;

    let mut map = HashMap::new();
    for (key, val) in subs {
        if let Some(text) = val.as_str() {
            map.insert(key.clone(), text.to_string());
        }
    }
    Ok(map)
}

/// JP CNX 텍스처에 한글 자막을 베이킹하여 새 CNX 바이트를 반환한다.
///
/// 1. CNX 해제 → PVR 파싱 → RGBA 디코딩
/// 2. 텍스트 렌더링 (하단 영역)
/// 3. RGBA → PVR(ARGB1555) 인코딩
/// 4. CNX 압축
///    베이킹 결과: CNX 바이트 + 렌더된 자막 영역 좌표.
pub struct BakeResult {
    pub cnx_bytes: Vec<u8>,
    /// 자막 strip 목록 (3줄 단위로 분할). 1개 이상.
    pub strips: Vec<SubtitleRect>,
    /// 텍스처 전체 크기.
    pub texture_width: u32,
    pub texture_height: u32,
}

/// strip당 최대 줄 수
const MAX_LINES_PER_STRIP: usize = 3;

pub fn bake_subtitle(
    jp_cnx_data: &[u8],
    text: &str,
    font: &fontdue::Font,
    config: &SubtitleConfig,
) -> Result<BakeResult> {
    // 1. CNX 해제
    let pvr_data = compression::decompress(jp_cnx_data)
        .context("오프닝 CNX 해제 실패")?;

    // 2. PVR 파싱 → RGBA 버퍼
    let texture = pvr::PvrTexture::parse(&pvr_data)
        .context("오프닝 PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;
    let mut rgba = texture.decode_rgba()
        .context("오프닝 텍스처 RGBA 디코딩 실패")?;

    // 3. 텍스트 렌더링 → strip별 렌더 영역 좌표 반환
    let rects = render_subtitle_text(&mut rgba, w, h, text, font, config)?;

    // 4. RGBA → PVR 인코딩
    let pvr_bytes = encode_pvr(&rgba, w, h, &texture);

    // 5. CNX 압축
    let cnx_bytes = compression::compress(&pvr_bytes, b"bin");

    Ok(BakeResult {
        cnx_bytes,
        strips: rects,
        texture_width: w as u32,
        texture_height: h as u32,
    })
}

/// 자막 텍스트의 렌더 영역 (UV strip 좌표 생성용).
#[derive(Debug, Clone)]
pub struct SubtitleRect {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// RGBA 버퍼에 자막 텍스트를 multi-strip으로 렌더링하고, strip별 영역 좌표를 반환한다.
///
/// 텍스트를 MAX_LINES_PER_STRIP(3) 줄 단위로 분할하여 텍스처 하단에 순차 배치.
/// 각 strip은 독립적인 UV region으로 FSM이 시간 순차 표시한다.
fn render_subtitle_text(
    rgba: &mut [u8],
    img_w: usize,
    img_h: usize,
    text: &str,
    font: &fontdue::Font,
    config: &SubtitleConfig,
) -> Result<Vec<SubtitleRect>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let line_height = config.font_size as u32 + config.line_gap;

    // 줄을 MAX_LINES_PER_STRIP 단위로 그룹화
    let groups: Vec<&[&str]> = lines.chunks(MAX_LINES_PER_STRIP).collect();
    let num_strips = groups.len();

    // strip 높이 계산: 최대 줄 수 기준 + 여백
    let strip_text_height = MAX_LINES_PER_STRIP as u32 * line_height;
    let strip_gap = 8u32; // strip 간 간격
    let strip_total_height = strip_text_height + config.bottom_margin;

    // 전체 strip 영역 = strip 수 × strip 높이 + gap
    let total_strips_height =
        num_strips as u32 * strip_total_height + (num_strips as u32 - 1) * strip_gap;

    // 텍스처 하단부터 역순 배치
    let strips_start_y = img_h as u32 - total_strips_height;

    let mut rects = Vec::with_capacity(num_strips);

    for (group_idx, group) in groups.iter().enumerate() {
        let strip_y = strips_start_y + group_idx as u32 * (strip_total_height + strip_gap);
        let strip_bottom = strip_y + strip_total_height;

        // strip 영역 투명 클리어
        for y in strip_y..strip_bottom.min(img_h as u32) {
            for x in 0..img_w as u32 {
                let idx = (y as usize * img_w + x as usize) * 4;
                if idx + 3 < rgba.len() {
                    rgba[idx] = 0;
                    rgba[idx + 1] = 0;
                    rgba[idx + 2] = 0;
                    rgba[idx + 3] = 0;
                }
            }
        }

        // 그룹 내 텍스트 렌더링 (strip 영역 내 수직 중앙)
        let group_text_height = group.len() as u32 * line_height;
        let text_y = strip_y + (strip_total_height - group_text_height) / 2;

        for (line_idx, line) in group.iter().enumerate() {
            let y = text_y + line_idx as u32 * line_height;
            render_line_centered(rgba, img_w, img_h, font, line, y, config);
        }

        rects.push(SubtitleRect {
            x: 0,
            y: strip_y,
            w: img_w as u32,
            h: strip_total_height,
        });
    }

    Ok(rects)
}

/// 단일 텍스트 줄을 중앙 정렬로 렌더링한다.
///
/// 흰색 본체 + 검정 윤곽선. RGBA 버퍼에 직접 기록.
pub fn render_line_centered(
    rgba: &mut [u8],
    img_w: usize,
    img_h: usize,
    font: &fontdue::Font,
    text: &str,
    y: u32,
    config: &SubtitleConfig,
) {
    // 1단계: 줄 전체 너비 측정 (자간 포함)
    let char_count = text.chars().count() as i32;
    let total_spacing = if char_count > 1 {
        ((char_count - 1) as f32 * config.spacing) as i32
    } else {
        0
    };
    let mut total_width: i32 = 0;
    let glyphs: Vec<(fontdue::Metrics, Vec<u8>)> = text
        .chars()
        .map(|ch| {
            let (metrics, bitmap) = font.rasterize(ch, config.font_size);
            total_width += metrics.advance_width as i32;
            (metrics, bitmap)
        })
        .collect();
    total_width += total_spacing;

    // 2단계: 시작 X (중앙 정렬)
    let start_x = ((img_w as i32 - total_width) / 2).max(0);
    let mut cursor_x = start_x;

    // 베이스라인 오프셋 계산 (font.rs와 동일 로직)
    let baseline_offset = if let Some(lm) = font.horizontal_line_metrics(config.font_size) {
        lm.ascent.ceil() as i32
    } else {
        config.font_size as i32
    };

    // 3단계: 각 글리프를 윤곽선 + 본체로 렌더링
    for (metrics, bitmap) in &glyphs {
        let gw = metrics.width as i32;
        let gh = metrics.height as i32;

        if gw == 0 || gh == 0 {
            cursor_x += metrics.advance_width as i32;
            continue;
        }

        // 베이스라인 기준 오프셋 (font.rs render_glyph_cell과 동일 로직)
        let gx = cursor_x + metrics.xmin;
        let gy = y as i32 + baseline_offset - metrics.ymin - metrics.height as i32;

        // 알파 맵 생성
        let mut alpha_map = vec![false; (gw * gh) as usize];
        for by in 0..gh {
            for bx in 0..gw {
                let coverage = bitmap[(by * gw + bx) as usize];
                if coverage > config.alpha_threshold {
                    alpha_map[(by * gw + bx) as usize] = true;
                }
            }
        }

        // 윤곽선 (검정)
        let r = config.outline_px as i32;
        for by in -r..gh + r {
            for bx in -r..gw + r {
                let px = gx + bx;
                let py = gy + by;
                if px < 0 || px >= img_w as i32 || py < 0 || py >= img_h as i32 {
                    continue;
                }
                // 이 픽셀이 윤곽선 영역인지 확인
                let in_glyph = bx >= 0
                    && bx < gw
                    && by >= 0
                    && by < gh
                    && alpha_map[(by * gw + bx) as usize];
                if in_glyph {
                    continue; // 본체는 나중에
                }
                // 인접한 글리프 픽셀이 있으면 윤곽선
                let mut is_outline = false;
                'outer: for dy in -r..=r {
                    for dx in -r..=r {
                        if dx * dx + dy * dy > r * r {
                            continue;
                        }
                        let nx = bx + dx;
                        let ny = by + dy;
                        if nx >= 0
                            && nx < gw
                            && ny >= 0
                            && ny < gh
                            && alpha_map[(ny * gw + nx) as usize]
                        {
                            is_outline = true;
                            break 'outer;
                        }
                    }
                }
                if is_outline {
                    let idx = (py as usize * img_w + px as usize) * 4;
                    if idx + 3 < rgba.len() {
                        rgba[idx] = 0;
                        rgba[idx + 1] = 0;
                        rgba[idx + 2] = 0;
                        rgba[idx + 3] = 255;
                    }
                }
            }
        }

        // 본체 (흰색)
        for by in 0..gh {
            for bx in 0..gw {
                if !alpha_map[(by * gw + bx) as usize] {
                    continue;
                }
                let px = gx + bx;
                let py = gy + by;
                if px < 0 || px >= img_w as i32 || py < 0 || py >= img_h as i32 {
                    continue;
                }
                let idx = (py as usize * img_w + px as usize) * 4;
                if idx + 3 < rgba.len() {
                    rgba[idx] = 255;
                    rgba[idx + 1] = 255;
                    rgba[idx + 2] = 255;
                    rgba[idx + 3] = 255;
                }
            }
        }

        cursor_x += metrics.advance_width as i32 + config.spacing as i32;
    }
}

/// RGBA 버퍼를 PVR(ARGB1555) 바이트로 인코딩.
/// 원본 텍스처의 포맷(Rectangle/SquareTwiddled)을 유지한다.
fn encode_pvr(rgba: &[u8], w: usize, h: usize, original: &pvr::PvrTexture) -> Vec<u8> {
    let pixel_count = w * h;
    let data_size = pixel_count * 2;
    let pvrt_total = 8 + data_size;

    let mut buf = Vec::with_capacity(16 + data_size);

    // PVRT 헤더
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x00); // pixel_format: ARGB1555
    let texture_type = match original.texture_type {
        pvr::TextureType::SquareTwiddled => 0x01u8,
        _ => 0x09u8, // Rectangle
    };
    buf.push(texture_type);
    buf.extend_from_slice(&0u16.to_le_bytes()); // padding
    buf.extend_from_slice(&(w as u16).to_le_bytes());
    buf.extend_from_slice(&(h as u16).to_le_bytes());

    match original.texture_type {
        pvr::TextureType::SquareTwiddled => {
            let mut twiddled = vec![0u16; pixel_count];
            for y in 0..h {
                for x in 0..w {
                    let si = (y * w + x) * 4;
                    let pixel = pvr::rgba_to_argb1555(rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3]);
                    let ti = pvr::twiddle_index(x, y);
                    if ti < pixel_count {
                        twiddled[ti] = pixel;
                    }
                }
            }
            for pixel in &twiddled {
                buf.extend_from_slice(&pixel.to_le_bytes());
            }
        }
        _ => {
            // Rectangle: 리니어 row-major
            for i in 0..pixel_count {
                let si = i * 4;
                let pixel = pvr::rgba_to_argb1555(rgba[si], rgba[si + 1], rgba[si + 2], rgba[si + 3]);
                buf.extend_from_slice(&pixel.to_le_bytes());
            }
        }
    }

    buf
}

/// 오프닝 텍스처 이름 목록 (빌드 파이프라인용).
pub const OPENING_TEXTURES: &[&str] = &[
    "OPENING1",
    "OPENING2",
    "OPENING3",
    "OPENIN4A",
    "OPENIN4B",
    "OPENING5",
    "OPENING6",
    "OPENING7",
    "OPENING8",
    "OP4_EF",
];
