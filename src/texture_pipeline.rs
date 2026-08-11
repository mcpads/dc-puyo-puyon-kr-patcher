//! 텍스처 교체/베이킹 파이프라인 — BuildPipeline 구조체 + Phase 6 텍스처 교체 함수들.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};

use crate::compression;
use crate::disc::{self, DiscImage, Iso9660};
use crate::font;
use crate::option;
use crate::option_title;
use crate::pvr;
use crate::system_texture;
use crate::disc_util::{find_track_for_lba, load_font};
use crate::build::{BuildConfig, FontCache};

/// JP CNX → 압축해제 → PVR 파싱 → RGBA 디코딩 헬퍼.
fn decode_cnx_to_rgba(cnx_data: &[u8], name: &str) -> Result<(Vec<u8>, usize, usize)> {
    let dec = compression::decompress(cnx_data)
        .with_context(|| format!("{} CNX 해제 실패", name))?;
    let tex = pvr::PvrTexture::parse(&dec)
        .with_context(|| format!("{} PVR 파싱 실패", name))?;
    let rgba = tex.decode_rgba()
        .with_context(|| format!("{} RGBA 디코딩 실패", name))?;
    Ok((rgba, tex.width as usize, tex.height as usize))
}

/// NUMBER.CNX는 원본 아이콘/기호 픽셀을 보존하고, 안전 tail 슬롯만 한글 ext로 덮는다.
fn compose_number_atlas_from_original(
    original_rgba: &[u8],
    original_width: usize,
    original_height: usize,
    ext_atlas: &font::FontAtlas,
) -> Result<font::FontAtlas> {
    anyhow::ensure!(
        original_width == ext_atlas.width as usize && original_height == ext_atlas.height as usize,
        "NUMBER 원본 크기 불일치: 원본 {}x{}, atlas {}x{}",
        original_width, original_height, ext_atlas.width, ext_atlas.height
    );

    let cell_w = ext_atlas.width as usize / ext_atlas.columns as usize;
    let cell_h = ext_atlas.height as usize / ext_atlas.rows as usize;
    let mut rgba = original_rgba.to_vec();

    for &slot in font::NUMBER_FONT_REBUILD_PHYSICAL_SLOTS
        .iter()
        .chain(font::NUMBER_EXT_PHYSICAL_SLOTS.iter())
    {
        if !matches!(ext_atlas.chars.get(slot), Some(Some(_))) {
            continue;
        }

        let col = slot % ext_atlas.columns as usize;
        let row = slot / ext_atlas.columns as usize;
        let sx = col * cell_w;
        let sy = row * cell_h;

        for y in 0..cell_h {
            let src = ((sy + y) * ext_atlas.width as usize + sx) * 4;
            let dst = ((sy + y) * original_width + sx) * 4;
            let len = cell_w * 4;
            rgba[dst..dst + len].copy_from_slice(&ext_atlas.rgba[src..src + len]);
        }
    }

    Ok(font::FontAtlas {
        name: ext_atlas.name.clone(),
        width: ext_atlas.width,
        height: ext_atlas.height,
        rgba,
        chars: ext_atlas.chars.clone(),
        columns: ext_atlas.columns,
        rows: ext_atlas.rows,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pixel_at(rgba: &[u8], width: usize, x: usize, y: usize) -> &[u8] {
        let offset = (y * width + x) * 4;
        &rgba[offset..offset + 4]
    }

    #[test]
    fn number_composition_preserves_original_and_overlays_ext_only() {
        let width = 256usize;
        let height = 256usize;
        let mut original = vec![0u8; width * height * 4];
        for px in original.chunks_exact_mut(4) {
            px.copy_from_slice(&[1, 2, 3, 255]);
        }

        let mut ext_rgba = vec![0u8; width * height * 4];
        let mut chars = vec![None; 64];
        let rebuild_slot = 18usize; // '?': 일반 문자라 KO 폰트로 다시 덮는다.
        let overlay_slot = font::NUMBER_EXT_PHYSICAL_SLOTS[0];
        chars[rebuild_slot] = Some('?');
        chars[overlay_slot] = Some('A');

        let cell = 32usize;
        let rx0 = (rebuild_slot % 8) * cell;
        let ry0 = (rebuild_slot / 8) * cell;
        for y in ry0..ry0 + cell {
            for x in rx0..rx0 + cell {
                let offset = (y * width + x) * 4;
                ext_rgba[offset..offset + 4].copy_from_slice(&[6, 5, 4, 255]);
            }
        }

        let x0 = (overlay_slot % 8) * cell;
        let y0 = (overlay_slot / 8) * cell;
        for y in y0..y0 + cell {
            for x in x0..x0 + cell {
                let offset = (y * width + x) * 4;
                ext_rgba[offset..offset + 4].copy_from_slice(&[9, 8, 7, 255]);
            }
        }

        let atlas = font::FontAtlas {
            name: "NUMBER".to_string(),
            width: width as u32,
            height: height as u32,
            rgba: ext_rgba,
            chars,
            columns: 8,
            rows: 8,
        };

        let composed = compose_number_atlas_from_original(&original, width, height, &atlas).unwrap();

        assert_eq!(pixel_at(&composed.rgba, width, rx0, ry0), &[6, 5, 4, 255]);
        assert_eq!(pixel_at(&composed.rgba, width, 7 * cell, 4 * cell), &[1, 2, 3, 255]);
        assert_eq!(pixel_at(&composed.rgba, width, x0, y0), &[9, 8, 7, 255]);
        assert_eq!(pixel_at(&composed.rgba, width, x0 + cell, y0), &[1, 2, 3, 255]);
    }
}

/// 빌드 파이프라인 공유 상태 — 텍스처 교체 단계에서 공통으로 사용.
pub(crate) struct BuildPipeline {
    pub(crate) data_tracks: Vec<(u32, DiscImage)>,
    /// 파일명 → 새 데이터 (Phase 6에서 수집, 후처리에서 일괄 ISO 재빌드)
    pub(crate) replacements: HashMap<String, Vec<u8>>,
}

/// FONTNAZO/FONTDRAW 생성 결과.
pub(crate) struct FontNazoResult {
    pub(crate) fontnazo_cnx: Vec<u8>,
    #[allow(dead_code)]
    pub(crate) nazo_encoding: crate::fontnazo::FontNazoEncoding,
    #[allow(dead_code)]
    pub(crate) draw_encoding: crate::fontdraw::FontDrawEncoding,
    pub(crate) fontdraw_cnx: Option<Vec<u8>>,
    #[allow(dead_code)]
    pub(crate) ui_chars: Vec<char>,
    pub(crate) mode_kan_result: Option<(Vec<u8>, u32, u32)>,  // (cnx, lba, size)
}

impl FontNazoResult {
    pub(crate) fn new(
        fontnazo_cnx: Vec<u8>,
        nazo_encoding: crate::fontnazo::FontNazoEncoding,
        draw_encoding: crate::fontdraw::FontDrawEncoding,
        fontdraw_cnx: Option<Vec<u8>>,
        ui_chars: Vec<char>,
        mode_kan_result: Option<(Vec<u8>, u32, u32)>,
    ) -> Self {
        Self {
            fontnazo_cnx,
            nazo_encoding,
            draw_encoding,
            fontdraw_cnx,
            ui_chars,
            mode_kan_result,
        }
    }
}

// ---------------------------------------------------------------------------
// Phase 함수
// ---------------------------------------------------------------------------

/// Phase 6: 폰트 텍스처 교체 (HIRA/KATA/KANJI/NUMBER → 한글 아틀라스).
pub(crate) fn replace_font_textures(
    pipeline: &mut BuildPipeline,
    atlases: &[font::FontAtlas],
    number_atlas: &font::FontAtlas,
    font_entries: &[(String, disc::DirectoryEntry)],
    comparison_dir: &Path,
) -> Result<()> {
    println!("\n폰트 텍스처 교체...");
    anyhow::ensure!(atlases.len() >= 3, "스토리 폰트 아틀라스가 부족합니다: {}", atlases.len());
    for (cnx_name, file_entry) in font_entries {
        let atlas = match cnx_name.as_str() {
            "HIRA.CNX" => &atlases[0],
            "KATA.CNX" => &atlases[1],
            "KANJI.CNX" => &atlases[2],
            "NUMBER.CNX" => number_atlas,
            _ => anyhow::bail!("알 수 없는 폰트 텍스처: {}", cnx_name),
        };

        // JP 텍스처 디코딩 → 비교 PNG
        let track_idx = find_track_for_lba(&pipeline.data_tracks, file_entry.lba)
            .with_context(|| format!("{} 트랙 찾기 실패", cnx_name))?;
        let jp_cnx = pipeline.data_tracks[track_idx].1
            .extract_file(file_entry.lba, file_entry.size)?;
        let jp_decoded = decode_cnx_to_rgba(&jp_cnx, cnx_name).ok();
        let composed_number = if cnx_name == "NUMBER.CNX" {
            let (jp_rgba, jp_w, jp_h) = jp_decoded.as_ref()
                .context("NUMBER.CNX 원본 디코딩 실패")?;
            Some(compose_number_atlas_from_original(
                jp_rgba,
                *jp_w,
                *jp_h,
                number_atlas,
            )?)
        } else {
            None
        };
        let output_atlas = composed_number.as_ref().unwrap_or(atlas);

        let pvr_bytes = if output_atlas.width == output_atlas.height {
            font::atlas_to_pvr_twiddled_bytes(output_atlas)
        } else {
            font::atlas_to_pvr_bytes(output_atlas)
        };
        let cnx_bytes = compression::compress(&pvr_bytes, b"pvr");

        if let Some((jp_rgba, _, _)) = jp_decoded.as_ref() {
            let base_name = cnx_name.trim_end_matches(".CNX");
            let _ = system_texture::save_rgba_comparison_png(
                jp_rgba, &output_atlas.rgba,
                output_atlas.width as usize, output_atlas.height as usize,
                comparison_dir, base_name,
            );
        }

        if let Some(old) = pipeline.replacements.insert(cnx_name.to_string(), cnx_bytes) {
            println!("  [경고] {} 중복 교체 ({} → {} bytes)", cnx_name, old.len(), pipeline.replacements[cnx_name].len());
        }
    }
    Ok(())
}

/// Phase 6b: 오프닝 자막 텍스처 디스크 기록.
pub(crate) fn replace_opening_textures(
    pipeline: &mut BuildPipeline,
    subtitle_baked_files: &[(String, Vec<u8>)],
    opening_entries: &[(String, disc::DirectoryEntry)],
) -> Result<()> {
    if subtitle_baked_files.is_empty() {
        return Ok(());
    }
    println!("\n오프닝 자막 텍스처 디스크 기록...");
    for (cnx_name, cnx_bytes) in subtitle_baked_files {
        if opening_entries.iter().any(|(name, _)| name == cnx_name) {
            if let Some(old) = pipeline.replacements.insert(cnx_name.to_string(), cnx_bytes.clone()) {
                println!("  [경고] {} 중복 교체 ({} → {} bytes)", cnx_name, old.len(), pipeline.replacements[cnx_name].len());
            }
        }
    }
    Ok(())
}

/// Phase 6b2-6b3: FONTNAZO + FONTDRAW + MODE_KAN 한글 텍스처 디스크 교체.
pub(crate) fn replace_fontnazo_textures(
    pipeline: &mut BuildPipeline,
    fnr: &FontNazoResult,
    fontnazo_file_entry: &Option<disc::DirectoryEntry>,
    fontdraw_file_entry: &Option<disc::DirectoryEntry>,
    comparison_dir: &Path,
) -> Result<()> {
    // FONTNAZO.CNX
    if let Some(fe) = fontnazo_file_entry {
        // JP 텍스처 디코딩 → 비교 PNG
        let track_idx = find_track_for_lba(&pipeline.data_tracks, fe.lba)
            .context("FONTNAZO.CNX 트랙 찾기 실패")?;
        let jp_cnx = pipeline.data_tracks[track_idx].1
            .extract_file(fe.lba, fe.size)?;
        if let Ok((jp_rgba, jp_w, jp_h)) = decode_cnx_to_rgba(&jp_cnx, "FONTNAZO.CNX JP")
            && let Ok((ko_rgba, _, _)) = decode_cnx_to_rgba(&fnr.fontnazo_cnx, "FONTNAZO.CNX KO")
        {
            let _ = system_texture::save_rgba_comparison_png(
                &jp_rgba, &ko_rgba, jp_w, jp_h,
                comparison_dir, "FONTNAZO",
            );
        }

        if let Some(old) = pipeline.replacements.insert("FONTNAZO.CNX".to_string(), fnr.fontnazo_cnx.clone()) {
            println!("  [경고] FONTNAZO.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["FONTNAZO.CNX"].len());
        }
        println!("  FONTNAZO.CNX 한글 텍스처 교체 완료");
    }

    // FONTDRAW.CNX
    if let Some(fdraw) = &fnr.fontdraw_cnx
        && let Some(fe) = fontdraw_file_entry {
            // JP FONTDRAW 디코딩 → 비교 PNG (Pal8 → 팔레트 필요)
            let track_idx = find_track_for_lba(&pipeline.data_tracks, fe.lba)
                .context("FONTDRAW.CNX 트랙 찾기 실패")?;
            let jp_cnx = pipeline.data_tracks[track_idx].1
                .extract_file(fe.lba, fe.size)?;
            let jp_dec = compression::decompress(&jp_cnx)
                .context("FONTDRAW.CNX JP CNX 해제 실패")?;
            let _jp_tex = pvr::PvrTexture::parse(&jp_dec)
                .context("FONTDRAW.CNX JP PVR 파싱 실패")?;
            // FONTDRAW 비교 PNG는 생성 시점(아래)에서 fnr.fontdraw_comparison_rgba로 처리
            // (팔레트가 이 시점에서 접근 불가 — 1ST_READ.BIN이 이미 move됨)

            if let Some(old) = pipeline.replacements.insert("FONTDRAW.CNX".to_string(), fdraw.clone()) {
                println!("  [경고] FONTDRAW.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["FONTDRAW.CNX"].len());
            }
            println!("  FONTDRAW.CNX 한글 텍스처 교체 완료");
        }

    // MODE_KAN.CNX 오버플로우 (비교 PNG는 생성 시점에서 이미 출력됨)
    if let Some((ko_cnx, _lba, _size)) = &fnr.mode_kan_result {
        if let Some(old) = pipeline.replacements.insert("MODE_KAN.CNX".to_string(), ko_cnx.clone()) {
            println!("  [경고] MODE_KAN.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["MODE_KAN.CNX"].len());
        }
    }

    Ok(())
}

/// Phase 6c: OPTION 텍스처 한글 베이킹.
pub(crate) fn bake_option_texture_phase(
    pipeline: &mut BuildPipeline,
    config: &BuildConfig,
    font: &fontdue::Font,
    font_json: &crate::font_config::FontConfigJson,
    option_entry: &disc::DirectoryEntry,
) -> Result<()> {
    use crate::font_config::ResolvableFont;
    println!("\nOPTION 텍스처 베이킹...");
    let track_idx = find_track_for_lba(&pipeline.data_tracks, option_entry.lba)
        .context("OPTION.CNX 트랙 찾기 실패")?;
    let jp_cnx = pipeline.data_tracks[track_idx].1
        .extract_file(option_entry.lba, option_entry.size)?;
    // CLI --opt-font → JSON option_title.font → default font
    let opt_font_path = font_json.option_title.resolve_font_with_cli(&config.opt_font, font_json);
    let default_font_path = config.font_path.as_deref().unwrap_or(font_json.default_font());
    let opt_font_owned = if opt_font_path != default_font_path {
        Some(load_font(opt_font_path)?)
    } else {
        None
    };
    let opt_font: &fontdue::Font = opt_font_owned.as_ref().unwrap_or(font);
    let opt_size = config.opt_size.unwrap_or(font_json.option_title.size);
    let ko_cnx = option_title::bake_option_texture(&jp_cnx, opt_font, opt_size)
        .context("OPTION 텍스처 베이킹 실패")?;

    // JP vs KO 비교 PNG
    let comparison_dir = Path::new(&config.output_dir).join("texture_comparison");
    let jp_dec = compression::decompress(&jp_cnx).ok();
    let ko_dec = compression::decompress(&ko_cnx).ok();
    if let (Some(jp_d), Some(ko_d)) = (jp_dec, ko_dec)
        && let (Ok(jp_tex), Ok(ko_tex)) = (pvr::PvrTexture::parse(&jp_d), pvr::PvrTexture::parse(&ko_d))
        && let (Ok(jp_rgba), Ok(ko_rgba)) = (jp_tex.decode_rgba(), ko_tex.decode_rgba())
    {
        let _ = system_texture::save_rgba_comparison_png(
            &jp_rgba, &ko_rgba,
            jp_tex.width as usize, jp_tex.height as usize,
            &comparison_dir, "OPTION",
        );
    }

    if let Some(old) = pipeline.replacements.insert("OPTION.CNX".to_string(), ko_cnx) {
        println!("  [경고] OPTION.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["OPTION.CNX"].len());
    }
    Ok(())
}

/// 텍스처 베이킹 공통 컨텍스트 — pipeline + ISO + 비교 PNG 출력 디렉토리.
pub(crate) struct BakeContext<'a> {
    pub pipeline: &'a mut BuildPipeline,
    pub iso: &'a Iso9660,
    pub main_idx: usize,
    pub comparison_dir: &'a Path,
}

/// Phase 6d: Mode 텍스처 한글 베이킹 (mode01-04_1555, RULEEDIT).
pub(crate) fn bake_mode_textures(
    ctx: &mut BakeContext,
    opt_cfg: &option::OptionPatchConfig,
    mode_font: &fontdue::Font,
    ruleedit_font: &fontdue::Font,
    mode_palette: &pvr::Palette256,
    mode_size: f32,
    font_json: &crate::font_config::FontConfigJson,
) -> Result<()> {
    let pipeline = &mut *ctx.pipeline;
    let iso = ctx.iso;
    let main_idx = ctx.main_idx;
    let comparison_dir = ctx.comparison_dir;
    for (cnx_name, ko_lines) in &opt_cfg.mode_translations {
        let main_disc = &pipeline.data_tracks[main_idx].1;
        if let Some(file_entry) = iso.find_file(main_disc, cnx_name)? {
            let track_idx = find_track_for_lba(&pipeline.data_tracks, file_entry.lba)
                .with_context(|| format!("{} 트랙 찾기 실패", cnx_name))?;
            let jp_cnx = pipeline.data_tracks[track_idx].1
                .extract_file(file_entry.lba, file_entry.size)?;
            let ko_cnx = if cnx_name == "RULEEDIT.CNX" {
                let re = &font_json.ruleedit;
                option::bake_mode_texture_ex(&jp_cnx, ko_lines, ruleedit_font, mode_palette, re.size, re.row_height, re.row_count)
            } else {
                option::bake_mode_texture(&jp_cnx, ko_lines, mode_font, mode_palette, mode_size)
            }.with_context(|| format!("{} 베이킹 실패", cnx_name))?;

            // JP vs KO 비교 PNG
            let jp_dec = compression::decompress(&jp_cnx)
                .with_context(|| format!("{} JP CNX 해제 실패 (비교용)", cnx_name))?;
            let ko_dec = compression::decompress(&ko_cnx)
                .with_context(|| format!("{} KO CNX 해제 실패 (비교용)", cnx_name))?;
            if let (Ok(jp_tex), Ok(ko_tex)) = (pvr::PvrTexture::parse(&jp_dec), pvr::PvrTexture::parse(&ko_dec)) {
                let jp_rgba = jp_tex.decode_rgba_with_palette(mode_palette);
                let ko_rgba = ko_tex.decode_rgba_with_palette(mode_palette);
                if let (Ok(jp_rgba), Ok(ko_rgba)) = (jp_rgba, ko_rgba) {
                    let base_name = cnx_name.trim_end_matches(".CNX");
                    let _ = system_texture::save_rgba_comparison_png(
                        &jp_rgba, &ko_rgba,
                        jp_tex.width as usize, jp_tex.height as usize,
                        comparison_dir, base_name,
                    );
                }
            }

            if let Some(old) = pipeline.replacements.insert(cnx_name.to_string(), ko_cnx) {
                println!("  [경고] {} 중복 교체 ({} → {} bytes)", cnx_name, old.len(), pipeline.replacements[cnx_name].len());
            }
        }
    }
    Ok(())
}

/// Phase 6e: Subtitle 텍스처 한글 베이킹 (OPTION24_1, OPTION24_2).
pub(crate) fn bake_subtitle_textures(
    ctx: &mut BakeContext,
    opt_cfg: &option::OptionPatchConfig,
    font: &fontdue::Font,
    opt24_palette: &pvr::Palette256,
    font_json: &crate::font_config::FontConfigJson,
) -> Result<()> {
    let pipeline = &mut *ctx.pipeline;
    let iso = ctx.iso;
    let main_idx = ctx.main_idx;
    let comparison_dir = ctx.comparison_dir;
    for (cnx_name, strips) in &opt_cfg.subtitle_translations {
        let main_disc = &pipeline.data_tracks[main_idx].1;
        if let Some(file_entry) = iso.find_file(main_disc, cnx_name)? {
            let track_idx = find_track_for_lba(&pipeline.data_tracks, file_entry.lba)
                .with_context(|| format!("{} 트랙 찾기 실패", cnx_name))?;
            let jp_cnx = pipeline.data_tracks[track_idx].1
                .extract_file(file_entry.lba, file_entry.size)?;
            let ko_cnx = option::bake_subtitle_strips(&jp_cnx, strips, font, font_json.option24.size, font_json.option24.outline as i32, opt24_palette)
                .with_context(|| format!("{} 베이킹 실패", cnx_name))?;

            // JP vs KO 비교 PNG
            let jp_dec = compression::decompress(&jp_cnx).ok();
            let ko_dec = compression::decompress(&ko_cnx).ok();
            if let (Some(jd), Some(kd)) = (jp_dec, ko_dec)
                && let (Ok(jt), Ok(kt)) = (pvr::PvrTexture::parse(&jd), pvr::PvrTexture::parse(&kd))
            {
                let jp_rgba = jt.decode_rgba_with_palette(opt24_palette);
                let ko_rgba = kt.decode_rgba_with_palette(opt24_palette);
                if let (Ok(jr), Ok(kr)) = (jp_rgba, ko_rgba) {
                    let base = cnx_name.trim_end_matches(".CNX");
                    let _ = system_texture::save_rgba_comparison_png(
                        &jr, &kr, jt.width as usize, jt.height as usize,
                        comparison_dir, base,
                    );
                }
            }

            if let Some(old) = pipeline.replacements.insert(cnx_name.to_string(), ko_cnx) {
                println!("  [경고] {} 중복 교체 ({} → {} bytes)", cnx_name, old.len(), pipeline.replacements[cnx_name].len());
            }
        }
    }
    Ok(())
}

/// Phase 6f: SP_WIN 스킬 설명 텍스처 한글 베이킹.
pub(crate) fn bake_skill_texture_phase(
    pipeline: &mut BuildPipeline,
    config: &BuildConfig,
    font: &fontdue::Font,
    font_json: &crate::font_config::FontConfigJson,
    iso: &Iso9660,
    main_idx: usize,
) -> Result<()> {
    let skills_path = Path::new(&config.translations_dir).join("skill_descriptions.json");
    if !skills_path.exists() {
        return Ok(());
    }

    let skills_json: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(&skills_path)
            .context("skill_descriptions.json 읽기 실패")?,
    ).context("skill_descriptions.json 파싱 실패")?;

    let skills: Vec<option::SkillEntry> = skills_json["skills"]
        .as_array()
        .context("skills 배열 없음")?
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let color = s["color"]
                .as_array()
                .ok_or_else(|| anyhow::anyhow!("skill[{}]: color 배열 없음", i))?;
            Ok(option::SkillEntry {
                ko: s["ko"]
                    .as_str()
                    .ok_or_else(|| anyhow::anyhow!("skill[{}]: ko 문자열 없음", i))?
                    .to_string(),
                color: (
                    color.first().and_then(|v| v.as_u64())
                        .ok_or_else(|| anyhow::anyhow!("skill[{}]: color[0] 값 없음", i))? as u8,
                    color.get(1).and_then(|v| v.as_u64())
                        .ok_or_else(|| anyhow::anyhow!("skill[{}]: color[1] 값 없음", i))? as u8,
                    color.get(2).and_then(|v| v.as_u64())
                        .ok_or_else(|| anyhow::anyhow!("skill[{}]: color[2] 값 없음", i))? as u8,
                ),
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;

    let main_disc = &pipeline.data_tracks[main_idx].1;
    if let Some(file_entry) = iso.find_file(main_disc, "SP_WIN.CNX")? {
        let track_idx = find_track_for_lba(&pipeline.data_tracks, file_entry.lba)
            .context("SP_WIN.CNX 트랙 찾기 실패")?;
        let jp_cnx = pipeline.data_tracks[track_idx].1
            .extract_file(file_entry.lba, file_entry.size)?;
        let skill_size = font_json.sp_win.size;
        let skill_spacing = font_json.sp_win.spacing;
        let ko_cnx = option::bake_skill_texture(
            &jp_cnx, &skills, font, skill_size, skill_spacing,
        ).context("SP_WIN 스킬 텍스처 베이킹 실패")?;

        if let Some(old) = pipeline.replacements.insert("SP_WIN.CNX".to_string(), ko_cnx) {
            println!("  [경고] SP_WIN.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["SP_WIN.CNX"].len());
        }
    }
    Ok(())
}

/// Phase 6g: NAME.CNX 캐릭터 이름 뱃지 한글 교체.
pub(crate) fn replace_name_badges(
    pipeline: &mut BuildPipeline,
    iso: &Iso9660,
    main_idx: usize,
) -> Result<()> {
    let badges_dir = Path::new("assets/kr_badges_processed");
    if !badges_dir.exists() {
        return Ok(());
    }

    let main_disc = &pipeline.data_tracks[main_idx].1;
    let file_entry = match iso.find_file(main_disc, "NAME.CNX")? {
        Some(e) => e,
        None => return Ok(()),
    };

    let track_idx = find_track_for_lba(&pipeline.data_tracks, file_entry.lba)
        .context("NAME.CNX 트랙 찾기 실패")?;
    let jp_cnx = pipeline.data_tracks[track_idx].1
        .extract_file(file_entry.lba, file_entry.size)?;

    let jp_pvr = compression::decompress(&jp_cnx)
        .context("NAME CNX 해제 실패")?;
    let texture = pvr::PvrTexture::parse(&jp_pvr)
        .context("NAME PVR 파싱 실패")?;
    let w = texture.width as usize;
    let h = texture.height as usize;

    let mut rgba = pvr::decode_argb1555_rect(&jp_pvr, w, h)
        .context("NAME ARGB1555 디코딩 실패")?;

    let cols = 4;
    for i in 0..19 {
        let badge_path = badges_dir.join(format!("{:03}.png", i));
        if !badge_path.exists() { continue; }
        let (badge_rgba, bw, bh) = pvr::load_png_rgba(&badge_path)
            .with_context(|| format!("뱃지 {} 로드 실패", i))?;
        let bw = bw as usize;
        let bh = bh as usize;
        let col = i % cols;
        let row = i / cols;
        let ox = col * 128;
        let oy = row * 48;

        for by in 0..bh.min(48) {
            for bx in 0..bw.min(128) {
                let bi = (by * bw + bx) * 4;
                let si = ((oy + by) * w + (ox + bx)) * 4;
                rgba[si]     = badge_rgba[bi];
                rgba[si + 1] = badge_rgba[bi + 1];
                rgba[si + 2] = badge_rgba[bi + 2];
                rgba[si + 3] = badge_rgba[bi + 3];
            }
        }
    }

    let pvr_bytes = pvr::encode_pvr_argb1555_rect(&rgba, w, h);
    let ko_cnx = compression::compress(&pvr_bytes, b"bin");

    if let Some(old) = pipeline.replacements.insert("NAME.CNX".to_string(), ko_cnx) {
        println!("  [경고] NAME.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["NAME.CNX"].len());
    }
    Ok(())
}

/// Phase 6h: 시스템 UI 텍스처 한글 베이킹 (SYS01, SYS02, CALEE, RENSA_BIG, etc.).
pub(crate) fn bake_system_textures(
    pipeline: &mut BuildPipeline,
    config: &BuildConfig,
    default_font: &fontdue::Font,
    font_json: &crate::font_config::FontConfigJson,
    iso: &Iso9660,
    main_idx: usize,
    font_cache: &mut FontCache,
) -> Result<()> {
    let sys_tex_path = Path::new(&config.translations_dir).join("system_textures.json");
    if !sys_tex_path.exists() {
        return Ok(());
    }

    let sys_json = system_texture::load_translations(Path::new(&config.translations_dir))
        .context("시스템 텍스처 번역 로드 실패")?;

    // (CNX 이름, bake 함수, font_config 섹션 이름)
    type BakeFn = fn(&[u8], &fontdue::Font, &serde_json::Value, &crate::font_config::FontConfigJson) -> Result<system_texture::BakeResult>;
    let sys_files: &[(&str, BakeFn, &str)] = &[
        ("SYS01_1555.CNX", system_texture::bake_sys01, "sys01"),
        ("SYS02_1555.CNX", system_texture::bake_sys02, "sys02"),
        ("CALEE.CNX", system_texture::bake_calee, "calee"),
        ("RENSA_BIG1555.CNX", system_texture::bake_rensa_big, "rensa_big"),
        ("CONTINUE.CNX", system_texture::bake_continue, "continue_texture"),
        ("SP_WIN_4444.CNX", system_texture::bake_sp_win_4444, "sp_win"),
        ("RULE1.CNX", system_texture::bake_rule1, "rule"),
        ("RULE2.CNX", system_texture::bake_rule2, "rule"),
        ("RULE3.CNX", system_texture::bake_rule3, "rule"),
        ("RULE4.CNX", system_texture::bake_rule4, "rule"),
        ("RULE5.CNX", system_texture::bake_rule5, "rule"),
        ("RULE6.CNX", system_texture::bake_rule6, "rule"),
    ];

    let comparison_dir = Path::new(&config.output_dir).join("texture_comparison");
    let default_font_path = config.font_path.as_deref().unwrap_or(font_json.default_font());

    // 먼저 파일 엔트리 수집 (불변 참조 해제 후 가변 참조 사용)
    let sys_entries: Vec<_> = {
        let main_disc = &pipeline.data_tracks[main_idx].1;
        sys_files.iter()
            .filter_map(|&(name, _, _)| {
                iso.find_file(main_disc, name).ok().flatten()
                    .map(|e| (name, e.lba, e.size))
            })
            .collect()
    };

    for (cnx_name, lba, size) in &sys_entries {
        let (bake_fn, section) = sys_files.iter()
            .find(|&&(n, _, _)| n == *cnx_name)
            .map(|&(_, f, s)| (f, s))
            .expect("sys_files에서 cnx_name 매칭 실패");

        // 섹션별 폰트 해결
        let font: &fontdue::Font = font_cache.resolve_section_font(
            font_json, section, default_font_path, default_font,
        )?;

        let track_idx = find_track_for_lba(&pipeline.data_tracks, *lba)
            .with_context(|| format!("{} 트랙 찾기 실패", cnx_name))?;
        let jp_cnx = pipeline.data_tracks[track_idx].1
            .extract_file(*lba, *size)?;
        let result = bake_fn(&jp_cnx, font, &sys_json, font_json)
            .with_context(|| format!("{} 텍스처 베이킹 실패", cnx_name))?;

        let base_name = cnx_name.trim_end_matches(".CNX");
        system_texture::save_comparison_png(&result, &comparison_dir, base_name)
            .with_context(|| format!("{} 비교 PNG 생성 실패", cnx_name))?;

        if let Some(old) = pipeline.replacements.insert(cnx_name.to_string(), result.cnx) {
            let name: &str = cnx_name;
            println!("  [경고] {} 중복 교체 ({} → {} bytes)", name, old.len(), pipeline.replacements[name].len());
        }
        println!("  {} 한글 텍스처 교체 완료", cnx_name);
    }
    // HYAKU 4종 (동일 레이아웃, label만 다름)
    for hyaku_name in &["HYAKU_16A.CNX", "HYAKU_24A.CNX", "HYAKU_32A.CNX", "HYAKU_64A.CNX"] {
        let hyaku_entry = {
            let main_disc = &pipeline.data_tracks[main_idx].1;
            iso.find_file(main_disc, hyaku_name)?
                .map(|e| (e.lba, e.size))
        };
        if let Some((lba, size)) = hyaku_entry {
            let track_idx = find_track_for_lba(&pipeline.data_tracks, lba)
                .with_context(|| format!("{} 트랙 찾기 실패", hyaku_name))?;
            let jp_cnx = pipeline.data_tracks[track_idx].1.extract_file(lba, size)?;
            let label = hyaku_name.trim_end_matches(".CNX");
            let hyaku_font_ref = font_cache.resolve_section_font(
                font_json, "hyaku", default_font_path, default_font,
            )?;
            let result = system_texture::bake_hyaku(&jp_cnx, hyaku_font_ref, &sys_json, label, font_json)
                .with_context(|| format!("{} 텍스처 베이킹 실패", hyaku_name))?;
            system_texture::save_comparison_png(&result, &comparison_dir, label)?;
            if let Some(old) = pipeline.replacements.insert(hyaku_name.to_string(), result.cnx) {
                let name: &str = hyaku_name;
                println!("  [경고] {} 중복 교체 ({} → {} bytes)", name, old.len(), pipeline.replacements[name].len());
            }
            println!("  {} 한글 텍스처 교체 완료", hyaku_name);
        }
    }
    // HYKU_B (百人戦 결과 "最大連鎖" 라벨)
    {
        let hyku_b_entry = {
            let main_disc = &pipeline.data_tracks[main_idx].1;
            iso.find_file(main_disc, "HYKU_B.CNX")?
                .map(|e| (e.lba, e.size))
        };
        if let Some((lba, size)) = hyku_b_entry {
            let track_idx = find_track_for_lba(&pipeline.data_tracks, lba)
                .with_context(|| "HYKU_B 트랙 찾기 실패")?;
            let jp_cnx = pipeline.data_tracks[track_idx].1.extract_file(lba, size)?;
            let hykub_font_ref = font_cache.resolve_section_font(
                font_json, "hyku_b", default_font_path, default_font,
            )?;
            let result = system_texture::bake_hyku_b(&jp_cnx, hykub_font_ref, &sys_json, font_json)
                .with_context(|| "HYKU_B 텍스처 베이킹 실패")?;
            system_texture::save_comparison_png(&result, &comparison_dir, "HYKU_B")?;
            if let Some(old) = pipeline.replacements.insert("HYKU_B.CNX".to_string(), result.cnx) {
                println!("  [경고] HYKU_B.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["HYKU_B.CNX"].len());
            }
            println!("  HYKU_B.CNX 한글 텍스처 교체 완료");
        }
    }

    println!("  비교 PNG → {}", comparison_dir.display());

    // SPECIAL_FIGURE.CNX
    let sp_fig_entry = {
        let main_disc = &pipeline.data_tracks[main_idx].1;
        iso.find_file(main_disc, "SPECIAL_FIGURE.CNX")?
            .map(|e| (e.lba, e.size))
    };
    if let Some((lba, size)) = sp_fig_entry {
        let ko_png_path = Path::new(&config.translations_dir)
            .parent().unwrap_or(Path::new("."))
            .join("kr_special_figures/SPECIAL_FIGURE_KO.png");
        if ko_png_path.exists() {
            let track_idx = find_track_for_lba(&pipeline.data_tracks, lba)
                .context("SPECIAL_FIGURE.CNX 트랙 찾기 실패")?;
            let jp_cnx = pipeline.data_tracks[track_idx].1.extract_file(lba, size)?;
            let result = system_texture::bake_special_figure(&jp_cnx, &ko_png_path)
                .context("SPECIAL_FIGURE 텍스처 베이킹 실패")?;
            system_texture::save_comparison_png(&result, &comparison_dir, "SPECIAL_FIGURE")?;
            if let Some(old) = pipeline.replacements.insert("SPECIAL_FIGURE.CNX".to_string(), result.cnx) {
                println!("  [경고] SPECIAL_FIGURE.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["SPECIAL_FIGURE.CNX"].len());
            }
            println!("  SPECIAL_FIGURE.CNX 한글 텍스처 교체 완료");
        } else {
            println!("  SPECIAL_FIGURE: KO PNG 없음, 건너뜀 ({})", ko_png_path.display());
        }
    }

    // FONT_1P2P_B.CNX
    let font1p2p_entry = {
        let main_disc = &pipeline.data_tracks[main_idx].1;
        iso.find_file(main_disc, "FONT_1P2P_B.CNX")?
            .map(|e| (e.lba, e.size))
    };
    if let Some((lba, size)) = font1p2p_entry {
        let track_idx = find_track_for_lba(&pipeline.data_tracks, lba)
            .context("FONT_1P2P_B.CNX 트랙 찾기 실패")?;
        let jp_cnx = pipeline.data_tracks[track_idx].1.extract_file(lba, size)?;
        let f1p2p_font_ref = font_cache.resolve_section_font(
            font_json, "font_1p2p_b", default_font_path, default_font,
        )?;
        let result = system_texture::bake_font_1p2p_b(&jp_cnx, f1p2p_font_ref, font_json)
            .context("FONT_1P2P_B 텍스처 베이킹 실패")?;
        system_texture::save_comparison_png(&result, &comparison_dir, "FONT_1P2P_B")?;
        if let Some(old) = pipeline.replacements.insert("FONT_1P2P_B.CNX".to_string(), result.cnx) {
            println!("  [경고] FONT_1P2P_B.CNX 중복 교체 ({} → {} bytes)", old.len(), pipeline.replacements["FONT_1P2P_B.CNX"].len());
        }
        println!("  FONT_1P2P_B.CNX 한글 텍스처 교체 완료");
    }

    Ok(())
}
