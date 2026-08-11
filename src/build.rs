//! 한글 패치 ROM 빌드 파이프라인.
//!
//! 원본 GDI를 복사하고 1ST_READ.BIN의 스토리 텍스트와
//! HIRA/KATA/KANJI 폰트 텍스처를 한글로 교체한다.
//!
//! ## 스토리 relocation
//!
//! 원본 스토리 영역은 3단계 포인터 구조:
//!
//! 1. Master Table (0x12F770, 28개 u32 RAM 포인터) → 에피소드별 서브테이블
//! 2. Sub-tables (NULL 종료 u32 배열) → 개별 씬 포인터
//! 3. Scenes (대화 스트림) → F00B 블록들 + 제어코드
//!
//! 대화 데이터와 서브테이블이 인터리브드 배치되어 있으며,
//! relocation 시 전체를 순차적으로 재배치하고 모든 포인터를 갱신한다.

use std::path::Path;

use anyhow::{Context, Result};

use crate::compression;
use crate::disc::{self, DiscImage, Iso9660};
use crate::font::{self, FontConfig};
use crate::opening;
use crate::option;
use crate::option_title;
use crate::patch;
use crate::pvr;
use crate::subtitle;
use crate::fontnazo;
use crate::fontdraw;
use crate::ui_text;
use crate::system_texture;
use crate::bonus_label;
use crate::story::{self, STORY_START, STORY_REGION_SIZE};
use crate::routing::{
    ROUTING_EXTENDED_COUNT, ROUTING_ENTRY_SIZE, DATA_BLOCK_SIZE,
    RELOCATED_ROUTING_OFFSET, write_routing_table,
};
use crate::disc_util::{find_track_for_lba, load_font, regenerate_edc_ecc, save_output};
use crate::texture_pipeline::{
    BuildPipeline, BakeContext, FontNazoResult,
    replace_font_textures, replace_opening_textures, replace_fontnazo_textures,
    bake_option_texture_phase, bake_mode_textures,
    bake_subtitle_textures, bake_skill_texture_phase, replace_name_badges,
    bake_system_textures,
};

/// 빌드 설정. `None` = font_config.json에서 읽음. `Some` = CLI override.
pub struct BuildConfig {
    pub gdi_path: String,
    pub output_dir: String,
    pub translations_dir: String,
    pub stories: Vec<u32>,
    // CLI override (None이면 font_config.json 값 사용)
    pub font_path: Option<String>,
    pub font_size: Option<f32>,
    pub glyph_outline: Option<u32>,
    pub sub_font: Option<String>,
    pub sub_size: Option<f32>,
    pub sub_outline: Option<u32>,
    pub sub_spacing: Option<f32>,
    pub opt_font: Option<String>,
    pub opt_size: Option<f32>,
    pub mode_size: Option<f32>,
    // ablation
    pub skip_patches: Vec<String>,
    pub font_config_path: String,
}

impl BuildConfig {
    fn skip(&self, name: &str) -> bool {
        let skipped = self.skip_patches.iter().any(|s| s == name);
        if skipped { println!("  ⊘ ABLATION: {} 건너뜀", name); }
        skipped
    }
}

/// 폰트 캐시 — 같은 경로의 폰트를 중복 로드하지 않는다.
pub(crate) struct FontCache {
    cache: std::collections::HashMap<String, fontdue::Font>,
}

impl FontCache {
    pub(crate) fn new() -> Self {
        Self { cache: std::collections::HashMap::new() }
    }

    /// 캐시에 없으면 로드. default 경로와 동일하면 아무것도 하지 않는다.
    pub(crate) fn ensure_loaded(&mut self, path: &str, default_path: &str) -> Result<()> {
        if path != default_path && !self.cache.contains_key(path) {
            let f = load_font(path)?;
            self.cache.insert(path.to_string(), f);
        }
        Ok(())
    }

    /// `path`가 `default_path`와 같으면 `default_font`를 반환.
    /// 다르면 캐시에서 반환. `ensure_loaded`를 먼저 호출할 것.
    pub(crate) fn get_or_default<'a>(
        &'a self,
        path: &str,
        default_path: &str,
        default_font: &'a fontdue::Font,
    ) -> &'a fontdue::Font {
        if path == default_path {
            default_font
        } else {
            self.cache.get(path).expect("ensure_loaded 호출 누락")
        }
    }

    /// 섹션 이름으로 폰트를 해결 — font_json에서 경로를 찾고 캐시에서 반환.
    pub(crate) fn resolve_section_font<'a>(
        &'a mut self,
        font_json: &crate::font_config::FontConfigJson,
        section: &str,
        default_path: &str,
        default_font: &'a fontdue::Font,
    ) -> Result<&'a fontdue::Font> {
        let section_font_path = font_json.resolve_section_font(section);
        if let Some(ref path) = section_font_path {
            if path.as_str() != default_path {
                self.ensure_loaded(path, default_path)?;
                Ok(self.cache.get(path.as_str()).expect("ensure_loaded 호출 누락"))
            } else {
                Ok(default_font)
            }
        } else {
            Ok(default_font)
        }
    }
}

/// run_texture_pipeline에 전달할 에셋 번들.
struct TexturePipelineAssets<'a> {
    fontnazo_result: &'a Option<FontNazoResult>,
    fontnazo_file_entry: &'a Option<disc::DirectoryEntry>,
    fontdraw_file_entry: &'a Option<disc::DirectoryEntry>,
    option_entry: &'a Option<disc::DirectoryEntry>,
    option_config: &'a Option<option::OptionPatchConfig>,
    atlases: &'a [font::FontAtlas],
    number_atlas: &'a font::FontAtlas,
    font_entries: &'a [(String, disc::DirectoryEntry)],
    subtitle_baked_files: &'a [(String, Vec<u8>)],
    opening_entries: &'a [(String, disc::DirectoryEntry)],
}

/// 한글 패치 ROM 빌드.
pub fn build(config: &BuildConfig) -> Result<()> {
    // 1. 번역 로드
    println!("=== 한글 패치 ROM 빌드 ===\n");
    let entries = story::load_translations(&config.translations_dir, &config.stories)?;
    println!("번역 엔트리: {}개 로드", entries.len());

    if entries.is_empty() {
        anyhow::bail!("번역 엔트리가 없습니다");
    }

    // 2. 렌더링 대상 문자 수집
    let chars = story::collect_chars_from_entries(&entries);
    println!("렌더링 대상 문자: {}자", chars.len());

    // 폰트 설정 JSON 로드
    let font_json = if std::path::Path::new(&config.font_config_path).exists() {
        crate::font_config::FontConfigJson::load(&config.font_config_path)?
    } else {
        crate::font_config::FontConfigJson::default()
    };

    // 텍스처 비교 PNG 출력 디렉토리 (1회 계산)
    let comparison_dir = Path::new(&config.output_dir).join("texture_comparison");

    // 3. 폰트 로드 (CLI override → JSON → default)
    use crate::font_config::ResolvableFont;

    // default 폰트 (대부분의 텍스처 베이킹에서 사용)
    let default_font_path = config.font_path.as_deref()
        .unwrap_or(font_json.default_font());
    let font = load_font(default_font_path)?;

    // 폰트 캐시 — 같은 경로의 폰트를 중복 로드 방지
    let mut font_cache = FontCache::new();

    // story_glyphs 폰트 (별도 지정 가능)
    let story_font_path = font_json.story_glyphs.resolve_font_with_cli(&config.font_path, &font_json);
    font_cache.ensure_loaded(story_font_path, default_font_path)?;
    let story_font = font_cache.get_or_default(story_font_path, default_font_path, &font);
    let font_config = FontConfig {
        font_size: config.font_size.unwrap_or(font_json.story_glyphs.size),
        outline_px: config.glyph_outline.unwrap_or(font_json.story_glyphs.outline),
        cell_size: 32,
        alpha_threshold: font_json.story_glyphs.threshold,
    };
    let (atlases, number_atlas, mapping) = font::generate_atlases(story_font, &chars, &font_config)
        .context("아틀라스 생성 실패")?;
    println!("  매핑: {}개 문자", mapping.char_to_index.len());

    // 4. GDI 로드 + 데이터 트랙 로드
    let gdi = disc::parse_gdi(&config.gdi_path)?;

    // 모든 데이터 트랙 (type=4) 로드
    let mut data_tracks: Vec<(u32, DiscImage)> = Vec::new();
    for track in &gdi.tracks {
        if track.track_type == 4 {
            let mut disc = DiscImage::from_bin_file(Path::new(&track.filename))
                .with_context(|| format!("트랙 {} 로드 실패", track.number))?;
            disc.set_lba_offset(track.lba_start as usize);
            data_tracks.push((track.lba_start, disc));
        }
    }

    // ISO9660 파싱 (메인 데이터 트랙)
    let main_track = gdi.main_data_track()
        .context("메인 데이터 트랙을 찾을 수 없습니다")?;
    let main_lba = main_track.lba_start;
    let main_idx = data_tracks.iter().position(|(lba, _)| *lba == main_lba)
        .context("메인 데이터 트랙 인덱스를 찾을 수 없습니다")?;

    // ISO 파일 정보를 먼저 수집 (immutable borrow 범위 제한)
    let iso;
    let first_read_entry;
    let font_entries; // (cnx_name, DirectoryEntry)
    let opening_entries; // (cnx_name, DirectoryEntry)
    let option_entry; // OPTION.CNX
    let fontnazo_file_entry; // FONTNAZO.CNX
    let fontdraw_file_entry; // FONTDRAW.CNX
    {
        let main_disc = &data_tracks[main_idx].1;
        iso = Iso9660::parse(main_disc)?;

        first_read_entry = iso.find_file(main_disc, "1ST_READ.BIN")?
            .context("1ST_READ.BIN을 찾을 수 없습니다")?;

        let font_names = ["HIRA", "KATA", "KANJI", "NUMBER"];
        let mut fe = Vec::new();
        for name in &font_names {
            let cnx_name = format!("{}.CNX", name);
            let entry = iso.find_file(main_disc, &cnx_name)?
                .with_context(|| format!("{} 를 찾을 수 없습니다", cnx_name))?;
            fe.push((cnx_name, entry));
        }
        font_entries = fe;

        // 오프닝 텍스처 엔트리 (존재하는 것만 수집)
        let mut oe = Vec::new();
        for name in opening::OPENING_TEXTURES {
            let cnx_name = format!("{}.CNX", name);
            if let Some(entry) = iso.find_file(main_disc, &cnx_name)? {
                oe.push((cnx_name, entry));
            }
        }
        opening_entries = oe;

        // OPTION.CNX 엔트리 (존재하면 수집)
        option_entry = iso.find_file(main_disc, "OPTION.CNX")?;

        // FONTNAZO.CNX / FONTDRAW.CNX 엔트리
        fontnazo_file_entry = iso.find_file(main_disc, "FONTNAZO.CNX")?;
        fontdraw_file_entry = iso.find_file(main_disc, "FONTDRAW.CNX")?;
    }

    // 5. 1ST_READ.BIN 스토리 relocation 패치
    println!("\n1ST_READ.BIN 스토리 relocation...");
    let first_read_track_idx = find_track_for_lba(&data_tracks, first_read_entry.lba)
        .context("1ST_READ.BIN이 위치한 트랙을 찾을 수 없습니다")?;

    let first_read_data = data_tracks[first_read_track_idx].1
        .extract_file(first_read_entry.lba, first_read_entry.size)?;
    // TrackedBinary로 래핑 — 패치 영역 충돌 감지
    let mut tracked = crate::tracked::binary::TrackedBinary::new(
        "1ST_READ.BIN", first_read_data,
    );

    // 스토리 relocation 영역 등록
    tracked.register_region(STORY_START, STORY_REGION_SIZE, "story_relocation");
    let (patched_count, skipped_count) = story::relocate_story(tracked.as_mut_slice(), &entries, &mapping)?;
    println!("  패치: {}개, 건너뜀: {}개", patched_count, skipped_count);

    // 5b. 라우팅 테이블 확장 (스토리 데이터가 이미 이동된 후 실행)
    if !config.skip("routing") {
        println!("\n라우팅 테이블 확장...");
        {
            let routing_total = ROUTING_EXTENDED_COUNT * ROUTING_ENTRY_SIZE + DATA_BLOCK_SIZE;
            tracked.register_region(RELOCATED_ROUTING_OFFSET, routing_total, "routing_table");
        }
        write_routing_table(tracked.as_mut_slice())?;
    }

    // 5c. 1ST_READ.BIN 바이너리 패치 (데이터 블록 포인터, 선택적 KANJI2 등록)
    if !config.skip("binary") {
        if std::env::var_os("ENABLE_KANJI2_REGISTER").is_some() {
            tracked.register_region(patch::KANJI2_HOOK_OFFSET, patch::KANJI2_HOOK_SIZE, "patch_kanji2_hook");
            tracked.register_region(patch::KANJI2_HOOK_LITERAL_OFFSET, 4, "patch_kanji2_hook_literal");
            tracked.register_region(patch::KANJI2_CAVE_OFFSET, patch::KANJI2_CAVE_SIZE, "patch_kanji2_cave");
        }
        tracked.register_region(patch::DATA_BLOCK_PTR_LITERAL, 4, "patch_data_block_ptr");
        patch::apply_binary_patches(tracked.as_mut_slice())?;
    }


    // 5d. 오프닝 자막 베이킹 (원본 디스크에서 UV rect 수집 — 바이너리 패치 전)
    let subs_path = Path::new(&config.translations_dir).join("opening_subtitles.json");
    let mut subtitle_rects: Vec<(String, opening::BakeResult)> = Vec::new();
    let mut subtitle_baked_files: Vec<(String, Vec<u8>)> = Vec::new();
    if subs_path.exists() && !opening_entries.is_empty() {
        let subtitles = opening::load_subtitles(&subs_path)?;
        println!("\n오프닝 자막 베이킹...");
        let sub_config = opening::SubtitleConfig {
            font_size: config.sub_size.unwrap_or(font_json.subtitle.size),
            outline_px: config.sub_outline.unwrap_or(font_json.subtitle.outline),
            spacing: config.sub_spacing.unwrap_or(font_json.subtitle.spacing),
            ..opening::SubtitleConfig::default()
        };
        // CLI --sub-font → JSON subtitle.font → default font
        let sub_font_path = font_json.subtitle.resolve_font_with_cli(&config.sub_font, &font_json);
        font_cache.ensure_loaded(sub_font_path, default_font_path)?;
        let sub_font: &fontdue::Font = font_cache.get_or_default(sub_font_path, default_font_path, &font);
        for (cnx_name, file_entry) in &opening_entries {
            let scene_key = cnx_name.trim_end_matches(".CNX");
            if let Some(text) = subtitles.get(scene_key) {
                let track_idx = find_track_for_lba(&data_tracks, file_entry.lba)
                    .with_context(|| format!("{} 트랙 찾기 실패", cnx_name))?;
                let jp_cnx = data_tracks[track_idx].1
                    .extract_file(file_entry.lba, file_entry.size)?;
                let mut result = opening::bake_subtitle(&jp_cnx, text, sub_font, &sub_config)
                    .with_context(|| format!("{} 자막 베이킹 실패", cnx_name))?;

                println!("  {} — 자막 베이킹 완료 ({}×{}, {}개 strip)",
                    cnx_name, result.texture_width, result.texture_height, result.strips.len());
                for (si, s) in result.strips.iter().enumerate() {
                    println!("    strip[{}]: Y={}..{}", si, s.y, s.y + s.h);
                }

                // JP vs KO 비교 PNG 생성
                let jp_dec = compression::decompress(&jp_cnx)
                    .with_context(|| format!("{} JP CNX 해제 실패 (비교용)", cnx_name))?;
                let jp_tex = pvr::PvrTexture::parse(&jp_dec)
                    .with_context(|| format!("{} JP PVR 파싱 실패 (비교용)", cnx_name))?;
                if let Ok(jp_rgba) = jp_tex.decode_rgba() {
                    let ko_dec = compression::decompress(&result.cnx_bytes)
                        .with_context(|| format!("{} KO CNX 해제 실패 (비교용)", cnx_name))?;
                    let ko_tex = pvr::PvrTexture::parse(&ko_dec)
                        .with_context(|| format!("{} KO PVR 파싱 실패 (비교용)", cnx_name))?;
                    if let Ok(ko_rgba) = ko_tex.decode_rgba() {
                        let _ = system_texture::save_rgba_comparison_png(
                            &jp_rgba, &ko_rgba,
                            jp_tex.width as usize, jp_tex.height as usize,
                            &comparison_dir, scene_key,
                        );
                    }
                }

                let cnx_for_disc = std::mem::take(&mut result.cnx_bytes);
                subtitle_baked_files.push((cnx_name.to_string(), cnx_for_disc));
                subtitle_rects.push((scene_key.to_lowercase(), result));
            }
        }
    }

    // 5e. 오프닝 자막 엔티티 시스템 패치 (UV rect 포함 단일 패스)
    let subtitle_output = if !config.skip("subtitle") {
        Some(subtitle::build_subtitle_system(tracked.as_mut_slice(), &subtitle_rects)
            .context("오프닝 자막 시스템 빌드 실패")?)
    } else {
        None
    };
    // 자막 코드 케이브 + 외부 패치 영역 등록
    {
        use subtitle::constants::*;
        tracked.register_region(CODE_CAVE_FILE, CODE_CAVE_SIZE, "subtitle_code_cave");
        tracked.register_region(PROLOGUE_FILE, PROLOGUE_KO.len(), "subtitle_prologue");
        tracked.register_region(COUNTER_INC_PATCH_1_FILE, 2, "subtitle_counter_inc_1");
        tracked.register_region(COUNTER_INC_PATCH_2_FILE, 2, "subtitle_counter_inc_2");
        tracked.register_region(TRAMPOLINE_FILE, TRAMPOLINE_NOP_SIZE, "subtitle_trampoline");
        tracked.register_region(FILE_TABLE_PTR_FILE, 4, "subtitle_file_table_ptr");
    }
    if let Some(ref sub_out) = subtitle_output {
        sub_out.apply(tracked.as_mut_slice())
            .context("오프닝 자막 바이너리 패치 실패")?;
    }

    // 5f. OPTION 타이틀 바이너리 패치 (tile_ptr 리다이렉트 + desc + UV + 좌표)
    if !config.skip("option_title") {
        {
            let engine_size = option_title::ENGINE_FILE_END - option_title::ENGINE_FILE_START;
            tracked.register_region(option_title::ENGINE_FILE_START, engine_size, "option_title_engine");
            tracked.register_region(option_title::KO_CAVE, option_title::KO_CAVE_TOTAL_SIZE, "option_title_ko_cave");
            tracked.register_region(option_title::UV_ARRAY, 42 * option_title::UV_ENTRY, "option_title_uv");
        }
        option_title::apply_title_patches(tracked.as_mut_slice())
            .context("OPTION 타이틀 바이너리 패치 실패")?;
        option_title::verify_title_patches(tracked.as_mut_slice())
            .context("OPTION 타이틀 패치 검증 실패")?;
    }

    // 5g. 보너스 라벨 패치 (FONT_1P2P_B 셀 슬롯 재설계)
    if !config.skip("bonus") {
        bonus_label::apply_bonus_label_patches(tracked.as_mut_slice())
            .context("보너스 라벨 패치 실패")?;
        bonus_label::verify_bonus_label_patches(tracked.as_mut_slice())
            .context("보너스 라벨 패치 검증 실패")?;
    }

    // 5f-1.5. CONTINUE sprite 확장 (62→78, KO outer segment용)
    if !config.skip("option_segments") {
        tracked.register_region(option::EXPANDED_UV_OFF, option::KO_SPRITE_COUNT * 16, "expanded_uv");
        tracked.register_region(option::EXPANDED_ATTR_OFF, option::KO_SPRITE_COUNT * 4, "expanded_attr");
        tracked.register_region(option::EXPANDED_DESC_OFF, option::KO_EXTRA_SPRITES * 24, "expanded_descs");
        tracked.register_region(option::CONTINUE_DEF_OFF + 16, 12, "continue_def_patch");
        option::expand_continue_sprites(tracked.as_mut_slice())
            .context("CONTINUE sprite 확장 실패")?;
    }

    // 5f-2. OPTION Outer Segments 데이터 패치 (시스템 2)
    if !config.skip("option_segments") {
        {
            tracked.register_region(option::BOUNDARY_OFF, 28, "option_boundary");
            tracked.register_region(option::COMPOSITION_OFF, 37 * 8, "option_composition");
            tracked.register_region(0x120360, 38 * 4, "option_tile_ptr");
        }
        let skip_tile_ptr = config.skip("tile_ptr");
        option::apply_outer_segment_patch(tracked.as_mut_slice(), skip_tile_ptr)
            .context("OPTION Outer Segments 패치 실패")?;
    }

    // 5g. UI 텍스트 한글화 (FONTNAZO + 변환기 + 렌더러 패치)
    let ui_text_path = Path::new(&config.translations_dir).join("ui_text.json");
    let fontnazo_result = if ui_text_path.exists() && !config.skip("ui_text") {
        println!("\nUI 텍스트 한글화...");
        let ui_json: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&ui_text_path)
                .context("ui_text.json 읽기 실패")?
        ).context("ui_text.json 파싱 실패")?;

        // NAME 문자열 JSON 로드 (한글 수집 + 이후 인코딩에 사용)
        let name_strings_path = Path::new(&config.translations_dir).join("name_strings.json");
        let name_strings_json: Option<serde_json::Value> = if name_strings_path.exists() {
            Some(serde_json::from_str(
                &std::fs::read_to_string(&name_strings_path)
                    .context("name_strings.json 읽기 실패")?
            ).context("name_strings.json 파싱 실패")?)
        } else {
            None
        };

        // KO 텍스트에서 고유 한글 음절 수집 (ui_text + name_strings 통합)
        let mut ui_chars: Vec<char> = Vec::new();
        let mut char_set = std::collections::HashSet::new();
        // ui_text.json
        if let Some(strings) = ui_json["strings"].as_array() {
            for s in strings {
                if let Some(ko) = s["ko"].as_str() {
                    for ch in ko.chars() {
                        if ('\u{AC00}'..='\u{D7A3}').contains(&ch) && char_set.insert(ch) {
                            ui_chars.push(ch);
                        }
                    }
                }
            }
        }
        // name_strings.json
        if let Some(ref nj) = name_strings_json
            && let Some(strings) = nj["strings"].as_array()
        {
            for s in strings {
                if let Some(ko) = s["ko"].as_str() {
                    for ch in ko.chars() {
                        if ('\u{AC00}'..='\u{D7A3}').contains(&ch) && char_set.insert(ch) {
                            ui_chars.push(ch);
                        }
                    }
                }
            }
        }
        // nazo_puyo_text.json KO 한글 수집
        let nazo_chars = crate::nazo_text::collect_ko_chars(Path::new(&config.translations_dir))?;
        for &ch in &nazo_chars {
            if char_set.insert(ch) {
                ui_chars.push(ch);
            }
        }
        let nazo_char_set: std::collections::HashSet<char> = nazo_chars.into_iter().collect();
        // ★ 퍼즐 텍스트 문자를 FONTNAZO 슬롯(0-205)에 우선 배치.
        // 퍼즐 텍스트는 u8 셀 인덱스만 사용 가능 → MODE_KAN(256+) 불가.
        // sort 시 퍼즐 문자를 앞에, 나머지를 뒤에 배치.
        ui_chars.sort_by(|a, b| {
            let a_nazo = nazo_char_set.contains(a);
            let b_nazo = nazo_char_set.contains(b);
            match (a_nazo, b_nazo) {
                (true, false) => std::cmp::Ordering::Less,
                (false, true) => std::cmp::Ordering::Greater,
                _ => a.cmp(b),
            }
        });
        println!("  고유 한글 음절: {}자 (퍼즐 우선 {}자)", ui_chars.len(), nazo_char_set.len());

        // UI 글리프 폰트 (FONTNAZO/FONTDRAW/MODE_KAN)
        let ui_font_path = font_json.ui_glyphs.resolve_font(&font_json);
        font_cache.ensure_loaded(ui_font_path, default_font_path)?;
        let ui_font: &fontdue::Font = font_cache.get_or_default(ui_font_path, default_font_path, &font);
        let ui_glyph_size = font_json.ui_glyphs.size;

        // FONTNAZO 텍스처 생성
        let jp_fontnazo_dec = {
            let fontnazo_entry = fontnazo_file_entry.as_ref()
                .context("FONTNAZO.CNX 디스크 엔트리 없음")?;
            let track_idx = find_track_for_lba(&data_tracks, fontnazo_entry.lba)
                .context("FONTNAZO.CNX 트랙 찾기 실패")?;
            let cnx = data_tracks[track_idx].1
                .extract_file(fontnazo_entry.lba, fontnazo_entry.size)?;
            compression::decompress(&cnx).context("FONTNAZO.CNX 해제 실패")?
        };
        let (fontnazo_cnx, nazo_encoding) = fontnazo::generate_fontnazo(
            ui_font, &ui_chars, &jp_fontnazo_dec, ui_glyph_size,
        ).context("FONTNAZO 한글 텍스처 생성 실패")?;
        println!("  FONTNAZO 텍스처 생성 완료 ({} bytes, {}자 배치)", fontnazo_cnx.len(), nazo_encoding.hangul_capacity);

        // FONTDRAW 생성 (FONTNAZO와 독립적 인코딩) — MODE_KAN 오버플로우 전에 생성
        let (fontdraw_cnx, mut draw_encoding) = if let Some(ref fe) = fontdraw_file_entry {
            let palette = pvr::decode_palette(tracked.as_mut_slice())
                .context("FONTDRAW 팔레트 디코딩 실패")?;
            let fd_track = find_track_for_lba(&data_tracks, fe.lba)
                .context("FONTDRAW.CNX 트랙 찾기 실패")?;
            let jp_fd_cnx = data_tracks[fd_track].1
                .extract_file(fe.lba, fe.size)?;
            let jp_fd_dec = compression::decompress(&jp_fd_cnx)
                .context("JP FONTDRAW CNX 해제 실패")?;
            let (fdraw, enc) = fontdraw::generate_fontdraw(
                ui_font, &ui_chars, &jp_fd_dec, ui_glyph_size, &palette,
            ).context("FONTDRAW 한글 텍스처 생성 실패")?;
            println!("  FONTDRAW 텍스처 생성 완료 ({} bytes, {}자 배치)", fdraw.len(), enc.hangul_capacity);

            // FONTDRAW 비교 PNG
            let jp_tex = pvr::PvrTexture::parse(&jp_fd_dec)
                .context("FONTDRAW JP PVR 파싱 (비교용)")?;
            if let Ok(jp_rgba) = jp_tex.decode_rgba_with_palette(&palette) {
                let ko_dec = compression::decompress(&fdraw)
                    .context("FONTDRAW KO CNX 해제 (비교용)")?;
                let ko_tex = pvr::PvrTexture::parse(&ko_dec)
                    .context("FONTDRAW KO PVR 파싱 (비교용)")?;
                if let Ok(ko_rgba) = ko_tex.decode_rgba_with_palette(&palette) {
                    let _ = system_texture::save_rgba_comparison_png(
                        &jp_rgba, &ko_rgba,
                        jp_tex.width as usize, jp_tex.height as usize,
                        &comparison_dir, "FONTDRAW",
                    );
                }
            }

            (Some(fdraw), enc)
        } else {
            // FONTDRAW 없으면 FONTNAZO 기반 폴백 인코딩 (rows 0-9만)
            let mut fallback = crate::fontdraw::FontDrawEncoding {
                char_to_slot: std::collections::HashMap::new(),
                hangul_capacity: nazo_encoding.hangul_capacity,
            };
            // FONTNAZO 인코딩에서 rows 0-9(slot < 160)만 복사
            for (&ch, &slot) in &nazo_encoding.char_to_slot {
                if slot < 160 {
                    fallback.char_to_slot.insert(ch, slot);
                }
            }
            (None, fallback)
        };

        // MODE_KAN 오버플로우 — FONTDRAW 인코딩 테이블 갱신
        let mode_kan_overflow_cnx = if draw_encoding.hangul_capacity < ui_chars.len() {
            let main_disc = &data_tracks[main_idx].1;
            if let Some(file_entry) = iso.find_file(main_disc, "MODE_KAN.CNX")? {
                let track_idx = find_track_for_lba(&data_tracks, file_entry.lba)
                    .context("MODE_KAN.CNX 트랙 찾기 실패")?;
                let jp_cnx = data_tracks[track_idx].1
                    .extract_file(file_entry.lba, file_entry.size)?;
                let palette = pvr::decode_palette(tracked.as_mut_slice())
                    .context("MODE_KAN 팔레트 디코딩 실패")?;
                let ko_cnx = fontdraw::generate_mode_kan_with_overflow(
                    ui_font, &ui_chars, &mut draw_encoding, &jp_cnx, &palette, ui_glyph_size,
                ).context("MODE_KAN 오버플로우 한글 텍스처 생성 실패")?;

                // MODE_KAN 비교 PNG (팔레트 접근 가능한 이 시점에서 생성)
                let jp_tex = pvr::PvrTexture::parse(
                    &compression::decompress(&jp_cnx).context("MODE_KAN JP CNX 해제 (비교용)")?
                ).context("MODE_KAN JP PVR 파싱 (비교용)")?;
                if let Ok(jp_rgba) = jp_tex.decode_rgba_with_palette(&palette) {
                    let ko_dec = compression::decompress(&ko_cnx)
                        .context("MODE_KAN KO CNX 해제 (비교용)")?;
                    let ko_tex = pvr::PvrTexture::parse(&ko_dec)
                        .context("MODE_KAN KO PVR 파싱 (비교용)")?;
                    if let Ok(ko_rgba) = ko_tex.decode_rgba_with_palette(&palette) {
                        let _ = system_texture::save_rgba_comparison_png(
                            &jp_rgba, &ko_rgba,
                            jp_tex.width as usize, jp_tex.height as usize,
                            &comparison_dir, "MODE_KAN",
                        );
                    }
                }

                Some((ko_cnx, file_entry.lba, file_entry.size))
            } else {
                None
            }
        } else {
            None
        };

        // UI 텍스트 인코딩 (FONTDRAW + MODE_KAN 인코딩 테이블 통합 후)
        if let Some(strings) = ui_json["strings"].as_array() {
            let mut encoded_texts = Vec::new();
            for s in strings {
                let ko = s["ko"].as_str().unwrap_or("");
                let offset_str = s["offset"].as_str().unwrap_or("0x000000");
                let offset = usize::from_str_radix(offset_str.trim_start_matches("0x"), 16)
                    .unwrap_or(0);
                if offset > 0 && !ko.is_empty() {
                    let encoded = ui_text::encode_ko_string(ko, &draw_encoding)
                        .with_context(|| format!("UI 텍스트 인코딩 실패: {}", s["id"]))?;
                    encoded_texts.push((offset, encoded));
                }
            }
            println!("  UI 텍스트 {}개 인코딩 완료", encoded_texts.len());

            // UI 텍스트 패치 영역 등록
            tracked.register_region(
                ui_text::SPACE_HANDLER_FILE, ui_text::SPACE_HANDLER_SIZE,
                "ui_text_space_handler",
            );
            // 컨버터+R5 케이브: R5_CAVE는 컨버터 함수 내 dead code 영역이므로 하나로 등록
            tracked.register_region(
                ui_text::CONVERTER_FUNC_FILE, ui_text::CONVERTER_FUNC_SIZE,
                "ui_text_converter_and_r5_cave",
            );
            tracked.register_region(ui_text::R5_STORE_FILE, 2, "ui_text_r5_store");
            tracked.register_region(
                ui_text::ESCAPE_CHECK_FILE, ui_text::ESCAPE_CHECK_SIZE,
                "ui_text_escape_check",
            );
            tracked.register_region(
                ui_text::CODE_CAVE_FILE, ui_text::CODE_CAVE_SIZE,
                "ui_text_code_cave",
            );
            tracked.register_region(
                ui_text::UI_TEXT_FILE, ui_text::UI_TEXT_END - ui_text::UI_TEXT_FILE,
                "ui_text_data",
            );
            // NAME 문자열 영역 (0x1227D0~0x1228DD)
            tracked.register_region(0x1227D0, 0x1228DE - 0x1227D0, "name_strings");

            // 컨버터 패치 (sub_8C0E3D80 — 2바이트 JP 호환 KO 변환기)
            ui_text::apply_converter_patch(tracked.as_mut_slice())
                .context("KO 변환기 패치 실패")?;

            // 1바이트 공백 코드 케이브 (렌더러 0x3E60 + 0x3EA8)
            ui_text::apply_space_patch(tracked.as_mut_slice())
                .context("1바이트 공백 패치 실패")?;

            // UI 텍스트 데이터 덮어쓰기
            ui_text::write_ui_texts(tracked.as_mut_slice(), &encoded_texts)
                .context("UI 텍스트 기록 실패")?;

            // 버튼설정 데이터 패치 (SJIS ◀ＡＢＹ▶ → KO MODE_KAN)
            ui_text::patch_button_labels(tracked.as_mut_slice())
                .context("버튼설정 데이터 패치 실패")?;

            println!("  변환기 + 공백 + 텍스트 + 버튼 패치 적용 완료");

            // NAME 문자열 패치 (캐릭터 이름 + 버튼 설정, 0x1227xx~0x1228xx)
            if let Some(ref nj) = name_strings_json
                && let Some(strings) = nj["strings"].as_array()
            {
                let mut name_count = 0;
                for s in strings {
                    let ko = s["ko"].as_str().unwrap_or("");
                    let offset_str = s["offset"].as_str().unwrap_or("0x000000");
                    let offset = usize::from_str_radix(offset_str.trim_start_matches("0x"), 16)
                        .unwrap_or(0);
                    if offset > 0 && !ko.is_empty() {
                        // ROM에서 null까지의 길이 측정
                        let bin = tracked.as_mut_slice();
                        let mut end = offset;
                        while end < bin.len() && bin[end] != 0 { end += 1; }
                        let slot_len = end - offset + 1; // null 포함

                        let encoded = ui_text::encode_ko_string(ko, &draw_encoding)
                            .with_context(|| format!("NAME 문자열 인코딩 실패: {}", ko))?;

                        if encoded.len() <= slot_len {
                            bin[offset..offset + encoded.len()].copy_from_slice(&encoded);
                            // 나머지를 0으로 패딩
                            for b in bin[(offset + encoded.len())..(offset + slot_len)].iter_mut() {
                                *b = 0;
                            }
                            name_count += 1;
                        } else {
                            println!("  ⚠ NAME 문자열 오버플로우: 0x{:06X} ({}B > {}B)", offset, encoded.len(), slot_len);
                        }
                    }
                }
                if name_count > 0 {
                    println!("  NAME 문자열 {}개 패치 완료", name_count);
                }
            }
        }

        // 5h. 퍼즐 텍스트(なぞぷよ) 한글 패치
        if !config.skip("nazo_text") {
            crate::nazo_text::apply_nazo_hook(
                tracked.as_mut_slice(),
                &nazo_encoding,
                Path::new(&config.translations_dir),
            ).context("퍼즐 텍스트 훅 패치 실패")?;
        }

        Some(FontNazoResult::new(
            fontnazo_cnx,
            nazo_encoding,
            draw_encoding,
            fontdraw_cnx,
            ui_chars,
            mode_kan_overflow_cnx,
        ))
    } else {
        None
    };

    // OPTION config 로드 (mode/subtitle 베이킹에 사용)
    let option_config = {
        let cfg = option::load_option_config(Path::new(&config.translations_dir))?;
        if !cfg.texture_chars.is_empty() {
            println!("\nOPTION 설정 로드...");
            println!("  고유 한글 음절: {}자", cfg.texture_chars.len());
            Some(cfg)
        } else {
            None
        }
    };

    // 패치 영역 충돌 검사
    tracked.check().map_err(|e| anyhow::anyhow!("바이너리 영역 충돌: {}", e))?;

    // 1ST_READ.BIN → replacements에 수집 (디스크 기록은 rebuild_iso에서 일괄)
    let patched_bin = tracked.into_inner();
    let mut replacements = std::collections::HashMap::new();
    replacements.insert("1ST_READ.BIN".to_string(), patched_bin);

    // Phase 6: 텍스처 교체 파이프라인
    // BuildPipeline 구조체로 공유 가변 상태 관리
    let mut pipeline = BuildPipeline {
        data_tracks,
        replacements,
    };

    let assets = TexturePipelineAssets {
        fontnazo_result: &fontnazo_result,
        fontnazo_file_entry: &fontnazo_file_entry,
        fontdraw_file_entry: &fontdraw_file_entry,
        option_entry: &option_entry,
        option_config: &option_config,
        atlases: &atlases,
        number_atlas: &number_atlas,
        font_entries: &font_entries,
        subtitle_baked_files: &subtitle_baked_files,
        opening_entries: &opening_entries,
    };

    run_texture_pipeline(
        &mut pipeline,
        config,
        &font,
        &font_json,
        &iso,
        main_idx,
        &mut font_cache,
        default_font_path,
        &assets,
        &comparison_dir,
    )?;

    // 7. ISO 전체 재빌드 (replacements → 연속 배치 + 디렉토리 재생성)
    // ABLATION: ABLATION_TEXTURES 환경변수로 교체 대상 필터링 가능
    //   예: ABLATION_TEXTURES="HIRA.CNX,KATA.CNX" cargo run -- build ...
    if let Ok(filter) = std::env::var("ABLATION_TEXTURES") {
        let allowed: Vec<&str> = filter.split(',').collect();
        let before = pipeline.replacements.len();
        pipeline.replacements.retain(|k, _| {
            k == "1ST_READ.BIN" || allowed.iter().any(|a| k == *a)
        });
        println!("  ABLATION: {} → {} 파일 (허용: {:?})", before, pipeline.replacements.len(), allowed);
    }
    println!("\nISO 재빌드 ({} 파일 교체)...", pipeline.replacements.len());
    crate::disc_util::rebuild_iso(
        &mut pipeline.data_tracks,
        &iso,
        main_idx,
        &pipeline.replacements,
    )?;

    // 7b. EDC/ECC 재생성
    regenerate_edc_ecc(&mut pipeline.data_tracks)?;

    // 8. 출력 저장
    save_output(&pipeline.data_tracks, &gdi, &config.output_dir)?;

    Ok(())
}


// ---------------------------------------------------------------------------
// build() 서브함수 — 텍스처 교체 파이프라인
// ---------------------------------------------------------------------------

/// Phase 6: 폰트/자막/OPTION/Mode/시스템 텍스처 교체 + 베이킹.
#[allow(clippy::too_many_arguments)]
fn run_texture_pipeline(
    pipeline: &mut BuildPipeline,
    config: &BuildConfig,
    font: &fontdue::Font,
    font_json: &crate::font_config::FontConfigJson,
    iso: &Iso9660,
    main_idx: usize,
    font_cache: &mut FontCache,
    default_font_path: &str,
    assets: &TexturePipelineAssets<'_>,
    comparison_dir: &Path,
) -> Result<()> {
    use crate::font_config::ResolvableFont;

    // 6. 폰트 텍스처 교체 (HIRA/KATA/KANJI/NUMBER)
    replace_font_textures(
        pipeline,
        assets.atlases,
        assets.number_atlas,
        assets.font_entries,
        comparison_dir,
    )?;

    // 6b. 오프닝 자막 텍스처 디스크 기록
    replace_opening_textures(pipeline, assets.subtitle_baked_files, assets.opening_entries)?;

    // 6b2-6b3. FONTNAZO + FONTDRAW + MODE_KAN 텍스처 교체
    if let Some(fnr) = assets.fontnazo_result {
        replace_fontnazo_textures(pipeline, fnr, assets.fontnazo_file_entry, assets.fontdraw_file_entry, comparison_dir)?;
    }

    // 6c. OPTION 텍스처 한글 베이킹
    if let Some(opt_entry) = assets.option_entry {
        bake_option_texture_phase(pipeline, config, font, font_json, opt_entry)?;
    }

    // 텍스처 인코딩용 팔레트 (중앙 관리, pvr.rs)
    let mode_palette = pvr::mode_encode_palette();       // MODE01-04: 인덱스 48-53
    let opt24_palette = pvr::option24_encode_palette();   // OPTION24: 인덱스 54-72

    // 6d. Mode 텍스처 한글 베이킹 (mode01-04_1555)
    if let Some(opt_cfg) = assets.option_config {
        let mode_size = config.mode_size.unwrap_or(font_json.mode_texture.size);
        let mode_font_path = font_json.mode_texture.resolve_font_with_cli(&None, font_json);
        let re_font_path = font_json.ruleedit.resolve_font_with_cli(&None, font_json);
        font_cache.ensure_loaded(mode_font_path, default_font_path)?;
        font_cache.ensure_loaded(re_font_path, default_font_path)?;
        let mode_font: &fontdue::Font = font_cache.get_or_default(mode_font_path, default_font_path, font);
        let ruleedit_font: &fontdue::Font = font_cache.get_or_default(re_font_path, default_font_path, font);
        {
            let mut ctx = BakeContext { pipeline, iso, main_idx, comparison_dir };
            bake_mode_textures(&mut ctx, opt_cfg, mode_font, ruleedit_font, &mode_palette, mode_size, font_json)?;
        }
    }

    // 6e. Subtitle 텍스처 한글 베이킹 (OPTION24_1, OPTION24_2)
    if let Some(opt_cfg) = assets.option_config {
        let opt24_font_path = font_json.option24.resolve_font_with_cli(&None, font_json);
        font_cache.ensure_loaded(opt24_font_path, default_font_path)?;
        let opt24_font: &fontdue::Font = font_cache.get_or_default(opt24_font_path, default_font_path, font);
        {
            let mut ctx = BakeContext { pipeline, iso, main_idx, comparison_dir };
            bake_subtitle_textures(&mut ctx, opt_cfg, opt24_font, &opt24_palette, font_json)?;
        }
    }

    // 6f. SP_WIN 스킬 설명 텍스처 한글 베이킹
    let sp_win_font_path = font_json.sp_win.resolve_font(font_json);
    font_cache.ensure_loaded(sp_win_font_path, default_font_path)?;
    let sp_win_font = font_cache.get_or_default(sp_win_font_path, default_font_path, font);
    bake_skill_texture_phase(pipeline, config, sp_win_font, font_json, iso, main_idx)?;

    // 6g. NAME.CNX 캐릭터 이름 뱃지 한글 교체
    replace_name_badges(pipeline, iso, main_idx)?;

    // 6h. 시스템 UI 텍스처 한글 베이킹
    bake_system_textures(pipeline, config, font, font_json, iso, main_idx, font_cache)?;

    Ok(())
}

// ---------------------------------------------------------------------------
// 드라이런 — 글리프 배치 미리보기
// ---------------------------------------------------------------------------

/// 번역 파일만 읽어 글리프 배치를 미리 보여준다 (ROM 빌드 없음).
pub fn dry_run(config: &BuildConfig) -> Result<()> {
    println!("=== 글리프 배치 드라이런 ===\n");

    let entries = story::load_translations(&config.translations_dir, &config.stories)?;
    println!("번역 엔트리: {}개 로드", entries.len());

    let chars = story::collect_chars_from_entries(&entries);
    let total_chars = chars.len();
    let total_capacity = font::TOTAL_KO_CAPACITY;
    let assigned = total_chars.min(total_capacity);
    let overflow = total_chars.saturating_sub(total_capacity);

    println!("고유 문자: {}자 / 가용 슬롯: {} (HIRA {} + KATA {} + KANJI {} + ext {})",
        total_chars, total_capacity,
        font::BANK_SIZES[0], font::BANK_SIZES[1], font::BANK_SIZES[2],
        font::HIRA_EXT_SLOTS + font::KATA_EXT_SLOTS + font::NUMBER_EXT_SLOTS);

    if overflow > 0 {
        println!("⚠️  슬롯 초과: {}자 (빈도 하위 문자가 잘림)", overflow);
    } else {
        println!("✓ 전체 수용 가능 (여유: {}슬롯)", total_capacity - total_chars);
    }

    // 빈도 맵 재구성 (display용)
    let mut freq: std::collections::HashMap<char, usize> = std::collections::HashMap::new();
    for entry in &entries {
        let mut it = entry.ko.chars().peekable();
        while let Some(ch) = it.next() {
            match ch {
                '{' => { for c in it.by_ref() { if c == '}' { break; } } }
                '%' => { it.next(); }
                '\\' => { it.next(); }
                ' ' | '\t' | '\n' | '\r' => {}
                _ => {
                    if !font::is_number_or_special(ch) {
                        *freq.entry(ch).or_insert(0) += 1;
                    }
                }
            }
        }
    }

    // 뱅크별 배치 출력
    println!("\n--- 뱅크 배치 ---");
    let bank_names = ["HIRA", "KATA", "KANJI"];
    let original_cap: usize = font::BANK_SIZES.iter().sum();
    let mut global_idx = 0usize;
    for (bank_idx, &bank_size) in font::BANK_SIZES.iter().enumerate() {
        let bank_start = global_idx;
        let bank_end = (global_idx + bank_size).min(assigned);
        let bank_used = bank_end - bank_start;
        let tex_h = font::BANK_TEXTURES[bank_idx].1;
        println!("\n[{}] 512×{}, {}슬롯 사용 / {}슬롯 가용",
            bank_names[bank_idx], tex_h, bank_used, bank_size);

        let cols = 16usize;
        for row in 0..(bank_size / cols) {
            let row_start = global_idx + row * cols;
            if row_start >= assigned { break; }

            let mut line = format!("  행{:2} |", row);
            #[allow(clippy::needless_range_loop)]
            for i in row_start..row_start + cols {
                if i < assigned {
                    let ch = chars[i];
                    let f = freq.get(&ch).copied().unwrap_or(0);
                    line.push_str(&format!(" {}({:3})", ch, f));
                } else {
                    line.push_str("  ---  ");
                }
            }
            println!("{}", line);
        }
        global_idx = bank_start + bank_size;
    }

    // HIRA ext
    let hira_ext_start = global_idx;
    let hira_ext_end = (global_idx + font::HIRA_EXT_SLOTS).min(assigned);
    let hira_ext_used = hira_ext_end - hira_ext_start;
    if hira_ext_used > 0 {
        println!("\n[HIRA ext] rows 5-7, {}슬롯 사용 / {}슬롯 가용 (인덱스 {}+)",
            hira_ext_used, font::HIRA_EXT_SLOTS, font::HIRA_EXT_BASE);
    }
    global_idx += font::HIRA_EXT_SLOTS;

    // KATA ext
    let kata_ext_start = global_idx;
    let kata_ext_end = (global_idx + font::KATA_EXT_SLOTS).min(assigned);
    let kata_ext_used = kata_ext_end - kata_ext_start;
    if kata_ext_used > 0 {
        println!("\n[KATA ext] rows 5-7, {}슬롯 사용 / {}슬롯 가용 (인덱스 {}+)",
            kata_ext_used, font::KATA_EXT_SLOTS, font::KATA_EXT_BASE);
    }
    global_idx += font::KATA_EXT_SLOTS;

    // NUMBER ext
    let number_ext_start = global_idx;
    let number_ext_end = (global_idx + font::NUMBER_EXT_SLOTS).min(assigned);
    let number_ext_used = number_ext_end - number_ext_start;
    if number_ext_used > 0 {
        println!("\n[NUMBER ext] selected slots, {}슬롯 사용 / {}슬롯 가용 (인덱스 {}+)",
            number_ext_used, font::NUMBER_EXT_SLOTS, font::NUMBER_EXT_BASE);
    }

    // 잘린 문자 출력
    if overflow > 0 {
        println!("\n--- 슬롯 초과로 잘린 문자 ({}) ---", overflow);
        for ch in &chars[assigned..] {
            let f = freq.get(ch).copied().unwrap_or(0);
            print!(" {}({})", ch, f);
        }
        println!();
    }

    // 특정 문자 검색 도우미
    println!("\n--- 주요 문자 위치 ---");
    let search_chars = ['성', '이', '가', '는', '을', '를', '에', '의', '다', '하'];
    for &sch in &search_chars {
        if let Some(pos) = chars.iter().position(|&c| c == sch) {
            let (bank_name, glyph_idx) = if pos < font::BANK_SIZES[0] {
                ("HIRA", pos as u16)
            } else if pos < font::BANK_SIZES[0] + font::BANK_SIZES[1] {
                ("KATA", font::BANK_OFFSETS[1] + (pos - font::BANK_SIZES[0]) as u16)
            } else if pos < original_cap {
                ("KANJI", font::BANK_OFFSETS[2] + (pos - font::BANK_SIZES[0] - font::BANK_SIZES[1]) as u16)
            } else if pos < original_cap + font::HIRA_EXT_SLOTS {
                ("HIRA ext", font::HIRA_EXT_BASE + (pos - original_cap) as u16)
            } else if pos < original_cap + font::HIRA_EXT_SLOTS + font::KATA_EXT_SLOTS {
                ("KATA ext", font::KATA_EXT_BASE + (pos - original_cap - font::HIRA_EXT_SLOTS) as u16)
            } else {
                ("NUMBER ext", font::NUMBER_EXT_BASE + (pos - original_cap - font::HIRA_EXT_SLOTS - font::KATA_EXT_SLOTS) as u16)
            };
            let f = freq.get(&sch).copied().unwrap_or(0);
            println!("  '{}': 전체#{}, {} 글리프 0x{:04X}, 빈도 {}",
                sch, pos, bank_name, glyph_idx, f);
        } else {
            println!("  '{}': 미배치 (번역에 미사용 또는 슬롯 초과)", sch);
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "build_tests.rs"]
mod tests;
