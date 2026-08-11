use super::*;

#[test]
fn test_parse_hex_bytes() {
    let result = parse_hex_bytes("0B F0 05 00").unwrap();
    assert_eq!(result, vec![0x0B, 0xF0, 0x05, 0x00]);
}

#[test]
fn test_collect_chars_from_entries() {
    let entries = vec![
        PatchEntry {
            id: "TEST".into(),
            offset: 0,
            raw_bytes: vec![],
            ko: "{ctrl:F00B:0005}가나다!".into(),
        },
    ];
    let chars = collect_chars_from_entries(&entries);
    // '가', '나', '다' — '!'는 NUMBER 텍스처로 별도 렌더링
    assert_eq!(chars.len(), 3);
    assert!(chars.contains(&'가'));
    assert!(chars.contains(&'나'));
    assert!(chars.contains(&'다'));
    assert!(!chars.contains(&'!'));
}

#[test]
fn test_collect_chars_excludes_number_and_specials() {
    let entries = vec![
        PatchEntry {
            id: "TEST".into(),
            offset: 0,
            raw_bytes: vec![],
            ko: "가 …！?0♥".into(),
        },
    ];
    let chars = collect_chars_from_entries(&entries);
    assert!(chars.contains(&'가'));
    // NUMBER/specials 전부 제외
    assert!(!chars.contains(&' '));
    assert!(!chars.contains(&'…'));
    assert!(!chars.contains(&'！'));
    assert!(!chars.contains(&'?'));
    assert!(!chars.contains(&'0'));
    assert!(!chars.contains(&'♥'));
}

// ── blank_entry_bytes 테스트 ─────────────────────────────

#[test]
fn test_blank_entry_replaces_glyphs_with_space() {
    // 입력: [glyph 0x0000] [glyph 0x0050] → 모두 공백(0x013C)으로 치환
    let raw = vec![
        0x00, 0x00, // glyph 0x0000
        0x50, 0x00, // glyph 0x0050
    ];
    let result = blank_entry_bytes(&raw);
    assert_eq!(result.len(), 4);
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0x013C);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x013C);
}

#[test]
fn test_blank_entry_preserves_ctrl_codes() {
    // F00B (1 param) + glyph + F0C9 (0 params)
    let raw = vec![
        0x0B, 0xF0, // F00B
        0x05, 0x00, // param: 0x0005
        0x10, 0x00, // glyph 0x0010 → 공백으로 치환
        0xC9, 0xF0, // F0C9
    ];
    let result = blank_entry_bytes(&raw);
    assert_eq!(result.len(), 8);
    // F00B 보존
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0xF00B);
    // param 보존
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x0005);
    // glyph → 공백
    assert_eq!(u16::from_le_bytes([result[4], result[5]]), 0x013C);
    // F0C9 보존
    assert_eq!(u16::from_le_bytes([result[6], result[7]]), 0xF0C9);
}

#[test]
fn test_blank_entry_preserves_ffff_terminator() {
    // FFFF는 0 params, ctrl 코드 범위 (>= 0xF000)
    let raw = vec![
        0x10, 0x00, // glyph
        0xFF, 0xFF, // FFFF
    ];
    let result = blank_entry_bytes(&raw);
    assert_eq!(result.len(), 4);
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0x013C);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0xFFFF);
}

#[test]
fn test_blank_entry_empty_input() {
    let result = blank_entry_bytes(&[]);
    assert!(result.is_empty());
}

#[test]
fn test_blank_entry_only_ctrl_codes() {
    // F00B(1p) + F00A(1p) + F002(0p) + F0C9(0p)
    let raw = vec![
        0x0B, 0xF0, 0x03, 0x00, // F00B + param
        0x0A, 0xF0, 0x01, 0x00, // F00A + param
        0x02, 0xF0,             // F002
        0xC9, 0xF0,             // F0C9
    ];
    let result = blank_entry_bytes(&raw);
    // 모든 ctrl 코드 + 파라미터가 그대로 보존되어야 함
    assert_eq!(result, raw);
}

#[test]
fn test_blank_entry_multi_param_ctrl() {
    // F012 (2 params) + glyph
    let raw = vec![
        0x12, 0xF0, // F012
        0x64, 0x00, // param1
        0xC8, 0x00, // param2
        0x20, 0x00, // glyph → 공백
    ];
    let result = blank_entry_bytes(&raw);
    assert_eq!(result.len(), 8);
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0xF012);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x0064);
    assert_eq!(u16::from_le_bytes([result[4], result[5]]), 0x00C8);
    assert_eq!(u16::from_le_bytes([result[6], result[7]]), 0x013C);
}

// ── relocate_story 테스트 ─────────────────────────────

/// 미니 스토리 영역을 만들어 parse_story_layout + relocate_story 테스트.
#[test]
fn test_relocate_story_basic() {
    let bin_size = MASTER_TABLE_OFFSET + MASTER_TABLE_COUNT * 4 + 16;
    let mut bin = vec![0u8; bin_size];

    // Scene 0: [F00B 0005] [glyph 0] [glyph 1] [F0C9]
    let scene0_start = STORY_START;
    let scene0_data: Vec<u8> = vec![
        0x0B, 0xF0, 0x05, 0x00, // F00B 0005
        0x00, 0x00, // glyph 0
        0x01, 0x00, // glyph 1
        0xC9, 0xF0, // F0C9
    ];
    bin[scene0_start..scene0_start + scene0_data.len()]
        .copy_from_slice(&scene0_data);

    // 서브테이블 0: scene0 포인터 + NULL
    let subtable0_start = scene0_start + scene0_data.len();
    let scene0_ram = (scene0_start + RAM_BASE) as u32;
    bin[subtable0_start..subtable0_start + 4].copy_from_slice(&scene0_ram.to_le_bytes());
    bin[subtable0_start + 4..subtable0_start + 8].copy_from_slice(&0u32.to_le_bytes());

    // 더미 씬 (Master[1..27]용): 빈 씬 + 서브테이블
    let dummy_scene_start = subtable0_start + 8;
    let dummy_data: Vec<u8> = vec![0xC9, 0xF0]; // F0C9 만
    bin[dummy_scene_start..dummy_scene_start + dummy_data.len()]
        .copy_from_slice(&dummy_data);

    let dummy_subtable = dummy_scene_start + dummy_data.len();
    let dummy_scene_ram = (dummy_scene_start + RAM_BASE) as u32;
    bin[dummy_subtable..dummy_subtable + 4].copy_from_slice(&dummy_scene_ram.to_le_bytes());
    bin[dummy_subtable + 4..dummy_subtable + 8].copy_from_slice(&0u32.to_le_bytes());

    // Master table: [0] → subtable0, [1..27] → dummy_subtable
    let sub0_ram = (subtable0_start + RAM_BASE) as u32;
    let subd_ram = (dummy_subtable + RAM_BASE) as u32;
    bin[MASTER_TABLE_OFFSET..MASTER_TABLE_OFFSET + 4].copy_from_slice(&sub0_ram.to_le_bytes());
    for i in 1..MASTER_TABLE_COUNT {
        let off = MASTER_TABLE_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&subd_ram.to_le_bytes());
    }

    // 매핑
    let mut char_to_index = std::collections::HashMap::new();
    let mut index_to_char = std::collections::HashMap::new();
    for (i, ch) in ['가', '나', '다', '라', '마'].iter().enumerate() {
        char_to_index.insert(*ch, i as u16);
        index_to_char.insert(i as u16, *ch);
    }
    let mapping = GlyphMapping { char_to_index, index_to_char };

    // 패치: F00B 블록을 더 긴 텍스트로 교체 (8→14 bytes)
    let patch = PatchEntry {
        id: "TEST_0001".into(),
        offset: scene0_start,
        raw_bytes: vec![0x0B, 0xF0, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00],
        ko: "{ctrl:F00B:0005}가나다라마".into(),
    };

    // 원본 마스터 테이블 포인터 기록 (relocation 후 불변 검증용)
    let orig_m0 = u32::from_le_bytes(
        bin[MASTER_TABLE_OFFSET..MASTER_TABLE_OFFSET + 4].try_into().unwrap(),
    );

    let (patched, skipped) = relocate_story(&mut bin, &[patch], &mapping).unwrap();
    assert_eq!(patched, 1);
    assert_eq!(skipped, 0);

    // 검증 1: 마스터 테이블 포인터 불변 (서브테이블 보존의 핵심)
    let m0 = u32::from_le_bytes(
        bin[MASTER_TABLE_OFFSET..MASTER_TABLE_OFFSET + 4].try_into().unwrap(),
    );
    assert_eq!(m0, orig_m0, "마스터 테이블 포인터가 변경됨!");

    // 검증 2: 서브테이블(원래 주소)에 새 씬 포인터가 기록됨
    let scene_ptr = u32::from_le_bytes(
        bin[subtable0_start..subtable0_start + 4].try_into().unwrap(),
    );
    let scene_file_off = scene_ptr as usize - RAM_BASE;
    assert!(scene_file_off >= STORY_START, "씬 포인터가 스토리 영역 밖");
    assert!(scene_file_off < MASTER_TABLE_OFFSET, "씬 포인터가 마스터 테이블 넘김");

    // 검증 3: 씬 데이터 내용 (새 위치에서)
    let s = scene_file_off;
    assert_eq!(u16::from_le_bytes([bin[s], bin[s + 1]]), 0xF00B);
    assert_eq!(u16::from_le_bytes([bin[s + 2], bin[s + 3]]), 0x0005);
    for i in 0..5u16 {
        let off = s + 4 + (i as usize) * 2;
        assert_eq!(u16::from_le_bytes([bin[off], bin[off + 1]]), i);
    }
    // F0C9 (패치 이후 위치)
    assert_eq!(u16::from_le_bytes([bin[s + 14], bin[s + 15]]), 0xF0C9);
}

// ── relocate_story 에러 경로 테스트 ─────────────────────

/// 미니 스토리 바이너리 생성 헬퍼.
/// 모든 28개 Master 엔트리가 동일한 더미 씬을 가리키는 최소 구조.
fn make_mini_story_bin() -> Vec<u8> {
    let bin_size = MASTER_TABLE_OFFSET + MASTER_TABLE_COUNT * 4 + 16;
    let mut bin = vec![0u8; bin_size];

    // 더미 씬: F0C9 종료코드만
    let scene_start = STORY_START;
    bin[scene_start] = 0xC9;
    bin[scene_start + 1] = 0xF0;

    // 서브테이블: 씬 포인터 + NULL
    let subtable_start = scene_start + 2;
    let scene_ram = (scene_start + RAM_BASE) as u32;
    bin[subtable_start..subtable_start + 4].copy_from_slice(&scene_ram.to_le_bytes());
    bin[subtable_start + 4..subtable_start + 8].copy_from_slice(&0u32.to_le_bytes());

    // Master table: 모두 동일 서브테이블
    let sub_ram = (subtable_start + RAM_BASE) as u32;
    for i in 0..MASTER_TABLE_COUNT {
        let off = MASTER_TABLE_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&sub_ram.to_le_bytes());
    }

    bin
}

#[test]
fn test_relocate_story_empty_entries() {
    // 빈 엔트리 목록 → 정상 처리 (0개 패치)
    let mut bin = make_mini_story_bin();
    let mapping = GlyphMapping {
        char_to_index: std::collections::HashMap::new(),
        index_to_char: std::collections::HashMap::new(),
    };

    let (patched, skipped) = relocate_story(&mut bin, &[], &mapping).unwrap();
    assert_eq!(patched, 0, "패치 수");
    assert_eq!(skipped, 0, "건너뜀 수");
}

#[test]
fn test_relocate_story_encoding_failure_counts_as_skip() {
    // 매핑에 없는 문자 → 인코딩 실패 → skipped 카운트 증가
    let bin_size = MASTER_TABLE_OFFSET + MASTER_TABLE_COUNT * 4 + 16;
    let mut bin = vec![0u8; bin_size];

    // Scene: [F00B 0005] [glyph 0] [F0C9]
    let scene_start = STORY_START;
    let scene_data: Vec<u8> = vec![
        0x0B, 0xF0, 0x05, 0x00, // F00B 0005
        0x00, 0x00,             // glyph 0
        0xC9, 0xF0,             // F0C9
    ];
    bin[scene_start..scene_start + scene_data.len()].copy_from_slice(&scene_data);

    let subtable_start = scene_start + scene_data.len();
    let scene_ram = (scene_start + RAM_BASE) as u32;
    bin[subtable_start..subtable_start + 4].copy_from_slice(&scene_ram.to_le_bytes());
    bin[subtable_start + 4..subtable_start + 8].copy_from_slice(&0u32.to_le_bytes());

    let dummy_start = subtable_start + 8;
    bin[dummy_start] = 0xC9;
    bin[dummy_start + 1] = 0xF0;
    let dummy_sub = dummy_start + 2;
    let dummy_ram = (dummy_start + RAM_BASE) as u32;
    bin[dummy_sub..dummy_sub + 4].copy_from_slice(&dummy_ram.to_le_bytes());
    bin[dummy_sub + 4..dummy_sub + 8].copy_from_slice(&0u32.to_le_bytes());

    let sub0_ram = (subtable_start + RAM_BASE) as u32;
    let subd_ram = (dummy_sub + RAM_BASE) as u32;
    bin[MASTER_TABLE_OFFSET..MASTER_TABLE_OFFSET + 4].copy_from_slice(&sub0_ram.to_le_bytes());
    for i in 1..MASTER_TABLE_COUNT {
        let off = MASTER_TABLE_OFFSET + i * 4;
        bin[off..off + 4].copy_from_slice(&subd_ram.to_le_bytes());
    }

    // 빈 매핑 → 한글 인코딩 실패
    let mapping = GlyphMapping {
        char_to_index: std::collections::HashMap::new(),
        index_to_char: std::collections::HashMap::new(),
    };

    let patch = PatchEntry {
        id: "FAIL_TEST".into(),
        offset: scene_start,
        raw_bytes: vec![0x0B, 0xF0, 0x05, 0x00, 0x00, 0x00],
        ko: "{ctrl:F00B:0005}한글".into(), // '한','글'이 매핑에 없음
    };

    let (patched, skipped) = relocate_story(&mut bin, &[patch], &mapping).unwrap();
    assert_eq!(patched, 0, "인코딩 실패 시 패치 0개");
    assert_eq!(skipped, 1, "인코딩 실패 시 건너뜀 1개");
}

// ── 서브테이블 보존 relocation 테스트 ─────────────────────────────
//
// 2개 master가 서로 다른 서브테이블을 가진 테스트 픽스처.
// Master[0]: scene0(텍스트) + scene1(ctrl) → subtable0
// Master[1]: scene2(텍스트) → subtable1
// Master[2..27]: dummy

/// 2개 독립 master를 가진 테스트 바이너리 생성.
/// 레이아웃: [scene0][scene1][sub0][scene2][sub1][dummy_scene][dummy_sub]
fn make_two_master_bin() -> (Vec<u8>, usize, usize) {
    let bin_size = MASTER_TABLE_OFFSET + MASTER_TABLE_COUNT * 4 + 16;
    let mut bin = vec![0u8; bin_size];

    let mut cursor = STORY_START;

    // Master[0] scene[0]: F00B + 글리프 2개 + F002
    let scene0 = cursor;
    let scene0_data: Vec<u8> = vec![
        0x0B, 0xF0, 0x05, 0x00,  // F00B:0005
        0x00, 0x00,              // glyph 0 (가)
        0x01, 0x00,              // glyph 1 (나)
        0x02, 0xF0,              // F002
    ];
    bin[cursor..cursor + scene0_data.len()].copy_from_slice(&scene0_data);
    cursor += scene0_data.len();

    // Master[0] scene[1]: F00B + 글리프 1개 + F0C9
    let scene1 = cursor;
    let scene1_data: Vec<u8> = vec![
        0x0B, 0xF0, 0x0F, 0x00,  // F00B:000F
        0x02, 0x00,              // glyph 2 (다)
        0xC9, 0xF0,              // F0C9
    ];
    bin[cursor..cursor + scene1_data.len()].copy_from_slice(&scene1_data);
    cursor += scene1_data.len();

    // Master[0] subtable: [scene0_ptr][scene1_ptr][NULL]
    let sub0 = cursor;
    bin[cursor..cursor+4].copy_from_slice(&((scene0 + RAM_BASE) as u32).to_le_bytes());
    cursor += 4;
    bin[cursor..cursor+4].copy_from_slice(&((scene1 + RAM_BASE) as u32).to_le_bytes());
    cursor += 4;
    bin[cursor..cursor+4].copy_from_slice(&0u32.to_le_bytes());
    cursor += 4;

    // Master[1] scene[2]: F00B + 글리프 2개 + F0C9
    let scene2 = cursor;
    let scene2_data: Vec<u8> = vec![
        0x0B, 0xF0, 0x05, 0x00,
        0x03, 0x00,              // glyph 3 (라)
        0x04, 0x00,              // glyph 4 (마)
        0xC9, 0xF0,
    ];
    bin[cursor..cursor + scene2_data.len()].copy_from_slice(&scene2_data);
    cursor += scene2_data.len();

    // Master[1] subtable: [scene2_ptr][NULL]
    let sub1 = cursor;
    bin[cursor..cursor+4].copy_from_slice(&((scene2 + RAM_BASE) as u32).to_le_bytes());
    cursor += 4;
    bin[cursor..cursor+4].copy_from_slice(&0u32.to_le_bytes());
    cursor += 4;

    // Dummy (Master[2..27]): 공유 씬+서브테이블
    let dummy_scene = cursor;
    bin[cursor] = 0xC9; bin[cursor+1] = 0xF0;
    cursor += 2;
    let dummy_sub = cursor;
    bin[cursor..cursor+4].copy_from_slice(&((dummy_scene + RAM_BASE) as u32).to_le_bytes());
    cursor += 4;
    bin[cursor..cursor+4].copy_from_slice(&0u32.to_le_bytes());

    // Master table
    bin[MASTER_TABLE_OFFSET..MASTER_TABLE_OFFSET+4]
        .copy_from_slice(&((sub0 + RAM_BASE) as u32).to_le_bytes());
    bin[MASTER_TABLE_OFFSET+4..MASTER_TABLE_OFFSET+8]
        .copy_from_slice(&((sub1 + RAM_BASE) as u32).to_le_bytes());
    let dummy_ram = (dummy_sub + RAM_BASE) as u32;
    for i in 2..MASTER_TABLE_COUNT {
        let off = MASTER_TABLE_OFFSET + i * 4;
        bin[off..off+4].copy_from_slice(&dummy_ram.to_le_bytes());
    }

    (bin, sub0, sub1)
}

fn test_mapping() -> GlyphMapping {
    let mut char_to_index = std::collections::HashMap::new();
    let mut index_to_char = std::collections::HashMap::new();
    for (i, ch) in ['가','나','다','라','마','바','사','아','자','차'].iter().enumerate() {
        char_to_index.insert(*ch, i as u16);
        index_to_char.insert(i as u16, *ch);
    }
    GlyphMapping { char_to_index, index_to_char }
}

/// 테스트 1: 서브테이블 주소 보존 — 마스터 테이블 포인터 불변
#[test]
fn test_subtable_addresses_preserved() {
    let (mut bin, sub0, _sub1) = make_two_master_bin();
    let mapping = test_mapping();

    // 원본 마스터 테이블 포인터 기록
    let orig_ptrs: Vec<u32> = (0..MASTER_TABLE_COUNT)
        .map(|i| {
            let off = MASTER_TABLE_OFFSET + i * 4;
            u32::from_le_bytes(bin[off..off+4].try_into().unwrap())
        })
        .collect();

    // 패치 적용 (scene0의 글리프를 더 긴 텍스트로)
    let patch = PatchEntry {
        id: "T1".into(),
        offset: STORY_START,
        raw_bytes: vec![0x0B, 0xF0, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00],
        ko: "{ctrl:F00B:0005}가나다라마".into(),
    };
    relocate_story(&mut bin, &[patch], &mapping).unwrap();

    // 검증: 28개 마스터 테이블 포인터 전부 불변
    for (i, &orig_ptr) in orig_ptrs.iter().enumerate().take(MASTER_TABLE_COUNT) {
        let off = MASTER_TABLE_OFFSET + i * 4;
        let ptr = u32::from_le_bytes(bin[off..off+4].try_into().unwrap());
        assert_eq!(ptr, orig_ptr,
            "Master[{}] 포인터 변경됨! 0x{:08X} → 0x{:08X}", i, orig_ptr, ptr);
    }

    // 검증: 서브테이블에 유효한 씬 포인터 기록
    let s0_ptr = u32::from_le_bytes(bin[sub0..sub0+4].try_into().unwrap());
    let s0_off = s0_ptr as usize - RAM_BASE;
    assert!((STORY_START..MASTER_TABLE_OFFSET).contains(&s0_off),
        "scene[0] 포인터 범위 밖: 0x{:06X}", s0_off);
}

/// 테스트 2: 씬 경계를 넘는 패치 — 인접 씬이 메모리에서 연속
#[test]
fn test_cross_boundary_patch_scenes_contiguous() {
    let (mut bin, sub0, _sub1) = make_two_master_bin();
    let mapping = test_mapping();

    // 패치: scene0 시작 ~ scene1 중간까지 걸치는 엔트리
    // scene0 = 10B, scene1 = 8B. 패치가 14B raw (scene0 전체 + scene1 4B)
    let patch = PatchEntry {
        id: "CROSS".into(),
        offset: STORY_START,
        // raw_bytes = scene0 전체(10B) + scene1 앞 4B = 14B (씬 경계 초과!)
        raw_bytes: vec![
            0x0B, 0xF0, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02, 0xF0, // scene0
            0x0B, 0xF0, 0x0F, 0x00,                                       // scene1 앞 4B
        ],
        ko: "{ctrl:F00B:0005}가나{ctrl:F002}{ctrl:F00B:000F}".into(),
    };
    relocate_story(&mut bin, &[patch], &mapping).unwrap();

    // 검증: scene[0]과 scene[1]이 메모리에서 연속
    let s0_ptr = u32::from_le_bytes(bin[sub0..sub0+4].try_into().unwrap());
    let s1_ptr = u32::from_le_bytes(bin[sub0+4..sub0+8].try_into().unwrap());
    let s0_off = s0_ptr as usize - RAM_BASE;
    let s1_off = s1_ptr as usize - RAM_BASE;

    // scene[0] 블롭 크기 = KO 인코딩 결과 크기 (F00B:0005 + 가나 + F002 + F00B:000F)
    // = 4 + 4 + 2 + 4 = 14B. 그러나 실제로는 scene0 블롭 + scene1 나머지
    // 핵심: scene[1] 시작 주소 = scene[0] 시작 + scene[0] 블롭 크기
    // 즉, 두 씬이 메모리에서 연속이어야 함
    assert!(s1_off > s0_off, "scene[1]이 scene[0] 뒤에 있어야 함");

    // scene[0] 데이터 끝 ~ scene[1] 시작 사이에 갭이 없어야 함
    // scene[0] 블롭에서 패치된 부분 크기를 확인
    // F00B:0005(4B) + 가(2B) + 나(2B) + F002(2B) + F00B:000F(4B) = 14B (패치 인코딩)
    // + scene1 나머지: 다(2B) + F0C9(2B) = 4B
    // scene[0] 블롭 = 14B, scene[1] 블롭 = 4B

    // 연속성 검증: scene[0] 블롭과 scene[1] 사이에 미사용 갭이 없어야 함
    //
    // scene[0] KO 인코딩: F00B:0005(4B) + 가(2B) + 나(2B) + F002(2B) + F00B:000F(4B) = 14B
    // scene[1]은 원본 나머지: 다(2B) + F0C9(2B) = 4B
    // 두 씬은 연속 배치되어야 함 → gap = scene[0] 블롭 크기 (14B)
    let gap = s1_off - s0_off;
    let expected_scene0_size = 14usize; // F00B:0005(4) + 가(2) + 나(2) + F002(2) + F00B:000F(4)
    assert_eq!(gap, expected_scene0_size,
        "scene[0]~scene[1] 갭 {}B, 예상 {}B — 연속 배치 위반", gap, expected_scene0_size);

    // scene[0] 블롭 바이트가 모두 유효 데이터인지 확인 (인코딩된 씬 데이터)
    // 0xFFFF(종료) 없이 씬 데이터만 존재해야 함
    let scene0_blob = &bin[s0_off..s1_off];
    assert_eq!(scene0_blob.len(), expected_scene0_size,
        "scene[0] 블롭 크기 불일치");
    // 블롭에 FFFF(종료 마커)가 포함되면 갭이 있다는 증거
    for i in (0..scene0_blob.len() - 1).step_by(2) {
        let word = u16::from_le_bytes([scene0_blob[i], scene0_blob[i + 1]]);
        assert_ne!(word, 0xFFFF,
            "scene[0] 블롭 offset {}에 FFFF 종료 마커 — 데이터 갭 존재", i);
    }
}

/// 테스트 3: 씬 데이터가 서브테이블 영역을 침범하지 않음
#[test]
fn test_scene_data_does_not_overwrite_subtable() {
    let (mut bin, sub0, sub1) = make_two_master_bin();
    let mapping = test_mapping();

    // scene0을 더 긴 텍스트로 패치
    let patch = PatchEntry {
        id: "T3".into(),
        offset: STORY_START,
        raw_bytes: vec![0x0B, 0xF0, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00],
        ko: "{ctrl:F00B:0005}가나다라마바사아자차".into(),
    };
    relocate_story(&mut bin, &[patch], &mapping).unwrap();

    // 검증: 서브테이블 영역에 유효한 포인터가 있음 (덮어쓰기 안 됨)
    // sub0: 3개 u32 (scene0_ptr, scene1_ptr, NULL)
    let null_term = u32::from_le_bytes(bin[sub0+8..sub0+12].try_into().unwrap());
    assert_eq!(null_term, 0, "sub0 NULL 종료자가 훼손됨");

    // sub1: 2개 u32 (scene2_ptr, NULL)
    let s2_ptr = u32::from_le_bytes(bin[sub1..sub1+4].try_into().unwrap());
    let s2_off = s2_ptr as usize - RAM_BASE;
    assert!((STORY_START..MASTER_TABLE_OFFSET).contains(&s2_off),
        "sub1 scene[0] 포인터 범위 밖: 0x{:06X}", s2_off);
    let null_term1 = u32::from_le_bytes(bin[sub1+4..sub1+8].try_into().unwrap());
    assert_eq!(null_term1, 0, "sub1 NULL 종료자가 훼손됨");
}

#[test]
fn test_large_scene_fits_with_full_free_pool() {
    let (mut bin, _, _) = make_two_master_bin();
    let mapping = test_mapping();

    let patch = PatchEntry {
        id: "BIG".into(),
        offset: STORY_START,
        raw_bytes: vec![0x0B, 0xF0, 0x05, 0x00, 0x00, 0x00, 0x01, 0x00],
        ko: "{ctrl:F00B:0005}가나다라마바사아자차가나다라마바사아자차".into(),
    };

    let result = relocate_story(&mut bin, &[patch], &mapping);
    assert!(result.is_ok(), "큰 씬 배치 실패: {:?}", result.err());
}
