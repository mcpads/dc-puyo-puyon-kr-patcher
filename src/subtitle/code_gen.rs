//! SH-4 코드 생성: 트램폴린 + 컨트롤러 + 초기화 코드.

use crate::sh4::asm::Assembler;
use crate::sh4::encode::encode;
use crate::sh4::instruction::{InstructionKind, Reg};

/// KO 트램폴린 빌더 (12B 코드 + 8B 리턴 시퀀스 + 4B 리터럴풀 = 24B).
///
/// NOP 24B 패딩(0x8C0E8948)에 삽입.
/// JMP 기반 매 프레임 디투어: 프레임 카운터 증가 + 컨트롤러 호출.
pub fn build_trampoline_ko(controller_addr: u32) -> Vec<u8> {
    use InstructionKind::*;

    let r0 = Reg(0);
    let r3 = Reg(3);
    let r5 = Reg(5);

    let mut code = Vec::with_capacity(24);

    // === 트램폴린 진입 (0x8948, 12B) ===
    // disp = (0x8A04 - ((0x8948 & ~3) + 4)) / 4 = 46 = 0x2E
    code.extend_from_slice(&encode(&MovLPcRel { disp: 0x2E, rn: r5 }).to_le_bytes());
    code.extend_from_slice(&encode(&MovLLoad { rm: r5, rn: r3 }).to_le_bytes());
    code.extend_from_slice(&encode(&AddImm { imm: 1, rn: r3 }).to_le_bytes());
    // disp = (0x895C - ((0x894E & ~3) + 4)) / 4 = 3
    code.extend_from_slice(&encode(&MovLPcRel { disp: 3, rn: r0 }).to_le_bytes());
    code.extend_from_slice(&encode(&Jmp { rm: r0 }).to_le_bytes());
    code.extend_from_slice(&encode(&MovLStore { rm: r3, rn: r5 }).to_le_bytes());

    // === 복귀 시퀀스 (0x8954, 8B) ===
    // disp = (0x8A04 - ((0x8954 & ~3) + 4)) / 4 = 43 = 0x2B
    code.extend_from_slice(&encode(&MovLPcRel { disp: 0x2B, rn: r5 }).to_le_bytes());
    code.extend_from_slice(&encode(&MovLLoad { rm: r5, rn: r3 }).to_le_bytes());
    // disp = (0x89D2 - (0x8958 + 4)) / 2 = 59 = 0x3B
    code.extend_from_slice(&encode(&Bra { disp: 0x3B }).to_le_bytes());
    code.extend_from_slice(&encode(&Nop).to_le_bytes());

    // === 리터럴풀 (0x895C, 4B) ===
    code.extend_from_slice(&controller_addr.to_le_bytes());

    assert_eq!(code.len(), 24);
    code
}

/// KO 컨트롤러 빌더.
///
/// JMP로 호출되므로 JMP로 복귀 (JSR/RTS 아님).
/// 매 프레임 타이밍 체크 → FSM 엔티티 스폰 → JMP 트램폴린 복귀.
#[allow(clippy::too_many_arguments)]
pub fn build_controller(
    subtitle_counter_addr: u32,
    frame_counter_addr: u32,
    spawn_timing_addr: u32,
    fsm_callback_addr: u32,
    task_spawn_addr: u32,
    actor_subtitle_offset: u16,
    return_addr: u32,
    max_subtitles: i8,
) -> Vec<u8> {
    use InstructionKind::*;

    let r0 = Reg(0);
    let r2 = Reg(2);
    let r3 = Reg(3);
    let r4 = Reg(4);
    let r5 = Reg(5);
    let r13 = Reg(13);
    let r14 = Reg(14);
    let r15 = Reg(15);

    let mut a = Assembler::new(0); // base addr 무관

    // 프롤로그
    a.emit(StsLPr { rn: r15 });
    a.emit(MovLStorePreDec { rm: r14, rn: r15 });
    a.emit(MovLStorePreDec { rm: r13, rn: r15 });

    // 카운터 읽기
    a.mov_l_pool(subtitle_counter_addr, r14);
    a.emit(MovLLoad { rm: r14, rn: r13 });

    // 경계 검사
    a.emit(MovImm { imm: max_subtitles, rn: r0 });
    a.emit(CmpGe { rm: r0, rn: r13 });
    a.bt("done");

    // 프레임 카운터 읽기
    a.mov_l_pool(frame_counter_addr, r0);
    a.emit(MovLLoad { rm: r0, rn: r3 });

    // 스폰 타이밍 비교
    a.mov_l_pool(spawn_timing_addr, r0);
    a.emit(MovReg { rm: r13, rn: r2 });
    a.emit(Shll { rn: r2 });
    a.emit(Add { rm: r2, rn: r0 });
    a.emit(MovWLoad { rm: r0, rn: r0 });
    a.emit(CmpGe { rm: r0, rn: r3 });
    a.bf("done");

    // FSM 엔티티 스폰
    a.mov_l_pool(fsm_callback_addr, r4);
    a.mov_l_pool(task_spawn_addr, r0);
    a.emit(Jsr { rm: r0 });
    a.emit(MovImm { imm: 2, rn: r5 }); // delay slot: priority=2

    // 새 actor 초기화
    a.emit(MovReg { rm: r0, rn: r4 });
    a.emit(MovImm { imm: 0x78, rn: r0 });
    a.emit(MovImm { imm: 0, rn: r5 });
    a.emit(MovLR0StoreIndexed { rm: r5, rn: r4 });
    a.mov_w_pool(actor_subtitle_offset, r0);
    a.emit(MovLR0StoreIndexed { rm: r13, rn: r4 });

    // 카운터 증가
    a.emit(AddImm { imm: 1, rn: r13 });
    a.emit(MovLStore { rm: r13, rn: r14 });

    // done: JMP 복귀
    a.label("done");
    a.emit(MovLLoadPostInc { rm: r15, rn: r13 });
    a.emit(MovLLoadPostInc { rm: r15, rn: r14 });
    a.emit(LdsLPr { rm: r15 });
    a.mov_l_pool(return_addr, r0);
    a.emit(Jmp { rm: r0 });
    a.nop();

    a.finalize().expect("컨트롤러 어셈블 실패")
}

/// FSM 콜백 코드 + 리터럴풀 생성.
///
/// actor 콜백으로 호출되어 4-상태 FSM을 실행:
/// - State 0 (INIT): 엔티티 초기화, 좌표/텍스처 설정, fn_transition 호출
/// - State 1 (RETREAT): actor[0x13C] += 2, fn_retreat 호출 (페이드아웃)
/// - State 2 (ACTIVE): dismiss_timing 체크, 초과 시 fn_transition
/// - State 3 (ADVANCE): actor[0x13C] -= 2, fn_advance 호출 (페이드인)
///
/// 반환: (코드+리터럴풀 바이트, 릴로케이션 오프셋 4개)
///
/// 릴로케이션 대상: coords, dismiss_timing, scene_map, scene_count 포인터.
/// 불변 엔트리는 생성 시 직접 배치.
pub fn build_fsm_callback() -> (Vec<u8>, FsmRelocOffsets) {
    use InstructionKind::*;

    let r0 = Reg(0); let r1 = Reg(1); let r2 = Reg(2); let r3 = Reg(3);
    let r4 = Reg(4); let r5 = Reg(5); let r6 = Reg(6);
    let r14 = Reg(14); let r15 = Reg(15);
    let fr3 = crate::sh4::instruction::FReg(3);
    let fr15 = crate::sh4::instruction::FReg(15);

    // 릴로케이션 플레이스홀더 (finalize 후 검색용 센티넬)
    const SENTINEL_COORDS: u32 = 0xDE_AD_00_01;
    const SENTINEL_DISMISS: u32 = 0xDE_AD_00_02;
    const SENTINEL_SCENE_MAP: u32 = 0xDE_AD_00_03;
    const SENTINEL_SCENE_COUNT: u32 = 0xDE_AD_00_04;

    // 불변 외부 함수 주소
    const FN_SETUP_SPRITE: u32 = 0x8C01_86F4;
    const FN_INIT_ENTITY: u32 = 0x8C07_CA00;
    const FN_TRANSITION: u32 = 0x8C0E_8604;
    const FN_ADVANCE: u32 = 0x8C0E_8660;
    const FN_RETREAT: u32 = 0x8C0E_85C8;
    const SPRITE_PARAM: u32 = 0xFFFF_B1EA; // -19990
    const FRAME_COUNTER: u32 = super::constants::FRAME_COUNTER_RAM;

    let mut a = Assembler::new(0);

    // ═══ 프롤로그 ═══
    a.emit(MovLStorePreDec { rm: r14, rn: r15 });    // push R14
    a.emit(FMovSStoreDec { frm: fr15, rn: r15 });  // push FR15
    a.emit(StsLPr { rn: r15 });                       // push PR
    a.emit(Fldi1 { frn: fr15 });                       // FR15 = 1.0
    a.emit(MovReg { rm: r4, rn: r14 });                // R14 = actor
    a.emit(MovImm { imm: 0x78, rn: r0 });             // state 필드 오프셋
    a.emit(MovLR0LoadIndexed { rm: r14, rn: r0 });     // R0 = actor[0x78] = state

    // ═══ 상태 디스패치 ═══
    a.emit(CmpEqImm { imm: 1 });                      // state == 1?
    a.bt("retreat");
    a.emit(CmpEqImm { imm: 3 });                      // state == 3?
    a.bt("advance");
    a.bra("default");
    a.nop();
    a.nop(); // 패딩
    a.nop();

    // ═══ 에필로그 ═══
    a.label("epilogue");
    a.emit(LdsLPr { rm: r15 });                        // pop PR
    a.emit(FMovSLoadInc { rm: r15, frn: fr15 });    // pop FR15
    a.emit(Rts);
    a.emit(MovLLoadPostInc { rm: r15, rn: r14 });     // delay slot: pop R14
    a.nop();

    // ═══ STATE 3: ADVANCE (페이드인 틱) ═══
    a.label("advance");
    a.mov_w_pool(0x013C, r0);                          // actor counter 오프셋
    a.emit(MovLR0LoadIndexed { rm: r14, rn: r3 });     // R3 = actor[0x13C]
    a.emit(AddImm { imm: -2, rn: r3 });               // R3 -= 2
    a.emit(MovLR0StoreIndexed { rm: r3, rn: r14 });    // actor[0x13C] = R3
    a.mov_l_pool(FN_ADVANCE, r0);
    a.emit(Jmp { rm: r0 });
    a.nop();

    // ═══ STATE 1: RETREAT (페이드아웃 틱) ═══
    a.label("retreat");
    a.mov_w_pool(0x013C, r0);
    a.emit(MovLR0LoadIndexed { rm: r14, rn: r3 });
    a.emit(AddImm { imm: 2, rn: r3 });
    a.emit(MovLR0StoreIndexed { rm: r3, rn: r14 });
    a.mov_l_pool(FN_RETREAT, r0);
    a.emit(Jmp { rm: r0 });
    a.nop();

    // ═══ STATE DEFAULT (0 또는 2) ═══
    a.label("default");
    a.mov_w_pool(0x0138, r1);                          // subtitle_index 오프셋
    a.emit(Add { rm: r1, rn: r4 });                    // R4 = actor + 0x138
    a.emit(MovLLoad { rm: r4, rn: r4 });               // R4 = actor[0x138] = subtitle_index
    a.emit(CmpEqImm { imm: 0 });                      // state == 0?
    a.bt("init");
    a.emit(CmpEqImm { imm: 2 });                      // state == 2?
    a.bf("epilogue");

    // ═══ STATE 2: ACTIVE (dismiss 체크) ═══
    a.label("active");
    a.mov_l_pool(SENTINEL_DISMISS, r0);                // dismiss_timing 포인터
    a.emit(Shll { rn: r4 });                           // R4 = idx * 2
    a.emit(MovWR0LoadIndexed { rm: r4, rn: r4 });      // R4 = dismiss_timing[idx]
    a.mov_l_pool(FRAME_COUNTER, r0);                   // &frame_counter
    a.emit(MovLLoad { rm: r0, rn: r0 });               // R0 = frame_counter
    a.emit(CmpGt { rm: r4, rn: r0 });                  // frame > dismiss?
    a.bf("epilogue");
    a.mov_l_pool(FN_TRANSITION, r0);
    a.emit(Jmp { rm: r0 });
    a.nop();
    a.nop();

    // ═══ STATE 0: INIT ═══
    a.label("init");
    a.mov_l_pool(FN_INIT_ENTITY, r3);
    a.emit(MovImm { imm: 10, rn: r5 });               // priority = 10
    a.emit(Jsr { rm: r3 });
    a.emit(MovReg { rm: r14, rn: r4 });                // delay slot: R4 = actor

    // actor 필드 초기화
    a.emit(MovImm { imm: 1, rn: r2 });
    a.emit(MovLDispStore { disp: 6, rm: r2, rn: r14 }); // actor[0x18] = 1 (display)
    a.emit(MovReg { rm: r14, rn: r3 });
    a.emit(AddImm { imm: 80, rn: r3 });               // R3 = actor + 0x50
    a.emit(FMovSStore { frm: fr15, rn: r3 });           // actor[0x50] = 1.0 (scale_x)
    a.emit(MovImm { imm: 84, rn: r0 });               // 0x54
    a.emit(FMovSStoreR0 { frm: fr15, rn: r14 });        // actor[0x54] = 1.0 (scale_y)
    a.emit(MovImm { imm: 48, rn: r0 });               // 0x30
    a.emit(Fldi0 { frn: fr3 });                        // FR3 = 0.0
    a.emit(FMovSStoreR0 { frm: fr3, rn: r14 });         // actor[0x30] = 0.0

    // subtitle_index 로드 + 스프라이트 파라미터 계산
    a.mov_w_pool(0x0138, r1);
    a.emit(MovReg { rm: r14, rn: r3 });
    a.emit(Add { rm: r1, rn: r3 });
    a.emit(MovLLoad { rm: r3, rn: r2 });               // R2 = subtitle_index
    a.mov_l_pool(SPRITE_PARAM, r0);                    // 0xFFFFB1EA
    a.emit(Add { rm: r2, rn: r0 });                    // R0 = idx + offset
    a.emit(LdsFpul { rm: r0 });                        // FPUL = R0
    a.emit(Fsts { frn: fr3 });                          // FRn = bitcast(FPUL) — FSTS는 비트 복사, int→float 변환 아님
    a.emit(MovImm { imm: 0x4C, rn: r0 });
    a.emit(FMovSStoreR0 { frm: fr3, rn: r14 });         // actor[0x4C] = float(idx+offset)

    // scene_map[idx], scene_count[idx] 로드
    a.mov_l_pool(SENTINEL_SCENE_MAP, r0);
    a.emit(Add { rm: r2, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r5 });               // R5 = scene_map[idx]
    a.mov_l_pool(SENTINEL_SCENE_COUNT, r0);
    a.emit(Add { rm: r2, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r6 });               // R6 = scene_count[idx]

    // coords[idx] 로드 + 위치 설정
    a.mov_l_pool(SENTINEL_COORDS, r0);
    a.emit(Shll2 { rn: r2 });                          // R2 = idx * 4
    a.emit(Add { rm: r2, rn: r0 });                    // R0 = &coords[idx]
    a.emit(MovWLoad { rm: r0, rn: r2 });               // R2 = coords[idx].x
    a.emit(LdsFpul { rm: r2 });
    a.emit(Fsts { frn: fr3 });                          // FR3 = float(x)
    a.emit(MovReg { rm: r14, rn: r4 });
    a.emit(AddImm { imm: 68, rn: r4 });               // R4 = actor + 0x44
    a.emit(FMovSStore { frm: fr3, rn: r4 });            // actor[0x44] = x
    a.emit(AddImm { imm: 2, rn: r0 });                // &coords[idx].y
    a.emit(MovWLoad { rm: r0, rn: r2 });               // R2 = coords[idx].y
    a.emit(LdsFpul { rm: r2 });
    a.emit(Fsts { frn: fr3 });                          // FR3 = float(y)
    a.emit(AddImm { imm: 4, rn: r4 });                // R4 = actor + 0x48
    a.emit(FMovSStore { frm: fr3, rn: r4 });            // actor[0x48] = y

    // fn_setup_sprite 호출
    a.mov_l_pool(FN_SETUP_SPRITE, r3);
    a.emit(Jsr { rm: r3 });
    a.emit(MovReg { rm: r14, rn: r4 });                // delay slot: R4 = actor

    // 카운터 초기화 + fn_transition
    a.mov_w_pool(0x013C, r0);
    a.emit(MovImm { imm: 0, rn: r2 });
    a.mov_l_pool(FN_TRANSITION, r1);
    a.emit(Jmp { rm: r1 });
    a.emit(MovLR0StoreIndexed { rm: r2, rn: r14 });   // delay slot: actor[0x13C] = 0
    a.nop();

    let code = a.finalize().expect("FSM 콜백 어셈블 실패");

    // 센티넬 검색으로 릴로케이션 오프셋 결정
    let find_sentinel = |sentinel: u32| -> usize {
        let sentinel_bytes = sentinel.to_le_bytes();
        code.windows(4)
            .position(|w| w == sentinel_bytes)
            .unwrap_or_else(|| panic!("FSM 센티넬 0x{:08X} 미발견", sentinel))
    };

    let offsets = FsmRelocOffsets {
        coords: find_sentinel(SENTINEL_COORDS),
        dismiss_timing: find_sentinel(SENTINEL_DISMISS),
        scene_map: find_sentinel(SENTINEL_SCENE_MAP),
        scene_count: find_sentinel(SENTINEL_SCENE_COUNT),
    };

    (code, offsets)
}

/// FSM 콜백 리터럴풀의 릴로케이션 오프셋.
pub struct FsmRelocOffsets {
    /// coords 테이블 포인터 오프셋 (코드 시작 기준)
    pub coords: usize,
    /// dismiss_timing 테이블 포인터 오프셋
    pub dismiss_timing: usize,
    /// scene_map 테이블 포인터 오프셋
    pub scene_map: usize,
    /// scene_count 테이블 포인터 오프셋
    pub scene_count: usize,
}

/// 초기화 코드 빌더 (자막 카운터 0 리셋 + 원본 litpool 복원 + 복귀).
pub fn build_init_code(
    init_cave_dc: u32,
    subtitle_ctr_dc: u32,
    orig_r2_value: u32,
    orig_r1_value: u32,
    return_dc: u32,
) -> Vec<u8> {
    let mut a = Assembler::new(init_cave_dc);
    a.mov_l_pool(subtitle_ctr_dc, Reg(0));
    a.emit(InstructionKind::MovImm { imm: 0, rn: Reg(3) });
    a.emit(InstructionKind::MovLStore { rm: Reg(3), rn: Reg(0) });
    a.mov_l_pool(orig_r2_value, Reg(2));
    a.mov_l_pool(orig_r1_value, Reg(1));
    a.mov_l_pool(return_dc, Reg(0));
    a.emit(InstructionKind::Jmp { rm: Reg(0) });
    a.nop();
    a.finalize().expect("초기화 코드 어셈블 실패")
}

