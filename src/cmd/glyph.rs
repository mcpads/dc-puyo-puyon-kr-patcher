use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::path::Path;

use crate::pvr;

/// 폰트 관련 PVR 파일 목록.
const FONT_FILES: &[&str] = &[
    "HIRA", "KATA", "KANJI", "KANJI2", "NUMBER", "FONTDRAW", "FONTNAZO",
    "ED_FONT", "GLAY_FON", "FONT_1P2P_B", "MODE_KAN", "NAME",
];

/// 글리프 그리드 설정.
struct GlyphGrid {
    cell_w: u32,
    cell_h: u32,
}

/// 폰트별 셀 크기 설정.
fn glyph_grid_for(name: &str) -> GlyphGrid {
    match name {
        // 메인 텍스트 폰트 (512×256, 32×32 셀)
        "HIRA" | "KATA" | "KANJI" | "KANJI2" => GlyphGrid { cell_w: 32, cell_h: 32 },
        // 나조뿌요 폰트 (512×512, 32×32 셀)
        "FONTNAZO" => GlyphGrid { cell_w: 32, cell_h: 32 },
        // UI 폰트 (256×256, 32×32 셀)
        "GLAY_FON" | "FONT_1P2P_B" => GlyphGrid { cell_w: 32, cell_h: 32 },
        // 엔딩 크레딧 모노 폰트 (256×128, 12×32 셀)
        "ED_FONT" => GlyphGrid { cell_w: 12, cell_h: 32 },
        // 캐릭터 이름 배지 (512×256, 128×48 셀, 4×5 그리드, 하단 16px 미사용)
        "NAME" => GlyphGrid { cell_w: 128, cell_h: 48 },
        // 8BPP 팔레트 폰트 (512×512, 32×32 셀)
        "FONTDRAW" | "MODE_KAN" => GlyphGrid { cell_w: 32, cell_h: 32 },
        _ => GlyphGrid { cell_w: 32, cell_h: 32 },
    }
}

#[derive(Serialize, Deserialize)]
pub(crate) struct GlyphMap {
    pub texture: String,
    pub source_file: String,
    pub texture_width: u32,
    pub texture_height: u32,
    pub pixel_format: String,
    pub texture_type: String,
    pub cell_width: u32,
    pub cell_height: u32,
    pub columns: u32,
    pub rows: u32,
    pub total_slots: u32,
    pub used_slots: u32,
    pub glyphs: Vec<GlyphEntry>,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct GlyphEntry {
    pub index: u32,
    pub row: u32,
    pub col: u32,
    pub x: u32,
    pub y: u32,
    pub empty: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub char_value: String,
}

/// 폰트 텍스처를 셀 단위로 분할하고 매핑 JSON 생성.
fn split_glyph_texture(
    name: &str,
    tex: &pvr::PvrTexture,
    rgba: &[u8],
    output_dir: &str,
) -> Result<()> {
    let grid = glyph_grid_for(name);
    let cols = tex.width / grid.cell_w;
    let rows = tex.height / grid.cell_h;
    let total = cols * rows;

    // 셀 출력 디렉토리
    let cell_dir = Path::new(output_dir).join(name);
    std::fs::create_dir_all(&cell_dir)?;

    let mut glyphs = Vec::with_capacity(total as usize);
    let mut used = 0u32;

    for row in 0..rows {
        for col in 0..cols {
            let index = row * cols + col;
            let x = col * grid.cell_w;
            let y = row * grid.cell_h;

            let empty = pvr::PvrTexture::is_region_empty(
                rgba, tex.width, x, y, grid.cell_w, grid.cell_h,
            );

            if !empty {
                used += 1;
                let cell_path = cell_dir.join(format!("{:03}.png", index));
                pvr::PvrTexture::save_rgba_region_png(
                    rgba, tex.width, x, y, grid.cell_w, grid.cell_h, &cell_path,
                ).with_context(|| format!("{} 셀 {} 저장 실패", name, index))?;
            }

            glyphs.push(GlyphEntry {
                index,
                row,
                col,
                x,
                y,
                empty,
                char_value: String::new(),
            });
        }
    }

    // JSON 매핑 파일
    let map = GlyphMap {
        texture: name.to_string(),
        source_file: format!("{}.CNX", name),
        texture_width: tex.width,
        texture_height: tex.height,
        pixel_format: format!("{:?}", tex.pixel_format),
        texture_type: format!("{:?}", tex.texture_type),
        cell_width: grid.cell_w,
        cell_height: grid.cell_h,
        columns: cols,
        rows,
        total_slots: total,
        used_slots: used,
        glyphs,
    };

    let json_path = Path::new(output_dir).join(format!("{}_map.json", name));
    let json = serde_json::to_string_pretty(&map)
        .context("JSON 직렬화 실패")?;
    std::fs::write(&json_path, &json)?;

    println!("    분할 → {}×{} 그리드, {} 셀 중 {} 사용", cols, rows, total, used);

    Ok(())
}

/// 바둑판 시트 생성: 모든 글리프를 16열 그리드로 배치.
fn generate_contact_sheet(
    name: &str,
    tex: &pvr::PvrTexture,
    rgba: &[u8],
    output_dir: &str,
) -> Result<()> {
    let grid = glyph_grid_for(name);
    let tex_cols = tex.width / grid.cell_w;
    let tex_rows = tex.height / grid.cell_h;
    let total = tex_cols * tex_rows;

    // 시트 열 수: 셀이 큰 폰트(NAME)는 원래 열 수 유지, 나머지 16열
    let sheet_cols = if grid.cell_w > 32 {
        tex_cols
    } else {
        16u32.min(total)
    };
    let sheet_rows = total.div_ceil(sheet_cols);

    // 셀 간 1px 구분선 포함
    let border = 1u32;
    let sw = sheet_cols * grid.cell_w + (sheet_cols + 1) * border;
    let sh = sheet_rows * grid.cell_h + (sheet_rows + 1) * border;
    let swu = sw as usize;
    let shu = sh as usize;

    // 전체를 구분선 색(진한 회색)으로 초기화
    let mut sheet = vec![0u8; swu * shu * 4];
    for i in 0..(swu * shu) {
        sheet[i * 4] = 96;
        sheet[i * 4 + 1] = 96;
        sheet[i * 4 + 2] = 96;
        sheet[i * 4 + 3] = 255;
    }

    // 셀 배경을 체크무늬로 채우고 글리프 복사
    let tw = tex.width as usize;
    for idx in 0..total {
        let src_col = idx % tex_cols;
        let src_row = idx / tex_cols;
        let src_x = (src_col * grid.cell_w) as usize;
        let src_y = (src_row * grid.cell_h) as usize;

        let dst_col = idx % sheet_cols;
        let dst_row = idx / sheet_cols;
        let dst_x = (border + dst_col * (grid.cell_w + border)) as usize;
        let dst_y = (border + dst_row * (grid.cell_h + border)) as usize;

        // 체크무늬 배경 + 글리프 합성
        let dark = (dst_col + dst_row) % 2 == 0;
        let bg = if dark { 200u8 } else { 240u8 };

        for cy in 0..grid.cell_h as usize {
            for cx in 0..grid.cell_w as usize {
                let si = ((src_y + cy) * tw + (src_x + cx)) * 4;
                let di = ((dst_y + cy) * swu + (dst_x + cx)) * 4;

                let a = rgba[si + 3];
                if a == 255 {
                    sheet[di] = rgba[si];
                    sheet[di + 1] = rgba[si + 1];
                    sheet[di + 2] = rgba[si + 2];
                    sheet[di + 3] = 255;
                } else if a > 0 {
                    let af = a as f32 / 255.0;
                    let inv = 1.0 - af;
                    sheet[di] = (rgba[si] as f32 * af + bg as f32 * inv) as u8;
                    sheet[di + 1] = (rgba[si + 1] as f32 * af + bg as f32 * inv) as u8;
                    sheet[di + 2] = (rgba[si + 2] as f32 * af + bg as f32 * inv) as u8;
                    sheet[di + 3] = 255;
                } else {
                    sheet[di] = bg;
                    sheet[di + 1] = bg;
                    sheet[di + 2] = bg;
                    sheet[di + 3] = 255;
                }
            }
        }
    }

    let path = Path::new(output_dir).join(format!("{}_sheet.png", name));
    let file = std::fs::File::create(&path)?;
    let w = std::io::BufWriter::new(file);
    let mut encoder = png::Encoder::new(w, sw, sh);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder
        .write_header()
        .context("PNG 헤더 쓰기 실패")?;
    writer
        .write_image_data(&sheet)
        .context("PNG 이미지 데이터 쓰기 실패")?;

    println!("    시트 → {} ({}×{} 셀, {}×{}px)", path.display(), sheet_cols, sheet_rows, sw, sh);

    Ok(())
}

pub fn cmd_glyph(input_dir: &str, output_dir: &str) -> Result<()> {
    std::fs::create_dir_all(output_dir)?;

    println!("=== 폰트 PVR → PNG 변환 + 글리프 분할 ===\n");

    // .dec 파일 (CNX 해제된 폰트)
    for name in FONT_FILES {
        let dec_path = Path::new(input_dir).join(format!("{}.dec", name));
        if !dec_path.exists() {
            println!("  {} — 파일 없음, 건너뜀", dec_path.display());
            continue;
        }

        let data = std::fs::read(&dec_path)
            .with_context(|| format!("{} 읽기 실패", dec_path.display()))?;

        match pvr::PvrTexture::parse(&data) {
            Ok(tex) => {
                // 전체 텍스처 PNG
                let png_path = Path::new(output_dir).join(format!("{}.png", name));
                tex.save_png(&png_path)
                    .with_context(|| format!("{} PNG 저장 실패", name))?;
                println!("  {} → {} ({})", name, png_path.display(), tex.format_summary());

                // RGBA 디코딩 (분할 + 바둑판 공유)
                let rgba = match tex.decode_rgba() {
                    Ok(r) => r,
                    Err(e) => {
                        println!("  {} — RGBA 디코딩 실패 (팔레트 텍스처?): {}", name, e);
                        continue;
                    }
                };

                // 셀 분할 + JSON 매핑
                split_glyph_texture(name, &tex, &rgba, output_dir)?;

                // 바둑판 시트
                generate_contact_sheet(name, &tex, &rgba, output_dir)?;
            }
            Err(e) => {
                println!("  {} — PVR 파싱 실패: {}", name, e);
            }
        }
    }

    // GDTEX.PVR (비압축)
    let gdtex_path = Path::new(input_dir).join("0GDTEX.PVR");
    if gdtex_path.exists() {
        let data = std::fs::read(&gdtex_path)?;
        match pvr::PvrTexture::parse(&data) {
            Ok(tex) => {
                let png_path = Path::new(output_dir).join("GDTEX.png");
                tex.save_png(&png_path)?;
                println!("  GDTEX → {} ({})", png_path.display(), tex.format_summary());
            }
            Err(e) => println!("  GDTEX — PVR 파싱 실패: {}", e),
        }
    }

    println!("\n글리프 추출 완료 → {}", output_dir);
    Ok(())
}
