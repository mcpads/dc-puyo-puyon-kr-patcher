use super::*;

// ── 헬퍼 ──

fn translations_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/translations")
}

fn font_path() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/NexonLv2Gothic.ttf")
}

fn make_test_pvr_pal8(w: u16, h: u16) -> Vec<u8> {
    let pixel_count = w as usize * h as usize;
    let data_size = pixel_count; // 8bpp = 1 byte per pixel
    let pvrt_total = 8 + data_size;
    let mut buf = Vec::with_capacity(16 + data_size);
    buf.extend_from_slice(b"PVRT");
    buf.extend_from_slice(&(pvrt_total as u32).to_le_bytes());
    buf.push(0x00); // pixel_format: ARGB1555 (palette format)
    buf.push(0x07); // Pal8bppTwiddled
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&w.to_le_bytes());
    buf.extend_from_slice(&h.to_le_bytes());
    buf.extend_from_slice(&vec![0u8; data_size]);
    buf
}

fn make_test_palette() -> pvr::Palette256 {
    pvr::mode_encode_palette()
}

fn make_test_config() -> OptionPatchConfig {
    OptionPatchConfig {
        inner_descs: vec![
            InnerDescEntry { slot: 0, ch: Some('혼') },
            InnerDescEntry { slot: 1, ch: Some('자') },
            InnerDescEntry { slot: 2, ch: Some('서') },
            InnerDescEntry { slot: 3, ch: None }, // 공백 (draw=0)
            InnerDescEntry { slot: 4, ch: Some('뿌') },
            InnerDescEntry { slot: 5, ch: Some('요') },
            InnerDescEntry { slot: 6, ch: Some('둘') },
            InnerDescEntry { slot: 7, ch: Some('이') },
        ],
        title_sequences: vec![
            ("combined".to_string(), vec![0, 1, 2, 3, 4, 4, 5, 6, 7]),
        ],
        texture_chars: vec!['혼', '자', '서', '뿌', '요', '둘', '이'],
        mode_translations: vec![],
        subtitle_translations: vec![],
        segments: vec![],
    }
}

// ── 단위 테스트 ──

#[test]
fn test_is_hangul() {
    assert!(is_hangul('가'));
    assert!(is_hangul('힣'));
    assert!(is_hangul('ㄱ'));
    assert!(!is_hangul('A'));
    assert!(!is_hangul('あ'));
}

#[test]
fn test_clear_green_area_preserves_purple() {
    let w = 512usize;
    let h = 256usize;
    let mut rgba = vec![0xAAu8; w * h * 4];

    let purple_n = 288 * 4; // row 0, X=288
    let purple_o = (48 * w + 336) * 4;

    clear_green_area(&mut rgba, w);

    assert_eq!(rgba[purple_n], 0xAA, "Row 0 X=288 purple 파괴됨");
    assert_eq!(rgba[purple_o], 0xAA, "Row 1 X=336 purple 파괴됨");

    let green_00 = 0; // row 0, col 0
    assert_eq!(rgba[green_00], 0, "Row 0 col 0 미클리어");
    let green_14 = 48 * w * 4; // row 48, col 0
    assert_eq!(rgba[green_14], 0, "Row 1 col 0 미클리어");
}

// ── Config 로딩 테스트 ──

#[test]
#[ignore] // 번역 파일 필요: cargo test -- --ignored
fn test_load_option_config() {
    let dir = translations_dir();
    let config = load_option_config(&dir).unwrap();

    assert_eq!(config.inner_descs.len(), 8, "inner descs 8개여야 함");
    assert_eq!(config.inner_descs[3].ch, None, "desc[3]은 None이어야 함 (padding)");
    assert_eq!(config.inner_descs[4].ch, Some('뿌'), "desc[4]은 '뿌'여야 함 (사이클링)");
    assert_eq!(config.inner_descs[5].ch, Some('요'), "desc[5]은 '요'여야 함 (사이클링)");
    assert_eq!(config.title_sequences.len(), 1, "title_sequences 1개 (combined)");

    let pos_ppu = config.texture_chars.iter().position(|&c| c == '뿌');
    let pos_yo = config.texture_chars.iter().position(|&c| c == '요');
    assert!(pos_ppu.is_some() && pos_yo.is_some());

    assert!(!config.mode_translations.is_empty());
    assert!(!config.subtitle_translations.is_empty());
}

#[test]
#[ignore] // 번역 파일 필요: cargo test -- --ignored
fn test_collect_chars_preserves_segment_order() {
    let dir = translations_dir();
    let config = load_option_config(&dir).unwrap();
    let chars = &config.texture_chars;

    // inner sprites가 먼저 → '혼'이 첫 번째
    assert_eq!(chars[0], '혼', "첫 문자가 '혼'이어야 함 (inner sprites 등장순)");

    let pos_teo = chars.iter().position(|&c| c == '터');
    let pos_e = chars.iter().position(|&c| c == '에');
    assert!(pos_teo.is_some() && pos_e.is_some());
    assert!(
        pos_teo.unwrap() < pos_e.unwrap(),
        "'터'(seg0)가 '에'(seg2)보다 먼저 나와야 함: {} vs {}",
        pos_teo.unwrap(),
        pos_e.unwrap()
    );
}

#[test]
#[ignore] // 번역 파일 필요: cargo test -- --ignored
fn test_collect_chars() {
    let dir = translations_dir();
    let config = load_option_config(&dir).unwrap();
    let chars = &config.texture_chars;
    assert!(!chars.is_empty(), "한글 음절이 수집되어야 함");
    assert!(chars.contains(&'뿌'), "'뿌' 가 포함되어야 함");
    assert!(chars.contains(&'요'), "'요' 가 포함되어야 함");
}

// ── Inner title 패치 테스트 ──

#[test]
fn test_patch_inner_title_desc() {
    let buf_end = INNER_X_TABLE_OFFSET + 14 * 4 + 100;
    let mut bin = vec![0u8; buf_end];

    let config = make_test_config();
    let tile_map = build_tile_map(&config);

    patch_inner_title(&mut bin, &config, &tile_map);

    // desc[0-2, 4-7] sprite_index 확인 (desc[3]은 패딩)
    let expected_sprites: [(usize, char); 7] = [
        (0, '혼'), (1, '자'), (2, '서'),
        (4, '뿌'), (5, '요'), (6, '둘'), (7, '이'),
    ];
    for (slot, ch) in &expected_sprites {
        let off = DESC_OFFSET + slot * DESC_SIZE + 4;
        let sprite = u32::from_le_bytes(bin[off..off + 4].try_into().unwrap());
        let expected = tile_map.char_to_sprite[ch];
        assert_eq!(sprite, expected, "desc[{}] sprite '{}' mismatch", slot, ch);
    }

    // desc[3] draw_flag = 0 (패딩)
    let off3_draw = DESC_OFFSET + 3 * DESC_SIZE + 8;
    let draw = u32::from_le_bytes(bin[off3_draw..off3_draw + 4].try_into().unwrap());
    assert_eq!(draw, 0, "desc[3] should be inactive (padding)");

    // title_desc_ptr 검증: combined [0,1,2,3,4,4,5,6,7]
    let ptr0_off = TITLE_DESC_PTR_OFFSET;
    let ptr0 = u32::from_le_bytes(bin[ptr0_off..ptr0_off + 4].try_into().unwrap());
    let expected_desc0_ram = RAM_BASE + DESC_OFFSET as u32;
    assert_eq!(ptr0, expected_desc0_ram, "ptr[0] → desc[0]");

    // ptr[5] → desc[4] (뿌 재사용)
    let ptr5_off = TITLE_DESC_PTR_OFFSET + 5 * 4;
    let ptr5 = u32::from_le_bytes(bin[ptr5_off..ptr5_off + 4].try_into().unwrap());
    let expected_desc4_ram = RAM_BASE + DESC_OFFSET as u32 + 4 * DESC_SIZE as u32;
    assert_eq!(ptr5, expected_desc4_ram, "ptr[5] → desc[4] (뿌 재사용)");

    // ptr[8] → desc[7] (이, 모드1)
    let ptr8_off = TITLE_DESC_PTR_OFFSET + 8 * 4;
    let ptr8 = u32::from_le_bytes(bin[ptr8_off..ptr8_off + 4].try_into().unwrap());
    let expected_desc7_ram = RAM_BASE + DESC_OFFSET as u32 + 7 * DESC_SIZE as u32;
    assert_eq!(ptr8, expected_desc7_ram, "ptr[8] → desc[7] (이, 모드1)");
}

/// desc[4,5] 사이클링이 "뿌요뿌요"를 정확히 생성하는지 검증.
#[test]
#[ignore] // 번역 파일 필요: cargo test -- --ignored
fn test_inner_desc_cycling_correctness() {
    let dir = translations_dir();
    let config = load_option_config(&dir).unwrap();
    let tile_map = build_tile_map(&config);

    let desc4_ch = config.inner_descs[4].ch.unwrap();
    assert_eq!(desc4_ch, '뿌');
    let sprite4 = tile_map.char_to_sprite[&desc4_ch];

    let desc5_ch = config.inner_descs[5].ch.unwrap();
    assert_eq!(desc5_ch, '요');
    let sprite5 = tile_map.char_to_sprite[&desc5_ch];

    let cycle = [sprite4, sprite5, sprite4, sprite5];
    let cycle_chars: Vec<char> = cycle
        .iter()
        .map(|s| {
            tile_map
                .char_to_sprite
                .iter()
                .find(|&(_, &v)| v == *s)
                .map(|(&c, _)| c)
                .unwrap()
        })
        .collect();
    assert_eq!(
        cycle_chars,
        vec!['뿌', '요', '뿌', '요'],
        "desc[4,5] 사이클링이 뿌요뿌요를 생성해야 함"
    );
}

// ── 용량/안전 테스트 ──

#[test]
#[ignore] // 번역 파일 필요: cargo test -- --ignored
fn test_ko_outer_tiles_within_capacity() {
    let dir = translations_dir();

    let content = std::fs::read_to_string(dir.join("option_menu.json")).unwrap();
    let json: serde_json::Value = serde_json::from_str(&content).unwrap();
    let segs = json.get("segments").unwrap().as_array().unwrap();
    let total: usize = segs
        .iter()
        .filter(|s| !s.get("desc_only").and_then(|v| v.as_bool()).unwrap_or(false))
        .map(|s| s.get("ko").and_then(|v| v.as_str()).unwrap_or("").chars().count())
        .sum();
    assert!(total <= MAX_TILES, "outer 타일 수 {} > MAX_TILES {}", total, MAX_TILES);
}

// ── 텍스처 베이킹 테스트 ──

#[test]
#[ignore] // 폰트 파일 필요: cargo test -- --ignored
fn test_bake_mode_texture_returns_valid_cnx() {
    let font_data = std::fs::read(font_path()).unwrap();
    let font = fontdue::Font::from_bytes(font_data.as_slice(), fontdue::FontSettings::default())
        .expect("폰트 로드 실패");
    let palette = make_test_palette();

    let pvr = make_test_pvr_pal8(256, 256);
    let cnx = crate::compression::compress(&pvr, b"bin");

    let lines = vec![
        "혼자서 뿌요뿌요".to_string(),
        "둘이서 뿌요뿌요".to_string(),
        "무한 뿌요".to_string(),
    ];
    let result = bake_mode_texture(&cnx, &lines, &font, &palette, 22.0);
    assert!(result.is_ok(), "bake_mode_texture 실패: {:?}", result.err());
    let out = result.unwrap();
    assert!(out.starts_with(b"CNX"), "출력이 CNX 시그니처로 시작해야 함");
}

#[test]
#[ignore] // 폰트 파일 필요: cargo test -- --ignored
fn test_bake_subtitle_strips_returns_valid_cnx() {
    let font_data = std::fs::read(font_path()).unwrap();
    let font = fontdue::Font::from_bytes(font_data.as_slice(), fontdue::FontSettings::default())
        .expect("폰트 로드 실패");
    let palette = make_test_palette();

    let pvr = make_test_pvr_pal8(256, 256);
    let cnx = crate::compression::compress(&pvr, b"bin");

    let strips = vec![
        "캐릭터를 골라주세요".to_string(),
        "뿌요 낙하 속도".to_string(),
    ];
    let result = bake_subtitle_strips(&cnx, &strips, &font, 24.0, 2, &palette);
    assert!(result.is_ok(), "bake_subtitle_strips 실패: {:?}", result.err());
    let ko_cnx = result.unwrap();
    assert_eq!(&ko_cnx[..3], b"CNX", "CNX 시그니처 불일치");
}

// ── ISSUE-3: CONTINUE ptr 보존 테스트 ──

#[test]
fn test_patch_inner_title_preserves_continue_ptrs() {
    let buf_end = TITLE_DESC_PTR_OFFSET + 14 * 4 + 100;
    let mut bin = vec![0u8; buf_end];

    // CONTINUE ptr[9-13]에 마커 값 기록
    for i in 9..14 {
        let off = TITLE_DESC_PTR_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&(0xDEAD0000u32 + i as u32).to_le_bytes());
    }

    let config = make_test_config();
    let tile_map = build_tile_map(&config);
    patch_inner_title(&mut bin, &config, &tile_map);

    // CONTINUE ptr[9-13] 보존 확인
    for i in 9..14 {
        let off = TITLE_DESC_PTR_OFFSET + i * 4;
        let val = u32::from_le_bytes(bin[off..off + 4].try_into().unwrap());
        assert_eq!(
            val,
            0xDEAD0000 + i as u32,
            "ptr[{}] CONTINUE 포인터가 덮어씌워짐: 0x{:08X}",
            i,
            val
        );
    }
}

// ── ISSUE-1: 보라색 타일 미침범 테스트 ──

#[test]
fn test_tile_placement_avoids_purple() {
    let config = make_test_config();
    let tile_map = build_tile_map(&config);

    for (i, &(col, row)) in tile_map.sprite_positions.iter().enumerate() {
        let max_col = GREEN_COLS[row as usize];
        assert!(
            col < max_col,
            "sprite {} at ({},{}) exceeds GREEN_COLS[{}]={}",
            i,
            col,
            row,
            row,
            max_col
        );
    }
}

// ── CONTINUE 확장 테이블 안전성 테스트 ──

fn make_continue_expansion_fixture() -> Vec<u8> {
    let mut bin = vec![0xCC; (CONTINUE_DEF_OFF + 28).max(EXPANDED_TABLES_END)];
    bin[EXPANDED_UV_OFF..EXPANDED_TABLES_END].fill(0);

    for i in 0..JP_SPRITE_COUNT * 16 {
        bin[JP_UV_OFF + i] = (i & 0xFF) as u8;
    }
    for i in 0..JP_SPRITE_COUNT * 4 {
        bin[JP_ATTR_OFF + i] = (0x80 | (i & 0x7F)) as u8;
    }

    bin
}

#[test]
fn test_continue_expansion_uses_padding_after_routing_data() {
    let routing_end = crate::routing::NEW_DATA_BLOCK_OFFSET + crate::routing::DATA_BLOCK_SIZE;
    assert_eq!(routing_end, 0x1B48EC);
    assert!(EXPANDED_UV_OFF >= routing_end);
    assert_eq!(EXPANDED_TABLES_END, 0x1B5298);
    assert!(EXPANDED_TABLES_END <= 0x1B6260);
}

#[test]
fn test_continue_expansion_preserves_original_converter_code() {
    const ORIGINAL_CODE_START: usize = 0x0D1500;
    const ORIGINAL_CODE_END: usize = 0x0D1C98;

    let mut bin = make_continue_expansion_fixture();
    bin[ORIGINAL_CODE_START..ORIGINAL_CODE_END].fill(0xA5);

    expand_continue_sprites(&mut bin).unwrap();

    assert!(
        bin[ORIGINAL_CODE_START..ORIGINAL_CODE_END]
            .iter()
            .all(|&byte| byte == 0xA5),
        "문자 변환 디스패처 코드가 변경됨"
    );
    assert_eq!(
        &bin[EXPANDED_UV_OFF..EXPANDED_UV_OFF + JP_SPRITE_COUNT * 16],
        &bin[JP_UV_OFF..JP_UV_OFF + JP_SPRITE_COUNT * 16]
    );
    assert_eq!(
        u32::from_le_bytes(
            bin[CONTINUE_DEF_OFF + 16..CONTINUE_DEF_OFF + 20]
                .try_into()
                .unwrap()
        ),
        KO_SPRITE_COUNT as u32
    );
    assert_eq!(
        u32::from_le_bytes(
            bin[CONTINUE_DEF_OFF + 20..CONTINUE_DEF_OFF + 24]
                .try_into()
                .unwrap()
        ),
        EXPANDED_UV_RAM
    );
    assert_eq!(
        u32::from_le_bytes(
            bin[CONTINUE_DEF_OFF + 24..CONTINUE_DEF_OFF + 28]
                .try_into()
                .unwrap()
        ),
        EXPANDED_ATTR_RAM
    );

    apply_outer_segment_patch(&mut bin, false).unwrap();
    for i in 0..KO_EXTRA_SPRITES {
        let off = TILE_PTR_OFF + (10 + i) * 4;
        let actual = u32::from_le_bytes(bin[off..off + 4].try_into().unwrap());
        assert_eq!(actual, ko_desc_ram(i), "KO tile_ptr[{i}] 범위 불일치");
    }
}

#[test]
fn test_continue_expansion_rejects_nonzero_target() {
    let mut bin = make_continue_expansion_fixture();
    bin[EXPANDED_DESC_OFF] = 1;

    let error = expand_continue_sprites(&mut bin).unwrap_err();
    assert!(error.to_string().contains("0 패딩이 아님"));
}
