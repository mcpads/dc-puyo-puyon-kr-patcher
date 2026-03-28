use super::*;

#[test]
fn test_scan_null_terminated() {
    // "テスト\0ABC\0"
    let data: Vec<u8> = vec![
        0x83, 0x65, 0x83, 0x58, 0x83, 0x67, // テスト (Shift-JIS)
        0x00, // null
        0x41, 0x42, 0x43, // ABC
        0x00, // null
    ];
    let results = scan_null_terminated(&data, 0, data.len());
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].2, "テスト");
    assert_eq!(results[1].2, "ABC");
}

#[test]
fn test_classify_entries() {
    let strings = vec![
        (0x100, vec![0x41], "A".to_string()), // 1바이트 → filtered
        (0x200, vec![0x41, 0x42], "AB".to_string()), // 2바이트 → entry
    ];
    let (entries, filtered) = classify_sjis_entries(&strings, "TEST");
    assert_eq!(entries.len(), 1);
    assert_eq!(filtered.len(), 1);
    assert_eq!(entries[0].id, "TEST_0001");
    assert_eq!(filtered[0].id, "TEST_F0001");
}

#[test]
fn test_story_simple_block() {
    let table = GlyphTable::new();

    // F00B 0000 | glyph 'あ'(0) glyph 'い'(1) | F002 | F0C9 | FFFF
    // 0xFF 패딩으로 잔여 영역을 채워서 글리프 오해석 방지
    let mut data = vec![0xFF; STORY_END + 16];
    let base = STORY_START;

    // F00B 0000
    data[base] = 0x0B;
    data[base + 1] = 0xF0;
    data[base + 2] = 0x00;
    data[base + 3] = 0x00;
    // glyph 0 (あ)
    data[base + 4] = 0x00;
    data[base + 5] = 0x00;
    // glyph 1 (い)
    data[base + 6] = 0x01;
    data[base + 7] = 0x00;
    // F002
    data[base + 8] = 0x02;
    data[base + 9] = 0xF0;
    // F0C9
    data[base + 10] = 0xC9;
    data[base + 11] = 0xF0;
    // FFFF (텍스트 종료 — 잔여 영역 진입 방지)
    data[base + 12] = 0xFF;
    data[base + 13] = 0xFF;

    let (entries, _filtered) = dump_story_text(&data, &table);
    assert_eq!(entries.len(), 1);
    assert!(entries[0].text.contains("あい"));
    assert_eq!(entries[0].id, "STORY_0001");
}

#[test]
fn test_story_scene_setup_with_glyphs() {
    // scene boundary 이후 F00B 없이 시작하는 블록도 엔트리로 분류되는지 검증
    let table = GlyphTable::new();
    let mut data = vec![0xFF; STORY_END + 16];
    let base = STORY_START;

    // 첫 블록: F00B + dialogue + F0C9 (scene boundary)
    let mut pos = base;
    // F00B 0000
    data[pos] = 0x0B; data[pos + 1] = 0xF0; pos += 2;
    data[pos] = 0x00; data[pos + 1] = 0x00; pos += 2;
    // glyph 'あ'(0)
    data[pos] = 0x00; data[pos + 1] = 0x00; pos += 2;
    // F0C9 (scene boundary)
    data[pos] = 0xC9; data[pos + 1] = 0xF0; pos += 2;

    // F000 (scene boundary — 씬 전환)
    data[pos] = 0x00; data[pos + 1] = 0xF0; pos += 2;

    // 두번째 블록: F0CB (scene setup, NOT F00B) + glyph
    // F0CB + 2 params
    data[pos] = 0xCB; data[pos + 1] = 0xF0; pos += 2;
    data[pos] = 0x40; data[pos + 1] = 0x01; pos += 2; // param1
    data[pos] = 0x7C; data[pos + 1] = 0x01; pos += 2; // param2
    // F352 + 1 param (speaker)
    data[pos] = 0x52; data[pos + 1] = 0xF3; pos += 2;
    data[pos] = 0x02; data[pos + 1] = 0x00; pos += 2; // param
    // glyph 'い'(1) — scene setup 내 대사 텍스트
    data[pos] = 0x01; data[pos + 1] = 0x00; pos += 2;
    // glyph 'う'(2)
    data[pos] = 0x02; data[pos + 1] = 0x00; pos += 2;
    // F00A + 1 param (newline)
    data[pos] = 0x0A; data[pos + 1] = 0xF0; pos += 2;
    data[pos] = 0x00; data[pos + 1] = 0x00; pos += 2;
    // F0C9 (scene boundary)
    data[pos] = 0xC9; data[pos + 1] = 0xF0; pos += 2;
    // FFFF
    data[pos] = 0xFF; data[pos + 1] = 0xFF;

    let (entries, filtered) = dump_story_text(&data, &table);

    // 첫 블록: F00B + あ → entry
    // 두번째 블록: F0CB + いう → entry (in_dialogue 불필요, has_glyphs만으로 분류)
    assert_eq!(entries.len(), 2, "entries: {:?}", entries.iter().map(|e| &e.text).collect::<Vec<_>>());
    assert!(entries[0].text.contains("あ"));
    assert!(entries[1].text.contains("いう"));

    // scene boundary만 있는 블록은 filtered
    let ctrl_only: Vec<_> = filtered.iter().filter(|e| e.notes.contains("글리프 없음")).collect();
    assert!(!ctrl_only.is_empty());
}

#[test]
fn test_subtable_range_detection() {
    // collect_subtable_ranges 가 올바르게 서브테이블 범위를 수집하는지
    // 테스트 데이터에 마스터 테이블이 없으면 빈 결과 반환
    let data = vec![0u8; STORY_END + 16];
    let ranges = collect_subtable_ranges(&data);
    assert!(ranges.is_empty(), "마스터 테이블 밖 데이터 → 빈 결과");
}

#[test]
fn test_in_subtable_range() {
    let ranges = vec![(100, 200), (300, 400)];
    assert_eq!(in_subtable_range(50, &ranges), None);
    assert_eq!(in_subtable_range(100, &ranges), Some(200));
    assert_eq!(in_subtable_range(150, &ranges), Some(200));
    assert_eq!(in_subtable_range(199, &ranges), Some(200));
    assert_eq!(in_subtable_range(200, &ranges), None);
    assert_eq!(in_subtable_range(350, &ranges), Some(400));
}
