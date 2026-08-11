use anyhow::{Context, Result};
use std::path::Path;

use crate::font;

pub fn cmd_font(
    ttf_path: &str,
    output_dir: &str,
    font_size: f32,
    outline_px: u32,
    threshold: u8,
    translations_dir: &str,
) -> Result<()> {
    println!("=== 한글 폰트 생성 ===\n");

    let config = font::FontConfig {
        font_size,
        outline_px,
        cell_size: 32,
        alpha_threshold: threshold,
    };

    // 1. 번역 파일에서 한글 문자 수집
    println!("번역 파일에서 한글 문자 수집...");
    let chars = font::collect_render_chars(Path::new(translations_dir))
        .context("한글 문자 수집 실패")?;
    println!("  렌더링 대상 문자: {}자", chars.len());
    let total_slots: usize = font::TOTAL_KO_CAPACITY;
    if chars.len() > total_slots {
        println!("  경고: {}슬롯 초과 ({}자) — {}자 넘침",
            total_slots, chars.len(), chars.len() - total_slots);
    }

    // 2. TTF 로드
    println!("\nTTF 로드: {}", ttf_path);
    let font_data = std::fs::read(ttf_path)
        .with_context(|| format!("TTF 읽기 실패: {}", ttf_path))?;
    let font = fontdue::Font::from_bytes(font_data.as_slice(), fontdue::FontSettings::default())
        .map_err(|e| anyhow::anyhow!("폰트 로드 실패: {}", e))?;

    // 3. 아틀라스 생성
    println!("\n아틀라스 생성 (size={}px, outline={}px, threshold={})...",
        font_size, outline_px, threshold);
    let (atlases, number_atlas, mapping) = font::generate_atlases(&font, &chars, &config)
        .context("아틀라스 생성 실패")?;

    println!("  매핑: {}개 문자 → 글리프 인덱스", mapping.char_to_index.len());

    // 4. 출력
    std::fs::create_dir_all(output_dir)?;
    for atlas in atlases.iter().chain(std::iter::once(&number_atlas)) {
        // PNG (검증용)
        let png_path = Path::new(output_dir).join(format!("{}.png", atlas.name));
        font::save_png(atlas, &png_path)
            .with_context(|| format!("{} PNG 저장 실패", atlas.name))?;
        println!("  PNG → {}", png_path.display());

        // PVR (실제 패치용)
        let pvr_path = Path::new(output_dir).join(format!("{}.pvr", atlas.name));
        let pvr_bytes = if atlas.width == atlas.height {
            font::atlas_to_pvr_twiddled_bytes(atlas)
        } else {
            font::atlas_to_pvr_bytes(atlas)
        };
        std::fs::write(&pvr_path, pvr_bytes)
            .with_context(|| format!("{} PVR 저장 실패", atlas.name))?;
        println!("  PVR → {}", pvr_path.display());

        // 매핑 JSON
        let map_path = Path::new(output_dir).join(format!("{}_map.json", atlas.name));
        font::save_mapping(atlas, &config, &map_path)
            .with_context(|| format!("{} 매핑 저장 실패", atlas.name))?;
        println!("  MAP → {}", map_path.display());
    }

    println!("\n폰트 생성 완료 → {}", output_dir);
    Ok(())
}
