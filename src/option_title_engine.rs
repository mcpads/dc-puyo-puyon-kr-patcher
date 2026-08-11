//! OPTION 타이틀 렌더링 엔진 — SH-4 코드 생성.
//!
//! Assembler로 렌더링 엔진 SH-4 코드를 생성.
//!
//! ## 아키텍처
//!
//! 청크 0+1: SH-4 렌더링 엔진 (코드 + 자동 배치 리터럴풀)
//!
//! 리터럴풀 10개 엔트리:
//!   0-5: KO 코드 케이브 데이터 포인터 (가변)

//!   6-9: 공통 인프라 주소 (불변)

use anyhow::Result;

use crate::option_title::{
    META_OFFSET, META_CHARCOUNT, META_YPOS,
    PTR_TABLE_OFFSET, PERCHAR_X_OFFSET, PERCHAR_Y_OFFSET, PERCHAR_W_OFFSET,
};
use crate::sh4::ProgramAssembler;
use crate::sh4::{FloatRegister, Instruction, Register};

// ── 불변 인프라 주소 ──

/// 글로벌 스프라이트 포인터.
const GLOBAL_SPRITE_PTR: u32 = 0x8C13_27B0;
/// 스프라이트 할당자 (sub_8C017B1E).
const SPRITE_ALLOCATOR: u32 = 0x8C01_7B1E;
/// 렌더링 컨텍스트 포인터.
const RENDERING_CONTEXT: u32 = 0x8C0D_0048;
/// 공유 렌더링 서브루틴 (sub_8C0D0120).
const SUB_0120: u32 = 0x8C0D_0120;

// ── 엔진 코드 주소 ──

/// 렌더링 엔진 코드 시작 주소 (DC RAM).
const ENGINE_BASE: u32 = 0x8C0D_01CC;
/// 코드+리터럴풀 합산 범위 (0x0C01CC ~ 0x0C0338, 364B).
const ENGINE_TOTAL_SPAN: usize = 0x0C0338 - 0x0C01CC;

// ── JP 원본 검증 ──

/// JP 원본 청크 0 시작 16바이트 (패치 전 검증용).
#[allow(dead_code)]
const JP_CHUNK0_HEADER: [u8; 16] = [
    0xF8, 0x7F, 0x54, 0xC7, 0x55, 0xDC, 0x57, 0xD4,
    0x06, 0xE3, 0x55, 0xDE, 0x31, 0x1F, 0x08, 0xF3,
];

/// 타이틀 렌더링 엔진 SH-4 코드 생성.
///
/// 청크 0+1 (코드+리터럴풀)을 Assembler로 생성.
/// 리터럴풀은 Assembler가 자동 배치하므로 코드 뒤에 연속 배치된다.
///
/// 반환: 코드+리터럴풀 바이트 (최대 364B, 부족분은 NOP 패딩).
fn build_title_engine_code(ko_cave_ram: u32) -> Vec<u8> {
    use Instruction::*;

    let r0 = Register::R0;
    let r1 = Register::R1;
    let r2 = Register::R2;
    let r3 = Register::R3;
    let r4 = Register::R4;
    let r5 = Register::R5;
    let r6 = Register::R6;
    let r7 = Register::R7;
    let r11 = Register::R11;
    let r12 = Register::R12;
    let r13 = Register::R13;
    let r14 = Register::R14;
    let r15 = Register::R15;
    let fr4 = FloatRegister::new(4).expect("valid SH-4 float register");
    let fr5 = FloatRegister::new(5).expect("valid SH-4 float register");
    let fr15 = FloatRegister::new(15).expect("valid SH-4 float register");

    let mut a = ProgramAssembler::new(ENGINE_BASE);

    // ═══ ENTRY (0x01CC) ═══
    // Input: R0 = title_id * 100
    a.emit(AddImm { imm: -12, rn: r15 });   // allocate 3 locals
    a.emit(MovImm { imm: 0, rn: r1 });      // R1 = 0 (accumulator)
    a.emit(MovImm { imm: 0, rn: r2 });      // R2 = 0 (slot counter)

    // ── div_loop: title_id → slot 변환 ──
    a.label("div_loop");
    a.emit(CmpEq { rm: r0, rn: r1 });       // R0 == R1?
    a.bt("found");                           // match → found
    a.emit(AddImm { imm: 100, rn: r1 });    // R1 += 100
    a.emit(AddImm { imm: 1, rn: r2 });      // R2 += 1
    a.emit(MovImm { imm: 11, rn: r3 });
    a.emit(CmpEq { rm: r2, rn: r3 });       // R2 == 11? (overflow guard)
    a.bf("div_loop");                        // not done → loop

    // ── no match: clear global sprite ──
    a.nop();
    a.load_long_literal(GLOBAL_SPRITE_PTR, r0);     // pool[6]
    a.emit(MovImm { imm: 0, rn: r1 });
    a.emit(MovLStore { rm: r1, rn: r0 });    // [global_sprite_ptr] = NULL
    a.bra("end");
    a.nop();
    a.nop();
    a.nop();
    a.nop();

    // ── found: adjust slot for gap ──
    a.label("found");
    a.nop();
    a.emit(MovImm { imm: 5, rn: r1 });
    a.emit(CmpGe { rm: r1, rn: r2 });       // R2 >= 5?
    a.bf("no_adjust");
    a.emit(AddImm { imm: -1, rn: r2 });     // R2 -= 1 (skip gap)
    a.label("no_adjust");
    a.emit(MovReg { rm: r2, rn: r11 });      // R11 = final slot (0-9)
    // (ASM 생성에서는 NOP 패딩 불필요)

    // ═══ LOAD TITLE METADATA ═══
    a.load_long_literal(ko_cave_ram + META_YPOS as u32, r0); // pool[3] YPOS
    a.emit(MovReg { rm: r11, rn: r1 });
    a.emit(Shll { rn: r1 });                // R1 = slot * 2 (u16)
    a.emit(Add { rm: r1, rn: r0 });         // &YPOS[slot]
    a.emit(MovWLoad { rm: r0, rn: r0 });    // R0 = YPOS[slot]
    a.emit(LdsFpul { rm: r0 });
    a.emit(Float { frn: fr4 });              // FLOAT FPUL,FR4
    a.emit(FmovStore { frm: fr4, rn: r15 }); // [SP+0] = FR4
    a.nop();

    a.emit(MovImm { imm: -1, rn: r0 });
    a.emit(MovLDispStore { disp: 1, rm: r0, rn: r15 }); // [SP+4] = -1 (char_index)

    a.load_long_literal(ko_cave_ram + META_CHARCOUNT as u32, r0); // pool[2] CHARCOUNT
    a.emit(Add { rm: r11, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r0 });    // R0 = CHARCOUNT[slot]
    a.nop();
    a.emit(MovLDispStore { disp: 2, rm: r0, rn: r15 }); // [SP+8] = char_count
    a.bra("loop_check");
    a.emit(MovImm { imm: 0, rn: r12 });     // delay slot: R12 = NULL (first_sprite)

    // ═══ SUBROUTINE: load_x_advance (0x0234) ═══
    a.label("load_x_advance");
    a.load_long_literal(ko_cave_ram + META_OFFSET as u32, r0); // pool[4] X_ADVANCE
    a.emit(Add { rm: r11, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r0 });
    a.emit(LdsFpul { rm: r0 });
    a.emit(Float { frn: fr5 });              // FLOAT FPUL,FR5
    a.emit(Fadd { frm: fr5, frn: fr4 });    // FR4 += FR5
    a.emit(FmovStore { frm: fr4, rn: r15 }); // [SP+0] = FR4
    a.emit(Rts);
    a.nop();
    a.nop();

    // ═══ MAIN LOOP: PER-CHARACTER RENDERING ═══
    a.label("char_start");
    a.emit(MovImm { imm: 52, rn: r0 });
    a.emit(LdsFpul { rm: r0 });
    a.emit(Float { frn: fr5 });              // FLOAT FPUL,FR5 (52.0)

    a.emit(MovLDispLoad { disp: 1, rm: r15, rn: r1 }); // R1 = char_index
    a.emit(MovReg { rm: r11, rn: r2 });
    a.emit(Shll2 { rn: r2 });               // R2 = slot * 4 (u32 ptr stride)
    a.nop();

    // Load sprite index from secondary pointer table
    a.load_long_literal(ko_cave_ram + PTR_TABLE_OFFSET as u32, r7); // pool[0] SEC_PTR_TABLE
    a.emit(Add { rm: r2, rn: r7 });         // &SEC_PTR_TABLE[slot]
    a.emit(MovLLoad { rm: r7, rn: r7 });    // R7 = SEC_PTR_TABLE[slot]
    a.emit(Add { rm: r1, rn: r7 });         // &char_array[char_index]
    a.emit(MovBLoad { rm: r7, rn: r0 });    // R0 = sprite_index
    a.emit(MovReg { rm: r0, rn: r14 });     // R14 = sprite_index (saved)

    // Check for space separator
    a.emit(CmpEqImm { imm: 27 });           // R0 == 0x1B (space)?
    a.bt("handle_space");

    // Allocate sprite
    a.load_long_literal(RENDERING_CONTEXT, r4);     // pool[8] context
    a.load_long_literal(SPRITE_ALLOCATOR, r0);      // pool[7] allocator
    a.emit(Jsr { rm: r0 });                 // call sprite allocator
    a.emit(MovImm { imm: 0, rn: r5 });      // delay slot: R5 = 0
    a.emit(MovReg { rm: r0, rn: r13 });     // R13 = new_sprite_ptr

    // Set up registers for rendering
    a.emit(MovReg { rm: r14, rn: r7 });     // R7 = sprite_index
    a.emit(MovReg { rm: r12, rn: r5 });     // R5 = prev_sprite
    a.emit(MovReg { rm: r13, rn: r4 });     // R4 = new_sprite
    a.bra("load_perchar_x");
    a.nop();                                 // delay slot

    // ── load_perchar_y ──
    a.label("load_perchar_y");
    a.load_long_literal(ko_cave_ram + PERCHAR_Y_OFFSET as u32, r0); // pool[9] PERCHAR_Y
    a.emit(Add { rm: r7, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r0 });
    a.emit(LdsFpul { rm: r0 });
    a.emit(Float { frn: fr15 });             // FLOAT FPUL,FR15
    a.emit(Fadd { frm: fr15, frn: fr5 });   // FR5 += y_offset
    // (ASM 생성에서는 NOP 패딩 불필요)

    // BSR sub_8C0D0120 — 수동 displacement 계산
    let bsr_pc = a.next_instruction_address();
    let bsr_disp = ((SUB_0120 as i64) - (bsr_pc as i64 + 4)) / 2;
    a.emit(Bsr { disp: bsr_disp as i16 });
    a.emit(MovImm { imm: 1, rn: r6 });      // delay slot: R6 = 1

    // BSR update_width
    a.bsr("update_width");
    a.nop();                                 // delay slot

    // ── Link sprite chain ──
    a.emit(MovReg { rm: r12, rn: r0 });
    a.emit(CmpEqImm { imm: 0 });            // R12 == NULL?
    a.bf("skip_global_set");
    a.load_long_literal(GLOBAL_SPRITE_PTR, r0);     // pool[6]
    a.emit(MovLStore { rm: r13, rn: r0 });   // [global_sprite_ptr] = new_sprite

    a.label("skip_global_set");
    a.emit(MovReg { rm: r13, rn: r12 });     // R12 = R13 (prev = current)
    a.bra("dec_counter");
    // (ASM 생성에서는 NOP 패딩 불필요)

    // ═══ LOOP CHECK ═══
    a.label("loop_check");
    a.emit(MovLDispLoad { disp: 2, rm: r15, rn: r0 }); // R0 = remaining
    a.emit(CmpEqImm { imm: 0 });            // done?
    a.bt("end");
    a.emit(MovLDispLoad { disp: 1, rm: r15, rn: r0 }); // R0 = char_index
    a.emit(AddImm { imm: 1, rn: r0 });
    a.bra("char_start");
    a.emit(MovLDispStore { disp: 1, rm: r0, rn: r15 }); // delay slot: [SP+4] = R0

    // ── load_perchar_x ──
    a.label("load_perchar_x");
    a.load_long_literal(ko_cave_ram + PERCHAR_X_OFFSET as u32, r0); // pool[5] PERCHAR_X
    a.emit(Add { rm: r7, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r0 });
    a.emit(LdsFpul { rm: r0 });
    a.emit(Float { frn: fr15 });             // FLOAT FPUL,FR15
    a.emit(FmovLoad { rm: r15, frn: fr4 }); // FR4 = [SP+0]
    a.emit(Fadd { frm: fr15, frn: fr4 });   // FR4 += x_offset
    a.bra("load_perchar_y");
    a.emit(FmovStore { frm: fr4, rn: r15 }); // delay slot: [SP+0] = FR4

    // ── dec_counter + set link value ──
    a.label("dec_counter");
    a.emit(MovLDispLoad { disp: 2, rm: r15, rn: r0 }); // R0 = remaining
    a.emit(AddImm { imm: -1, rn: r0 });     // R0--
    a.emit(MovImm { imm: 6, rn: r1 });
    a.emit(MulU { rm: r0, rn: r1 });        // MACL = R0 * 6
    a.emit(StsMacl { rn: r1 });              // R1 = MACL
    a.emit(AddImm { imm: 124, rn: r13 });   // R13 → sprite->link_field
    a.emit(MovLStore { rm: r1, rn: r13 });   // sprite->link = remaining * 6
    // BRA → loop_check (원본에서는 NOP 패딩 경유, 여기서는 직접 점프)
    a.bra("loop_check");
    a.emit(MovLDispStore { disp: 2, rm: r0, rn: r15 }); // delay slot: [SP+8] = R0

    // ═══ SUBROUTINE: update_width (0x02E0) ═══
    a.label("update_width");
    a.load_long_literal(ko_cave_ram + PERCHAR_W_OFFSET as u32, r0); // pool[1] PERCHAR_W
    a.emit(Add { rm: r7, rn: r0 });
    a.emit(MovBLoad { rm: r0, rn: r0 });
    a.emit(LdsFpul { rm: r0 });
    a.emit(Float { frn: fr15 });             // FLOAT FPUL,FR15
    a.emit(FmovLoad { rm: r15, frn: fr4 }); // FR4 = [SP+0]
    a.bra("load_x_advance");
    a.emit(Fadd { frm: fr15, frn: fr4 });   // delay slot: FR4 += width

    // ── handle_space ──
    a.label("handle_space");
    a.bsr("update_width");
    a.emit(MovReg { rm: r0, rn: r7 });      // delay slot: R7 = sprite_index (27)
    a.bra("loop_check");
    a.nop();

    // ═══ END: EPILOGUE ═══
    a.label("end");
    a.emit(AddImm { imm: 12, rn: r15 });           // 스택 프레임 해제
    a.emit(LdsLPr { rm: r15 });                     // pop PR
    a.emit(FmovLoadPostInc { rm: r15, frn: fr15 });    // pop FR15
    a.emit(MovLLoadPostInc { rm: r15, rn: r11 });   // pop R11
    a.emit(MovLLoadPostInc { rm: r15, rn: r12 });   // pop R12
    a.emit(MovLLoadPostInc { rm: r15, rn: r13 });   // pop R13
    a.emit(Rts);
    a.emit(MovLLoadPostInc { rm: r15, rn: r14 });   // delay slot: pop R14
    a.nop();

    // 리터럴풀 자동 배치는 finalize()에서 처리

    a.finish().expect("타이틀 렌더링 엔진 어셈블 실패")
}

/// 타이틀 엔진 전체 패치 생성 (코드+리터럴풀 + BRA 리다이렉트 10개).
///
/// 반환: (file_offset, data) 쌍 11개.
/// - 코드+리터럴풀 (0x0C01CC, 최대 364B, NOP 패딩)
/// - BRA 리다이렉트 10개 (디스패처 점프 테이블 → 0x01C0)
///
/// CHUNK2-9 (JP 모드별 렌더링 함수 영역 0x0C0360~0x0C1200)는 패치하지 않음.
/// GDB 검증: 포즈 메뉴 포함 어떤 경로도 이 영역을 실행/참조하지 않음.
pub fn generate_title_engine_chunks(ko_cave_ram: u32) -> Result<Vec<(usize, Vec<u8>)>> {
    let mut chunks = Vec::new();

    // ── 청크 0+1: 코드 + 리터럴풀 ──
    let mut code = build_title_engine_code(ko_cave_ram);

    // 364B (ENGINE_TOTAL_SPAN)에 맞춰 NOP 패딩
    anyhow::ensure!(
        code.len() <= ENGINE_TOTAL_SPAN,
        "엔진 코드+풀 크기 초과: {}B > {}B",
        code.len(),
        ENGINE_TOTAL_SPAN,
    );
    while code.len() < ENGINE_TOTAL_SPAN {
        // NOP = 0x0009
        code.extend_from_slice(&0x0009u16.to_le_bytes());
    }
    // 정확히 맞추기 (홀수 바이트 방지)
    code.truncate(ENGINE_TOTAL_SPAN);
    chunks.push((0x0C01CC, code));

    // ── 모드 디스패처(sub_8C0D0FA2) BRA 리다이렉트 ──
    //
    // sub_0FA2는 R0(모드값)에 따라 모드별 JP 렌더링 함수로 BRA한다.
    // JP BRA 대상(0x0360, 0x0580, 0x0820 등)을 전부 KO 엔진(0x01CC)으로 변경.
    //
    // 디스패처 점프 테이블 (0x0C1060~0x0C1084):
    //   case 0   → 0x0FFE: BRA 0x01C0 → 0x01CC로 변경 (KO 엔진)
    //   case 100 → 0x1060: BRA 0x0580 → 0x01CC
    //   case 200 → 0x1064: BRA 0x06AA → 0x01CC
    //   case 300 → 0x1068: BRA 0x0820 → 0x01CC
    //   case 400 → 0x106C: BRA 0x0360 → 0x01CC
    //   case 600 → 0x1070: BRA 0x08EA → 0x01CC
    //   case 700 → 0x1074: BRA 0x0A60 → 0x01CC
    //   case 800 → 0x1078: BRA 0x0B8A → 0x01CC
    //   case 900 → 0x107C: BRA 0x0D00 → 0x01CC
    //   case 1000→ 0x1080: BRA 0x0E94 → 0x01CC
    //
    // BRA 인코딩: 1010 dddddddddddd, target = PC + 4 + disp × 2
    // 0x01C0 = JP 프롤로그 (push R14,R13,R12,R11,FR15,PR) → 0x01CC KO 엔진으로 fall-through
    // 디스패처 delay slot이 PR을 pop하므로, 0x01C0 프롤로그에서 PR push 시 올바른 리턴 주소 저장
    let ko_engine_dc = ENGINE_BASE - 12; // 0x8C0D01C0 (프롤로그 포함)
    let bra_addrs: &[usize] = &[
        0x0C0FFE, // case 0
        0x0C1060, // case 100
        0x0C1064, // case 200
        0x0C1068, // case 300
        0x0C106C, // case 400/500
        0x0C1070, // case 600
        0x0C1074, // case 700
        0x0C1078, // case 800
        0x0C107C, // case 900
        0x0C1080, // case 1000
    ];
    for &file_off in bra_addrs {
        let pc_dc = 0x8C01_0000u32 + file_off as u32;
        let disp = ((ko_engine_dc as i64) - (pc_dc as i64 + 4)) / 2;
        anyhow::ensure!(
            (-2048..=2047).contains(&disp),
            "BRA displacement 범위 초과: 0x{:06X} → 0x{:08X}, disp={}",
            file_off, ko_engine_dc, disp,
        );
        let opcode = 0xA000u16 | ((disp as u16) & 0x0FFF);
        chunks.push((file_off, opcode.to_le_bytes().to_vec()));
    }

    Ok(chunks)
}

/// JP 원본 청크 0 헤더를 검증.
#[allow(dead_code)]
pub fn verify_jp_chunk0_header(bin: &[u8]) -> Result<()> {
    let offset = 0x0C01CC;
    anyhow::ensure!(
        bin[offset..offset + JP_CHUNK0_HEADER.len()] == JP_CHUNK0_HEADER,
        "JP 청크 0 헤더 불일치 (0x{:06X}): 이미 패치되었거나 ROM이 다름",
        offset,
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::option_title::KO_CAVE_RAM;

    #[test]
    fn test_engine_code_fits() {
        let code = build_title_engine_code(KO_CAVE_RAM);
        assert!(
            code.len() <= ENGINE_TOTAL_SPAN,
            "코드+풀 크기 초과: {}B > {}B",
            code.len(),
            ENGINE_TOTAL_SPAN,
        );
    }

    #[test]
    fn test_engine_has_invariant_literals() {
        let code = build_title_engine_code(KO_CAVE_RAM);
        let find_u32 = |val: u32| -> bool {
            let bytes = val.to_le_bytes();
            code.windows(4).any(|w| w == bytes)
        };
        assert!(find_u32(GLOBAL_SPRITE_PTR), "GLOBAL_SPRITE_PTR 미발견");
        assert!(find_u32(SPRITE_ALLOCATOR), "SPRITE_ALLOCATOR 미발견");
        assert!(find_u32(RENDERING_CONTEXT), "RENDERING_CONTEXT 미발견");
    }

    #[test]
    fn test_engine_has_ko_cave_refs() {
        let code = build_title_engine_code(KO_CAVE_RAM);
        let find_u32 = |val: u32| -> bool {
            let bytes = val.to_le_bytes();
            code.windows(4).any(|w| w == bytes)
        };
        // KO 코드 케이브 주소 6개
        assert!(find_u32(KO_CAVE_RAM + PTR_TABLE_OFFSET as u32), "PTR_TABLE 미발견");
        assert!(find_u32(KO_CAVE_RAM + PERCHAR_W_OFFSET as u32), "PERCHAR_W 미발견");
        assert!(find_u32(KO_CAVE_RAM + META_CHARCOUNT as u32), "CHARCOUNT 미발견");
        assert!(find_u32(KO_CAVE_RAM + META_YPOS as u32), "YPOS 미발견");
        assert!(find_u32(KO_CAVE_RAM + META_OFFSET as u32), "X_ADVANCE 미발견");
        assert!(find_u32(KO_CAVE_RAM + PERCHAR_X_OFFSET as u32), "PERCHAR_X 미발견");
        assert!(find_u32(KO_CAVE_RAM + PERCHAR_Y_OFFSET as u32), "PERCHAR_Y 미발견");
    }

    #[test]
    fn test_engine_bsr_target() {
        let code = build_title_engine_code(KO_CAVE_RAM);
        // BSR 옵코드: 0xBxxx. 확인할 대상: sub_8C0D0120
        let mut found_bsr_0120 = false;
        for i in (0..code.len() - 1).step_by(2) {
            let opcode = u16::from_le_bytes([code[i], code[i + 1]]);
            if opcode & 0xF000 == 0xB000 {
                // BSR: disp = sign-extend 12-bit
                let raw = opcode & 0x0FFF;
                let disp = if raw & 0x800 != 0 {
                    (raw | 0xF000) as i16
                } else {
                    raw as i16
                };
                let pc = ENGINE_BASE + i as u32;
                let target = (pc as i64 + 4 + (disp as i64) * 2) as u32;
                if target == SUB_0120 {
                    found_bsr_0120 = true;
                }
            }
        }
        assert!(found_bsr_0120, "BSR sub_8C0D0120 미발견");
    }

    #[test]
    fn test_chunks_complete() {
        let chunks = generate_title_engine_chunks(KO_CAVE_RAM).unwrap();
        // 엔진 코드 1개 + BRA 리다이렉트 10개 = 11개
        assert_eq!(chunks.len(), 11, "엔진 + BRA 패치 수 불일치");
        assert_eq!(chunks[0].0, 0x0C01CC);
        assert_eq!(chunks[0].1.len(), ENGINE_TOTAL_SPAN);
        // BRA 패치는 각 2바이트 (SH-4 BRA opcode)
        for chunk in &chunks[1..] {
            assert_eq!(chunk.1.len(), 2, "BRA 패치 크기 검증");
            let opcode = u16::from_le_bytes([chunk.1[0], chunk.1[1]]);
            assert_eq!(opcode & 0xF000, 0xA000, "BRA opcode 검증: 0x{:04X}", opcode);
        }
    }
}
