//! 오프닝 자막 시스템 불변 상수.
//!
//! ROM 주소, FSM 바이트 데이터, KO 데이터 테이블, 외부 패치 사이트.
//! CaveBuilder가 레이아웃 오프셋을 자동 계산하므로,
//! `OP_FSM_OFF`, `OP_LITPOOL_OFF` 등 수동 오프셋 상수는 제거됨.

// ============================================================
// 코드 케이브 — DC 0x8C1C6450 (파일 0x1B6450), 7280B 0xFF 패딩
// ============================================================
pub const CODE_CAVE_DC: u32 = 0x8C1C_6450;
pub const CODE_CAVE_FILE: usize = 0x1B_6450;
pub const CODE_CAVE_SIZE: usize = 7280;

// ============================================================
// 트램폴린 사이트 (JP 바이너리 NOP 24B 패딩)
// ============================================================
pub const TRAMPOLINE_FILE: usize = 0x0D_8948;
pub const TRAMPOLINE_RETURN_DC: u32 = 0x8C0E_8954;
pub const TRAMPOLINE_NOP_SIZE: usize = 24;

// ============================================================
// 프롤로그 재구성 패치 (0x89B4~0x89DE)
// ============================================================
pub const PROLOGUE_FILE: usize = 0x0D_89B4;

#[rustfmt::skip]
pub const PROLOGUE_JP: [u8; 42] = [
    // 0x89B4: 패딩 (6 × 0x0900 — 실행되지 않음, 함수 진입점은 0x89C0)
    0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09,
    // 0x89C0: push R14 / MOV #120,R0 / push R13 / MOV #0,R14
    0xE6, 0x2F, 0x78, 0xE0, 0xD6, 0x2F, 0x00, 0xEE,
    // 0x89C8: push R12 / push R11 / MOV.L @(52,PC),R5 → 0x8A04 (=0x8C31FAE4) / push R10
    0xC6, 0x2F, 0xB6, 0x2F, 0x0D, 0xD5, 0xA6, 0x2F,
    // 0x89D0: MOV #8,R10 / push R9 / MOV R4,R9 / push R8
    0x08, 0xEA, 0x96, 0x2F, 0x43, 0x69, 0x86, 0x2F,
    // 0x89D8: STS.L PR,@-R15 / MOV.L @R5,R3 / MOV.L @(44,PC),R13 → 0x8A0C (=0x8C31FAE0)
    0x22, 0x4F, 0x52, 0x63, 0x0B, 0xDD,
];

#[rustfmt::skip]
pub const PROLOGUE_KO: [u8; 42] = [
    // 0x89B4: FFFF FFFF 센티넬 (자막 카운터 초기 상태 표시)
    0xFF, 0xFF, 0xFF, 0xFF,
    // 0x89B8: NOP ×4 (패딩 — 함수 진입점은 0x89C0 유지, EN 방식)
    0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
    // 0x89C0: push R14 (JP 원본 진입점과 동일!)
    0xE6, 0x2F,
    // 0x89C2: push R13 / push R12 / push R11
    0xD6, 0x2F, 0xC6, 0x2F, 0xB6, 0x2F,
    // 0x89C8: push R10 / push R9
    0xA6, 0x2F, 0x96, 0x2F,
    // 0x89CC: MOV R4,R9 / push R8
    0x43, 0x69, 0x86, 0x2F,
    // 0x89D0: STS.L PR,@-R15
    0x22, 0x4F,
    // 0x89D2: BRA -71 (→ 0x8C0E8948 트램폴린)
    0xB9, 0xAF,
    // 0x89D4: NOP (delay slot) — 트램폴린 복귀 → 0x89D6
    0x09, 0x00,
    // 0x89D6: MOV #8,R10  (트램폴린 복귀 후 계속)
    0x08, 0xEA,
    // 0x89D8: MOV #0,R14
    0x00, 0xEE,
    // 0x89DA: MOV #120,R0
    0x78, 0xE0,
    // 0x89DC: MOV.L @(11,PC),R13 → litpool 0x8A0C (=0x8C31FAE0)
    0x0B, 0xDD,
];

// ============================================================
// 프롤로그 함수 포인터 — 진입점 0x89C0 유지 (EN 방식)
// ============================================================
/// sub_8C0E8D68 리터럴풀 — 콜백 함수 포인터
/// JP/EN 모두 0x89C0을 사용. KO도 동일하게 유지하여 호환성 확보.
pub const PROLOGUE_FUNCPTR_FILE: usize = 0x0D_8DC0;
pub const PROLOGUE_FUNCPTR_JP: [u8; 4] = [0xC0, 0x89, 0x0E, 0x8C]; // 0x8C0E89C0 LE
pub const PROLOGUE_FUNCPTR_KO: [u8; 4] = [0xC0, 0x89, 0x0E, 0x8C]; // 0x8C0E89C0 LE (JP와 동일)

// ============================================================
// 프레임 카운터 중복 증가 제거
// ============================================================
pub const COUNTER_INC_PATCH_1_FILE: usize = 0x0D_89E0;
pub const COUNTER_INC_PATCH_1_JP: [u8; 2] = [0x01, 0x73]; // ADD #1,R3
pub const COUNTER_INC_PATCH_1_KO: [u8; 2] = [0x09, 0x00]; // NOP (프롤로그에서 MOV R4,R9 완료)

pub const COUNTER_INC_PATCH_2_FILE: usize = 0x0D_89E6;
pub const COUNTER_INC_PATCH_2_JP: [u8; 2] = [0x32, 0x25]; // MOV.L R3,@R5
pub const COUNTER_INC_PATCH_2_KO: [u8; 2] = [0x09, 0x00]; // NOP

// ============================================================
// 초기화 디투어 사이트 (EN 방식 인라인 디투어)
// ============================================================
/// 디투어 진입: BRA + NOP (4B, 원본 MOV.L R2/R1 대체)
pub const INIT_DETOUR_FILE: usize = 0x0D_8D6C;
/// 인라인 코드 영역: NOP 패딩 활용 (18B = 7명령어 + 1 litpool)
pub const INIT_INLINE_FILE: usize = 0x0D_8D8A;
#[allow(dead_code)]
pub const INIT_INLINE_SIZE: usize = 18;
/// init 디투어에서 원본 litpool R2/R1 값을 읽는 위치
pub const INIT_LITPOOL_R2_FILE: usize = 0x0D_8DBC;
pub const INIT_LITPOOL_R1_FILE: usize = 0x0D_8DB8;

/// init detour 진입: BRA +13 → 0x8D8A, NOP delay slot
#[rustfmt::skip]
pub const INIT_DETOUR_JP: [u8; 4] = [0x13, 0xD2, 0x12, 0xD1]; // MOV.L R2 / MOV.L R1
#[rustfmt::skip]
pub const INIT_DETOUR_KO: [u8; 4] = [0x0D, 0xA0, 0x09, 0x00]; // BRA +13 / NOP

// ============================================================
// 파일 로딩 테이블 외부 패치 사이트
// ============================================================
/// Table pointer 패치: litpool entry
pub const FILE_TABLE_PTR_FILE: usize = 0x0D8DAC;
/// JP 원본 테이블 소스 오프셋 (entry[0].status 시작)
pub const JP_FILE_TABLE_FILE: usize = 0x16E3CC;

// ============================================================
// 파일 로딩 테이블 구조 상수
// ============================================================
/// 엔트리 크기: 7 × u32 = 28B
pub const FILE_TABLE_ENTRY_SIZE: usize = 28;
/// JP 원본 엔트리 수
#[allow(dead_code)]
pub const FILE_TABLE_JP_COUNT: usize = 11;
// ============================================================
// entry[1-10] UV 데이터 + status
// ============================================================

/// entry[1-10] 각 엔트리의 {flags, tex_desc UV 리전 배열}
/// tex_desc UV 리전: {x_start, y_start, x_end, y_end}
pub const ENTRY_UV_DATA: [(u32, &[[u32; 4]]); 10] = [
    // entry[1] op4_ef: flags=2
    (2, &[[0, 0, 512, 368], [0, 424, 436, 504]]),
    // entry[2] opening1: flags=5 (512×1024)
    (
        5,
        &[
            [0, 0, 512, 736],
            [0, 736, 332, 812],
            [0, 824, 256, 876],
            [0, 884, 400, 936],
            [0, 960, 312, 1012],
        ],
    ),
    // entry[3] opening2: flags=3
    (
        3,
        &[[0, 0, 512, 368], [0, 368, 420, 448], [0, 456, 456, 512]],
    ),
    // entry[4] opening3: flags=3
    (
        3,
        &[[0, 0, 512, 368], [0, 368, 352, 424], [0, 428, 416, 508]],
    ),
    // entry[5] openin4a: flags=3
    (
        3,
        &[[0, 0, 512, 368], [0, 368, 464, 424], [0, 452, 348, 504]],
    ),
    // entry[6] openin4b: flags=3
    (
        3,
        &[[0, 0, 512, 368], [0, 368, 420, 424], [0, 452, 392, 504]],
    ),
    // entry[7] opening5: flags=2
    (2, &[[0, 0, 512, 368], [0, 368, 428, 448]]),
    // entry[8] opening6: flags=2
    (2, &[[0, 0, 512, 368], [0, 368, 428, 448]]),
    // entry[9] opening7: flags=2
    (2, &[[0, 0, 512, 368], [0, 368, 392, 448]]),
    // entry[10] opening8: flags=2
    (2, &[[0, 0, 512, 368], [0, 368, 368, 448]]),
];

/// entry[1-10] status 초기화 (기본값)
#[rustfmt::skip]
pub const EN_ENTRY_STATUS: [&[u8]; 10] = [
    // entry[1] op4_ef (flags=2)
    &[0x00,0x00,0x00,0x00, 0xD9,0x00,0x26,0x00],
    // entry[2] opening1 (flags=5)
    &[0x00,0x00,0x00,0x00, 0xA5,0x00,0x25,0x00, 0x7E,0x00,0x19,0x00, 0xC7,0x00,0x1A,0x00, 0x9A,0x00,0x19,0x00],
    // entry[3] opening2 (flags=3)
    &[0x00,0x00,0x00,0x00, 0xD1,0x00,0x27,0x00, 0xE4,0x00,0x1A,0x00],
    // entry[4] opening3 (flags=3)
    &[0x00,0x00,0x00,0x00, 0xB0,0x00,0x1A,0x00, 0xCF,0x00,0x27,0x00],
    // entry[5] openin4a (flags=3)
    &[0x00,0x00,0x00,0x00, 0xE6,0x00,0x1A,0x00, 0xAC,0x00,0x1A,0x00],
    // entry[6] openin4b (flags=3)
    &[0x00,0x00,0x00,0x00, 0xD1,0x00,0x1A,0x00, 0xC2,0x00,0x19,0x00],
    // entry[7] opening5 (flags=2)
    &[0x00,0x00,0x00,0x00, 0xD5,0x00,0x27,0x00],
    // entry[8] opening6 (flags=2)
    &[0x00,0x00,0x00,0x00, 0xD4,0x00,0x27,0x00],
    // entry[9] opening7 (flags=2)
    &[0x00,0x00,0x00,0x00, 0xC4,0x00,0x27,0x00],
    // entry[10] opening8 (flags=2)
    &[0x00,0x00,0x00,0x00, 0xB6,0x00,0x28,0x00],
];

// ============================================================
// FSM 좌표 테이블
// ============================================================

/// FSM 좌표 엔트리 수
pub const FSM_COORDS_COUNT: usize = 21;
/// FSM 좌표 기본값 (x=321, y=414) — 21개 모두 동일
pub const FSM_COORDS_DEFAULT: (u16, u16) = (321, 414);

// ============================================================
// KO Per-scene 타이밍 (불변 기준값 — strip 수에 따라 동적 확장)
// ============================================================

/// Per-scene 스폰 프레임 (10개 씬)
pub const SCENE_SPAWN_FRAMES: [u16; 10] = [
    138,  // opening1
    1556, // opening2
    2200, // opening3
    2734, // openin4a
    3300, // openin4b
    4056, // opening5
    4332, // op4_ef
    4670, // opening6
    5418, // opening7
    5776, // opening8
];

/// Per-scene dismiss 프레임 (10개 씬)
pub const SCENE_DISMISS_FRAMES: [u16; 10] = [
    1496, // opening1
    2140, // opening2
    2674, // opening3
    3240, // openin4a
    3996, // openin4b
    4272, // opening5
    4610, // op4_ef
    5358, // opening6
    5716, // opening7
    6016, // opening8
];

/// Per-scene texture ID (file table entry index, scene_map에 사용)
pub const SCENE_TEXTURE_IDS: [u8; 10] = [
    0x02, // opening1 → entry[2]
    0x03, // opening2 → entry[3]
    0x04, // opening3 → entry[4]
    0x05, // openin4a → entry[5]
    0x06, // openin4b → entry[6]
    0x07, // opening5 → entry[7]
    0x01, // op4_ef → entry[1]
    0x08, // opening6 → entry[8]
    0x09, // opening7 → entry[9]
    0x0A, // opening8 → entry[10]
];

/// Per-scene 이름 (BakeResult 매칭용, 시간순)
pub const SCENE_ORDER: [&str; 10] = [
    "opening1", "opening2", "opening3", "openin4a", "openin4b",
    "opening5", "op4_ef", "opening6", "opening7", "opening8",
];

/// FSM 테이블 최대 엔트리 수
pub const MAX_TABLE_ENTRIES: usize = 22;

// ============================================================
// 외부 함수 주소 (불변)
// ============================================================
pub const FN_TASK_SPAWN: u32 = 0x8C01_7B1E;
pub const FRAME_COUNTER_RAM: u32 = 0x8C31_FAE4;

// ============================================================
// 오프닝 텍스처 이름 → file table entry 인덱스
// ============================================================
pub const OPENING_ENTRY_MAP: [(&str, usize); 10] = [
    ("op4_ef", 1),
    ("opening1", 2),
    ("opening2", 3),
    ("opening3", 4),
    ("openin4a", 5),
    ("openin4b", 6),
    ("opening5", 7),
    ("opening6", 8),
    ("opening7", 9),
    ("opening8", 10),
];
