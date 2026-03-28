//! 폰트 비교 이미지 생성기.
//!
//! 여러 TTF 폰트를 사이즈/윤곽선 조합별로 32×32 셀에 렌더링하여
//! 비교 시트 PNG를 생성한다.

use std::path::Path;

use anyhow::{Context, Result};

/// 샘플 문자 목록
const SAMPLE_CHARS: &[char] = &[
    '가', '나', '다', '라', '마', '아', '르', '르',
    '드', '라', '코', '!', '1', '2', ',', '…',
];

/// 최소 셀 크기
const MIN_CELL: u32 = 32;

pub fn run(fonts_dir: &str, sizes: &[f32], outlines: &[u32], custom_chars: Option<&[char]>, output_dir: &str) -> Result<()> {
    let sample_chars: &[char] = custom_chars.unwrap_or(SAMPLE_CHARS);
    std::fs::create_dir_all(output_dir)?;

    // .ttf 파일 재귀 수집
    let mut font_files: Vec<std::path::PathBuf> = Vec::new();
    collect_ttf_recursive(Path::new(fonts_dir), &mut font_files);
    font_files.sort();

    if font_files.is_empty() {
        anyhow::bail!("{}에서 TTF 파일을 찾을 수 없습니다", fonts_dir);
    }
    println!("폰트 {}개 발견", font_files.len());

    // 셀 크기: 최대 (폰트 사이즈 + 아웃라인×2 + 여백) 기반 동적 계산
    let max_size = sizes.iter().cloned().fold(0.0f32, f32::max);
    let max_outline = outlines.iter().cloned().max().unwrap_or(0);
    let cell = (max_size as u32 + max_outline * 2 + 8).max(MIN_CELL);

    let cols = sample_chars.len() as u32;
    let total_rows = (sizes.len() * outlines.len()) as u32;
    let row_height = cell;
    let label_w = 160u32; // 라벨 영역 폭
    let img_w = label_w + cols * cell;
    let img_h = total_rows * row_height;

    // 라벨용 시스템 폰트 (첫 번째 폰트 사용)
    let label_font_data = std::fs::read(&font_files[0])?;
    let label_font = fontdue::Font::from_bytes(label_font_data.as_slice(), fontdue::FontSettings::default())
        .map_err(|e| anyhow::anyhow!("라벨 폰트 로드 실패: {}", e))?;

    for font_path in &font_files {
        let font_name = font_path.file_stem().unwrap().to_string_lossy();
        let font_data = std::fs::read(font_path)
            .with_context(|| format!("폰트 파일 읽기 실패: {}", font_path.display()))?;
        let font = fontdue::Font::from_bytes(font_data.as_slice(), fontdue::FontSettings::default())
            .map_err(|e| anyhow::anyhow!("폰트 로드 실패 ({}): {}", font_name, e))?;

        let w = img_w as usize;
        let h = img_h as usize;
        let mut rgba = vec![0u8; w * h * 4];

        // 어두운 배경 채우기
        for pixel in rgba.chunks_exact_mut(4) {
            pixel[0] = 32;
            pixel[1] = 32;
            pixel[2] = 48;
            pixel[3] = 255;
        }

        let mut row = 0u32;
        for &size in sizes {
            for &outline in outlines {
                let y_offset = row * row_height;

                // 라벨 렌더링: "20px o2" 등
                let label = format!("{}px o{}", size as u32, outline);
                {
                    let mut canvas = crate::pvr::RgbaCanvas::new(&mut rgba, w, h);
                    render_label(&mut canvas, &label_font, &label,
                        2, y_offset as i32 + 4, 12.0);
                }

                for (col, &ch) in sample_chars.iter().enumerate() {
                    let cx = label_w + (col as u32) * cell;
                    let mut canvas = crate::pvr::RgbaCanvas::new(&mut rgba, w, h);
                    render_cell_at(
                        &mut canvas, &font, ch,
                        cx as i32, y_offset as i32,
                        size, outline,
                    );
                }

                row += 1;
            }
        }

        let out_path = Path::new(output_dir).join(format!("{}_compare.png", font_name));
        save_rgba_png(&rgba, img_w, img_h, &out_path)?;
        println!("  {} → {}", font_name, out_path.display());
    }

    Ok(())
}

/// 단일 글리프를 버퍼의 (cx, cy) 위치에 cell×cell 셀로 렌더링.
fn render_cell_at(
    canvas: &mut crate::pvr::RgbaCanvas,
    font: &fontdue::Font,
    ch: char,
    cx: i32,
    cy: i32,
    font_size: f32,
    outline_px: u32,
) {
    // 셀 크기: font_size + outline*2 + 여백
    let cell_size = (font_size as i32 + outline_px as i32 * 2 + 8).max(MIN_CELL as i32);

    let (metrics, bitmap) = font.rasterize(ch, font_size);
    if metrics.width == 0 || metrics.height == 0 {
        return;
    }

    let gw = metrics.width as i32;
    let gh = metrics.height as i32;

    // X: 셀 내 수평 중앙
    let gx = cx + ((cell_size - gw) / 2).max(0);

    // Y: 베이스라인 기준 배치
    let gy = if let Some(lm) = font.horizontal_line_metrics(font_size) {
        let ascent = lm.ascent.ceil() as i32;
        let descent = (-lm.descent).ceil() as i32;
        let font_height = ascent + descent;
        let pad = ((cell_size - font_height) / 2).max(0);
        let baseline = pad + ascent;
        cy + (baseline - metrics.ymin - gh).max(0)
    } else {
        cy + ((cell_size - gh) / 2).max(0)
    };

    crate::pvr::render_outlined_glyph(
        canvas,
        gx,
        gy,
        &bitmap,
        gw,
        gh,
        (255, 255, 255), // 흰색 채움
        (0, 0, 0),       // 검은 윤곽선
        outline_px as i32,
        32, // alpha threshold
    );
}

/// ASCII 라벨을 버퍼에 렌더링 (윤곽선 없이, 회색).
fn render_label(
    canvas: &mut crate::pvr::RgbaCanvas,
    font: &fontdue::Font, text: &str,
    x: i32, y: i32, size: f32,
) {
    let img_w = canvas.width;
    let img_h = canvas.height;
    let rgba = &mut *canvas.data;
    let mut cx = x;
    for ch in text.chars() {
        let (metrics, bitmap) = font.rasterize(ch, size);
        if metrics.width == 0 || metrics.height == 0 {
            cx += (size * 0.3) as i32;
            continue;
        }
        let gx = cx + metrics.xmin;
        let gy = y + (size as i32 - metrics.height as i32 - metrics.ymin).max(0);
        // 직접 그리기 (윤곽선 없이)
        for py in 0..metrics.height {
            for px in 0..metrics.width {
                let alpha = bitmap[py * metrics.width + px];
                if alpha < 32 { continue; }
                let dx = gx + px as i32;
                let dy = gy + py as i32;
                if dx < 0 || dy < 0 || dx >= img_w as i32 || dy >= img_h as i32 { continue; }
                let idx = ((dy as usize) * img_w + dx as usize) * 4;
                if idx + 3 >= rgba.len() { continue; }
                let a = alpha as f32 / 255.0;
                rgba[idx]     = (rgba[idx]     as f32 * (1.0 - a) + 180.0 * a) as u8;
                rgba[idx + 1] = (rgba[idx + 1] as f32 * (1.0 - a) + 180.0 * a) as u8;
                rgba[idx + 2] = (rgba[idx + 2] as f32 * (1.0 - a) + 200.0 * a) as u8;
                rgba[idx + 3] = 255;
            }
        }
        cx += metrics.advance_width as i32;
    }
}

/// 디렉토리 재귀 탐색으로 .ttf 파일 수집.
fn collect_ttf_recursive(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let entries = match std::fs::read_dir(dir) {
        Ok(e) => e,
        Err(_) => return,
    };
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        if path.is_dir() {
            collect_ttf_recursive(&path, out);
        } else if path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ttf")) {
            out.push(path);
        }
    }
}

/// RGBA 버퍼를 PNG로 저장.
fn save_rgba_png(data: &[u8], width: u32, height: u32, path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let file = std::fs::File::create(path)
        .with_context(|| format!("PNG 파일 생성 실패: {}", path.display()))?;
    let w = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().context("PNG 헤더 쓰기 실패")?;
    writer
        .write_image_data(data)
        .context("PNG 데이터 쓰기 실패")?;
    Ok(())
}
