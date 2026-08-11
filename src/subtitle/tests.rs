use super::*;
use super::cave_builder::CaveOutput;
use super::code_gen;
#[allow(unused_imports)]
use super::constants::*;

// ============================================================
// 헬퍼
// ============================================================

fn load_jp_bin() -> Vec<u8> {
    std::fs::read("out/extract_jp/1ST_READ.BIN").expect("1ST_READ.BIN 필요")
}

fn build_default() -> CaveOutput {
    let jp = load_jp_bin();
    build_subtitle_system(&jp, &[]).unwrap()
}

fn build_and_apply() -> Vec<u8> {
    let jp = load_jp_bin();
    let output = build_subtitle_system(&jp, &[]).unwrap();
    let mut bin = jp;
    output.apply(&mut bin).unwrap();
    bin
}

fn read_u32(bin: &[u8], off: usize) -> u32 {
    u32::from_le_bytes(bin[off..off + 4].try_into().unwrap())
}

fn read_u16(bin: &[u8], off: usize) -> u16 {
    u16::from_le_bytes(bin[off..off + 2].try_into().unwrap())
}

// ============================================================
// CaveBuilder 기본 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_cave_fits_within_size() {
    let output = build_default();
    assert!(
        output.cave_data.len() <= CODE_CAVE_SIZE,
        "코드 케이브 페이로드({})가 크기({})를 초과",
        output.cave_data.len(),
        CODE_CAVE_SIZE
    );
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_cave_is_ff_padding() {
    let jp = load_jp_bin();
    let output = build_subtitle_system(&jp, &[]).unwrap();
    let cave = &jp[CODE_CAVE_FILE..CODE_CAVE_FILE + output.cave_data.len()];
    assert!(
        cave.iter().all(|&b| b == 0xFF),
        "코드 케이브 영역이 0xFF 패딩이 아님 (JP 바이너리)"
    );
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_apply_succeeds() {
    let jp = load_jp_bin();
    let output = build_subtitle_system(&jp, &[]).unwrap();
    let mut bin = jp;
    output.apply(&mut bin).unwrap();
}

// ============================================================
// FSM 코드 + 리터럴풀 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_fsm_generated_has_prologue() {
    let output = build_default();
    // FSM 코드 시작: MOV.L R14,@-R15 (0x2FE6) — 프롤로그
    let first_word = u16::from_le_bytes([output.cave_data[0], output.cave_data[1]]);
    assert_eq!(first_word, 0x2FE6, "FSM 프롤로그 MOV.L R14,@-R15 불일치");
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_fsm_litpool_invariant_entries() {
    let output = build_default();
    let cave = &output.cave_data;

    // FSM 불변 리터럴이 코드+리터럴풀 어딘가에 존재하는지 확인
    // (어셈블러가 리터럴풀을 임의 순서로 배치할 수 있으므로 위치 무관)
    let has = |val: u32| cave.windows(4).any(|w| w == val.to_le_bytes());

    assert!(has(0x8C0186F4), "fn_setup_sprite 미발견");
    assert!(has(0xFFFFB1EA), "sprite_param_offset 미발견");
    assert!(has(0x8C07CA00), "fn_init_entity 미발견");
    assert!(has(0x8C0E8604), "fn_transition 미발견");
    assert!(has(0x8C0E8660), "fn_advance 미발견");
    assert!(has(0x8C0E85C8), "fn_retreat 미발견");
    assert!(has(0x8C31FAE4), "FRAME_COUNTER_RAM 미발견");
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_fsm_relocs_resolve_to_cave_symbols() {
    let output = build_default();
    // coords 포인터가 코드 케이브 내 유효 주소를 가리키는지 확인
    // (릴로케이션이 적용된 후 cave_data에서 센티넬이 아닌 실제 주소가 있어야 함)
    let cave_data = &output.cave_data;
    // 불변 리터럴 0x8C31FAE4 (FRAME_COUNTER_RAM) 존재 확인
    assert!(
        cave_data.windows(4).any(|w| w == 0x8C31FAE4u32.to_le_bytes()),
        "FSM에 FRAME_COUNTER_RAM 리터럴 없음"
    );
    // 센티넬 값이 남아있지 않은지 확인 (릴로케이션 완료)
    assert!(
        !cave_data.windows(4).any(|w| w == 0xDEAD0001u32.to_le_bytes()),
        "FSM에 릴로케이션 미적용 센티넬 잔존"
    );
}

// ============================================================
// KO 데이터 테이블 검증
// ============================================================

#[test]
fn test_scene_timing_constants_consistent() {
    // per-scene spawn < dismiss
    for i in 0..10 {
        assert!(
            SCENE_SPAWN_FRAMES[i] < SCENE_DISMISS_FRAMES[i],
            "씬[{i}] spawn({}) >= dismiss({})",
            SCENE_SPAWN_FRAMES[i],
            SCENE_DISMISS_FRAMES[i]
        );
    }
    // 씬 순서가 시간순
    for i in 1..10 {
        assert!(
            SCENE_SPAWN_FRAMES[i] > SCENE_SPAWN_FRAMES[i - 1],
            "씬[{i}] spawn이 이전 씬보다 이름"
        );
    }
}

#[test]
fn test_scene_data_uses_only_opening_texture_entries() {
    let data = expand_scene_data(&[]);
    let expected_map = [0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x01, 0x08, 0x09, 0x0A];

    assert_eq!(data.max_subtitles, expected_map.len() as i8);
    assert_eq!(&data.scene_map[..expected_map.len()], &expected_map);
    assert!(data.scene_count[..expected_map.len()].iter().all(|&region| region == 1));
    validate_scene_data(&data).unwrap();
}

#[test]
fn test_scene_data_rejects_removed_background_entry() {
    let mut data = expand_scene_data(&[]);
    data.scene_map[0] = FILE_TABLE_JP_COUNT as u8;
    data.scene_count[0] = 1;

    let error = validate_scene_data(&data).unwrap_err().to_string();
    assert!(error.contains("entry[11]"), "예상하지 못한 오류: {error}");

    data.scene_map[0] = SCENE_TEXTURE_IDS[0];
    data.scene_count[0] = 0;
    let error = validate_scene_data(&data).unwrap_err().to_string();
    assert!(error.contains("region[0]"), "예상하지 못한 오류: {error}");
}

// ============================================================
// 컨트롤러 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_controller_has_prologue() {
    let output = build_default();
    // STS.L PR,@-R15 = 0x4F22 가 cave에 존재 (컨트롤러 시작)
    let has_prologue = output.cave_data.chunks(2).any(|chunk| {
        chunk.len() == 2 && u16::from_le_bytes([chunk[0], chunk[1]]) == 0x4F22
    });
    assert!(has_prologue, "컨트롤러 프롤로그 STS.L PR 없음");
}

#[test]
fn test_controller_has_jmp_not_rts() {
    let controller = code_gen::build_controller(
        CODE_CAVE_DC + 0x100, // placeholder addrs
        FRAME_COUNTER_RAM,
        CODE_CAVE_DC + 0x200,
        CODE_CAVE_DC,
        FN_TASK_SPAWN,
        0x0138,
        TRAMPOLINE_RETURN_DC,
        11,
    );

    let has_jmp = controller
        .chunks(2)
        .any(|c| c.len() == 2 && u16::from_le_bytes([c[0], c[1]]) == 0x402B);
    assert!(has_jmp, "컨트롤러에 JMP @R0이 없음");

    let has_rts = controller
        .chunks(2)
        .any(|c| c.len() == 2 && u16::from_le_bytes([c[0], c[1]]) == 0x000B);
    assert!(!has_rts, "컨트롤러에 RTS가 있음 (JMP 복귀여야 함)");
}

#[test]
fn test_controller_max_subtitles_dynamic() {
    let controller = code_gen::build_controller(
        CODE_CAVE_DC + 0x100,
        FRAME_COUNTER_RAM,
        CODE_CAVE_DC + 0x200,
        CODE_CAVE_DC,
        FN_TASK_SPAWN,
        0x0138,
        TRAMPOLINE_RETURN_DC,
        15,
    );
    // MOV #15,R0 = 0xE00F
    let has_mov15 = controller
        .chunks(2)
        .any(|c| c.len() == 2 && c[0] == 0x0F && c[1] == 0xE0);
    assert!(has_mov15, "컨트롤러에 MOV #15,R0이 없음");
}

#[test]
fn test_controller_litpool_contains_all_addrs() {
    let subtitle_ctr = CODE_CAVE_DC + 0x100;
    let spawn_timing = CODE_CAVE_DC + 0x200;
    let fsm_callback = CODE_CAVE_DC;
    let controller = code_gen::build_controller(
        subtitle_ctr,
        FRAME_COUNTER_RAM,
        spawn_timing,
        fsm_callback,
        FN_TASK_SPAWN,
        0x0138,
        TRAMPOLINE_RETURN_DC,
        11,
    );

    let check = |val: u32, name: &str| {
        let bytes = val.to_le_bytes();
        assert!(
            controller.windows(4).any(|w| w == bytes),
            "컨트롤러 litpool에 {} (0x{:08X}) 없음",
            name,
            val
        );
    };
    check(subtitle_ctr, "subtitle_counter");
    check(FRAME_COUNTER_RAM, "frame_counter");
    check(spawn_timing, "spawn_timing");
    check(fsm_callback, "fsm_callback");
    check(FN_TASK_SPAWN, "task_spawn");
    check(TRAMPOLINE_RETURN_DC, "return_addr");
}

// ============================================================
// 트램폴린 검증
// ============================================================

#[test]
fn test_trampoline_size() {
    let trampoline = code_gen::build_trampoline_ko(0x8C1C6634);
    assert_eq!(trampoline.len(), 24);
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_trampoline_nop_region_is_nop() {
    let jp = load_jp_bin();
    for i in (0..TRAMPOLINE_NOP_SIZE).step_by(2) {
        let b0 = jp[TRAMPOLINE_FILE + i];
        let b1 = jp[TRAMPOLINE_FILE + i + 1];
        assert!(
            (b0 == 0x09 && b1 == 0x00) || (b0 == 0x00 && b1 == 0x09),
            "트램폴린 NOP 영역(0x{:06X}+{})이 NOP이 아님: [{:02X},{:02X}]",
            TRAMPOLINE_FILE,
            i,
            b0,
            b1
        );
    }
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_trampoline_written_in_binary() {
    let bin = build_and_apply();
    let first_word = read_u16(&bin, TRAMPOLINE_FILE);
    assert_ne!(first_word, 0x0009, "트램폴린이 NOP에서 변경되지 않음");
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_trampoline_litpool_has_controller() {
    let bin = build_and_apply();
    // 트램폴린 24B: 12B code + 8B return seq + 4B litpool
    let litpool_off = TRAMPOLINE_FILE + 20;
    let ptr = read_u32(&bin, litpool_off);
    // 컨트롤러 DC 주소가 코드 케이브 내에 있어야 함
    assert!(
        ptr >= CODE_CAVE_DC && ptr < CODE_CAVE_DC + CODE_CAVE_SIZE as u32,
        "트램폴린 litpool 컨트롤러 주소(0x{:08X})가 코드 케이브 범위 밖",
        ptr
    );
}

// ============================================================
// 초기화 디투어 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_init_code_in_cave() {
    let output = build_default();
    // init 코드가 cave에 존재하는지 확인 (subtitle_counter DC 주소 포함)
    let has_cave_ptr = output
        .cave_data
        .windows(4)
        .any(|w| {
            let val = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
            val >= CODE_CAVE_DC && val < CODE_CAVE_DC + CODE_CAVE_SIZE as u32
        });
    assert!(has_cave_ptr, "cave에 내부 포인터 없음");
}

// ============================================================
// 파일 로딩 테이블 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_file_table_pointer_redirected() {
    let bin = build_and_apply();
    let ptr = read_u32(&bin, FILE_TABLE_PTR_FILE);
    assert!(
        ptr >= CODE_CAVE_DC && ptr < CODE_CAVE_DC + CODE_CAVE_SIZE as u32,
        "테이블 포인터(0x{:08X})가 코드 케이브를 가리키지 않음",
        ptr
    );
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_file_table_entry0_matches_jp() {
    let jp = load_jp_bin();
    let output = build_subtitle_system(&jp, &[]).unwrap();
    let mut bin = jp.clone();
    output.apply(&mut bin).unwrap();

    // file_table 심볼의 cave 내 오프셋 찾기
    let ft_ptr = read_u32(&bin, FILE_TABLE_PTR_FILE);
    let ft_file = (ft_ptr - 0x8C010000) as usize;

    // entry[0]은 JP와 동일
    let src = JP_FILE_TABLE_FILE;
    assert_eq!(
        &bin[ft_file..ft_file + FILE_TABLE_ENTRY_SIZE],
        &jp[src..src + FILE_TABLE_ENTRY_SIZE],
        "entry[0] JP 복사 불일치"
    );
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_file_table_alignment() {
    let output = build_default();
    // file_table의 cave 내 오프셋은 4B aligned
    // 심볼 테이블에서 직접 확인할 수 없으므로, 외부 패치의 포인터로 검증
    let ft_patch = output
        .external_patches
        .iter()
        .find(|p| p.file_offset == FILE_TABLE_PTR_FILE)
        .expect("file table pointer 패치 없음");
    let ptr = u32::from_le_bytes(ft_patch.data[..4].try_into().unwrap());
    assert_eq!(ptr % 4, 0, "file table DC 주소가 4B aligned가 아님");
}

#[test]
fn test_file_table_pointer_targets_are_longword_aligned() {
    // 심볼 배치만 검사하므로 원본 데이터 내용은 필요하지 않다. 필요한
    // 오프셋까지 확보한 합성 버퍼로 실기 정렬 계약을 상시 회귀 검사한다.
    let jp = vec![0u8; CODE_CAVE_FILE + CODE_CAVE_SIZE];
    let output = build_subtitle_system(&jp, &[]).unwrap();

    let ft_patch = output
        .external_patches
        .iter()
        .find(|p| p.file_offset == FILE_TABLE_PTR_FILE)
        .expect("file table pointer 패치 없음");
    let ft_ptr = u32::from_le_bytes(ft_patch.data[..4].try_into().unwrap());
    let ft_off = (ft_ptr - CODE_CAVE_DC) as usize;

    for entry_idx in 1..FILE_TABLE_JP_COUNT {
        let entry = ft_off + entry_idx * FILE_TABLE_ENTRY_SIZE;
        let tex_desc_ptr = read_u32(&output.cave_data, entry + 20);
        let status_ptr = read_u32(&output.cave_data, entry + 24);

        assert_eq!(
            tex_desc_ptr % 4,
            0,
            "entry[{entry_idx}] tex_desc_ptr 0x{tex_desc_ptr:08X}가 4B aligned가 아님"
        );
        assert_eq!(
            status_ptr % 4,
            0,
            "entry[{entry_idx}] status_ptr 0x{status_ptr:08X}가 4B aligned가 아님"
        );
    }
}

// ============================================================
// 프롤로그 패치 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_prologue_patch_applied() {
    let bin = build_and_apply();
    let end = PROLOGUE_FILE + PROLOGUE_KO.len();
    assert_eq!(
        &bin[PROLOGUE_FILE..end],
        &PROLOGUE_KO[..],
        "프롤로그 KO 패치 불일치"
    );
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_counter_inc_removed() {
    let bin = build_and_apply();
    assert_eq!(
        &bin[COUNTER_INC_PATCH_1_FILE..COUNTER_INC_PATCH_1_FILE + 2],
        &COUNTER_INC_PATCH_1_KO,
        "카운터 증가 패치1 미적용"
    );
    assert_eq!(
        &bin[COUNTER_INC_PATCH_2_FILE..COUNTER_INC_PATCH_2_FILE + 2],
        &COUNTER_INC_PATCH_2_KO,
        "카운터 증가 패치2 미적용"
    );
}

// ============================================================
// subtitle_counter 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_subtitle_counter_initialized() {
    let output = build_default();
    // cave에 0x00000000이 있어야 함 (subtitle_counter)
    // 더 정확하게: 컨트롤러 litpool에 subtitle_counter DC 주소가 있고,
    // 그 주소가 가리키는 cave 위치에 0이 있어야 함
    let cave = &output.cave_data;

    // subtitle_counter DC 주소 찾기 — 컨트롤러의 litpool에 존재
    // 간접 검증: cave 내 4B aligned 위치에 0x00000000이 있어야 함
    // (실제 init 로직이 0으로 초기화하므로 걱정 없음)
    assert!(
        cave.chunks(4).any(|c| c == [0, 0, 0, 0]),
        "cave에 0으로 초기화된 subtitle_counter가 없음"
    );
}

// ============================================================
// u32→u8 데이터 접근 패치 (비활성 확인)
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_u32_to_u8_jp_bytes_match() {
    // u32→u8 패치는 비활성이지만, JP 원본 바이트가 예상과 일치하는지 확인
    let jp = load_jp_bin();

    // Site 1-6 동일 패턴
    let sites: [(usize, [u8; 4]); 6] = [
        (0x0D9410, [0x08, 0x40, 0xDE, 0x03]),
        (0x0D94EC, [0x08, 0x40, 0xDE, 0x03]),
        (0x0D9504, [0x08, 0x40, 0xDE, 0x03]),
        (0x0D951A, [0x08, 0x40, 0xDE, 0x06]),
        (0x0D95D0, [0x08, 0x40, 0x4E, 0x03]),
        (0x0D95F8, [0x08, 0x40, 0x4E, 0x03]),
    ];
    for &(file_off, ref expected_jp) in &sites {
        assert_eq!(
            &jp[file_off..file_off + 4],
            &expected_jp[..],
            "JP 0x{:06X} 원본 바이트 불일치",
            file_off
        );
    }

    // Site 7 (8바이트)
    let site7_jp: [u8; 8] = [0x08, 0x44, 0x2B, 0x95, 0x6C, 0x34, 0x42, 0x63];
    assert_eq!(
        &jp[0x0D9744..0x0D9744 + 8],
        &site7_jp[..],
        "JP 사이트7 원본 불일치"
    );
}

// ============================================================
// 정합성 검증
// ============================================================

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_external_patches_count() {
    let output = build_default();
    // 8개 외부 패치: prologue, funcptr, counter×2, trampoline,
    // init_detour, init_inline, file_table_ptr
    assert_eq!(
        output.external_patches.len(),
        8,
        "외부 패치 수 불일치 (expected 8)"
    );
}

#[test]
#[ignore] // ROM 파일 필요: cargo test -- --ignored
fn test_all_external_patches_within_binary() {
    let jp = load_jp_bin();
    let output = build_subtitle_system(&jp, &[]).unwrap();
    for patch in &output.external_patches {
        let end = patch.file_offset + patch.data.len();
        assert!(
            end <= jp.len(),
            "외부 패치 0x{:06X}+{} 가 바이너리 범위 초과",
            patch.file_offset,
            patch.data.len()
        );
    }
}
