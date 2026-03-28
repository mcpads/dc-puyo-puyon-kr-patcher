use super::*;

#[test]
fn simple_nop_rts() {
    let mut a = Assembler::new(0x8C010000);
    a.nop();
    a.emit(InstructionKind::Rts);
    a.nop();
    let code = a.finalize().unwrap();
    assert_eq!(code, &[0x09, 0x00, 0x0B, 0x00, 0x09, 0x00]);
}

#[test]
fn branch_forward_bf() {
    let mut a = Assembler::new(0x8C010000);
    a.bf("skip");
    a.nop();
    a.label("skip");
    a.emit(InstructionKind::Rts);
    a.nop();
    let code = a.finalize().unwrap();
    // BF disp=0: target = PC+4+0*2 = offset 4 = "skip"
    assert_eq!(code[0..2], 0x8B00u16.to_le_bytes());
}

#[test]
fn branch_backward_bra() {
    let mut a = Assembler::new(0x8C010000);
    a.label("loop");
    a.nop();
    a.bra("loop");
    a.nop(); // delay slot
    let code = a.finalize().unwrap();
    // BRA disp: target=0, pc=2, disp=(0-(2+4))/2 = -3
    let bra_word = u16::from_le_bytes([code[2], code[3]]);
    assert_eq!(bra_word & 0xF000, 0xA000);
    let disp = (bra_word & 0x0FFF) as i16;
    let disp = if disp & 0x800 != 0 { disp | !0xFFF } else { disp };
    assert_eq!(disp, -3);
}

#[test]
fn literal_pool_auto_placement() {
    let mut a = Assembler::new(0x8C010000);
    a.mov_l_pool(0xDEADBEEF, Reg(5));
    a.emit(InstructionKind::Rts);
    a.nop();
    let code = a.finalize().unwrap();
    // 3 instructions (6B) + 2B padding + 4B literal = 12B
    assert!(code.len() >= 10);
    // 리터럴 값이 코드 끝에 존재
    let last4 = &code[code.len() - 4..];
    assert_eq!(last4, &0xDEADBEEFu32.to_le_bytes());
}

#[test]
fn literal_pool_manual_placement() {
    let mut a = Assembler::new(0x8C010000);
    a.mov_l_pool(0x12345678, Reg(0));
    a.emit(InstructionKind::Rts);
    a.nop();
    a.emit_pool(); // 수동 배치
    let code = a.finalize().unwrap();
    // 리터럴 값 확인
    let literal_start = code.len() - 4;
    assert_eq!(&code[literal_start..], &0x12345678u32.to_le_bytes());
}

#[test]
fn bf_range_error() {
    let mut a = Assembler::new(0x8C010000);
    a.bf("far");
    for _ in 0..200 { a.nop(); }
    a.label("far");
    assert!(a.finalize().is_err());
}

#[test]
fn undefined_label_error() {
    let mut a = Assembler::new(0x8C010000);
    a.bra("nonexistent");
    a.nop();
    assert!(a.finalize().is_err());
}

#[test]
fn emit_raw_data() {
    let mut a = Assembler::new(0x8C010000);
    a.emit_u16_le(0x1234);
    a.emit_u32_le(0xAABBCCDD);
    a.emit_bytes(&[0xFF, 0x00]);
    let code = a.finalize().unwrap();
    assert_eq!(code, &[0x34, 0x12, 0xDD, 0xCC, 0xBB, 0xAA, 0xFF, 0x00]);
}

#[test]
fn multiple_distinct_literals() {
    let mut a = Assembler::new(0x8C010000);
    a.mov_l_pool(0xAAAAAAAA, Reg(0));
    a.mov_l_pool(0xBBBBBBBB, Reg(1));
    a.emit(InstructionKind::Rts);
    a.nop();
    let code = a.finalize().unwrap();
    // 두 리터럴이 모두 존재
    assert!(code.windows(4).any(|w| w == 0xAAAAAAAAu32.to_le_bytes()));
    assert!(code.windows(4).any(|w| w == 0xBBBBBBBBu32.to_le_bytes()));
}

#[test]
#[should_panic(expected = "중복 라벨")]
fn duplicate_label_panics() {
    let mut a = Assembler::new(0x8C010000);
    a.label("dup");
    a.nop();
    a.label("dup"); // should panic
}

#[test]
fn word_literal_pool_auto_placement() {
    let mut a = Assembler::new(0x8C010000);
    a.mov_w_pool(0x0138, Reg(0));
    a.emit(InstructionKind::Rts);
    a.nop();
    let code = a.finalize().unwrap();
    // 3 instructions (6B) + 2B padding (4-byte align for pool) + 2B word literal = 8B
    // 또는 6B + 2B literal = 8B (padding 불필요 시)
    // 워드 리터럴 값이 코드 끝에 존재
    let last2 = &code[code.len() - 2..];
    assert_eq!(last2, &0x0138u16.to_le_bytes());
    // MOV.W opcode 확인: 0x90XX (R0, disp=XX)
    let opcode = u16::from_le_bytes([code[0], code[1]]);
    assert_eq!(opcode & 0xFF00, 0x9000, "MOV.W @(disp,PC),R0 opcode 불일치");
}

#[test]
fn mixed_u32_and_u16_pool() {
    let mut a = Assembler::new(0x8C010000);
    a.mov_l_pool(0xDEADBEEF, Reg(1));
    a.mov_w_pool(0x4321, Reg(2));
    a.emit(InstructionKind::Rts);
    a.nop();
    let code = a.finalize().unwrap();
    // u32 리터럴이 u16 리터럴보다 앞에 배치
    assert!(code.windows(4).any(|w| w == 0xDEADBEEFu32.to_le_bytes()));
    assert!(code.windows(2).any(|w| w == 0x4321u16.to_le_bytes()));
    // u32 리터럴의 위치가 u16 리터럴보다 앞
    let pos32 = code.windows(4).position(|w| w == 0xDEADBEEFu32.to_le_bytes()).unwrap();
    let pos16 = code.windows(2).position(|w| w == 0x4321u16.to_le_bytes()).unwrap();
    assert!(pos32 < pos16, "u32 리터럴이 u16 리터럴보다 먼저 배치되어야 함");
}
