use super::*;
use crate::disasm::address::{AddressSpace, MemoryRegion};
use crate::disasm::linear::disassemble_linear;

/// 테스트 헬퍼: 옵코드 배열로 AddressSpace + DisasmLine 생성.
fn setup(opcodes: &[u16]) -> (AddressSpace, Vec<crate::disasm::linear::DisasmLine>) {
    let base: u32 = 0x0C000000;
    let mut data = Vec::new();
    for &op in opcodes {
        data.extend_from_slice(&op.to_le_bytes());
    }
    // 리터럴풀 영역을 위해 여유 공간 추가 (32바이트)
    data.resize(data.len() + 32, 0);
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", base, data));
    let end = base + (opcodes.len() as u32) * 2;
    let lines = disassemble_linear(&space, base, end);
    (space, lines)
}

/// 리터럴풀 값을 포함하는 테스트 헬퍼.
fn setup_with_pool(opcodes: &[u16], pool_offset: usize, pool_bytes: &[u8]) -> (AddressSpace, Vec<crate::disasm::linear::DisasmLine>) {
    let base: u32 = 0x0C000000;
    let mut data = Vec::new();
    for &op in opcodes {
        data.extend_from_slice(&op.to_le_bytes());
    }
    // pool_offset 위치까지 패딩
    if data.len() < pool_offset {
        data.resize(pool_offset, 0);
    }
    data.extend_from_slice(pool_bytes);
    // 여유 공간
    data.resize(data.len() + 32, 0);
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", base, data));
    let end = base + (opcodes.len() as u32) * 2;
    let lines = disassemble_linear(&space, base, end);
    (space, lines)
}

#[test]
fn test_mov_imm_tracking() {
    // MOV #16, R4 → 0xE410
    let (space, lines) = setup(&[0xE410]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000000).unwrap();
    assert_eq!(state.get(4), RegValue::Known(16));
}

#[test]
fn test_mov_imm_negative() {
    // MOV #-1, R0 → 0xE0FF (imm = 0xFF = -1 as i8)
    let (space, lines) = setup(&[0xE0FF]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000000).unwrap();
    assert_eq!(state.get(0), RegValue::Known(0xFFFFFFFF));
}

#[test]
fn test_shll2_propagation() {
    // MOV #16, R4 → 0xE410
    // SHLL2 R4   → 0x4408
    let (space, lines) = setup(&[0xE410, 0x4408]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(4), RegValue::Known(64));
}

#[test]
fn test_add_imm_propagation() {
    // MOV #10, R5 → 0xE50A
    // ADD #5, R5  → 0x7505
    let (space, lines) = setup(&[0xE50A, 0x7505]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(5), RegValue::Known(15));
}

#[test]
fn test_literal_pool_load() {
    // MOV.L @(0,PC), R3 → 0xD300
    // PC = 0x0C000000, pool addr = (PC & ~3) + 4 + 0*4 = 0x0C000004
    // 리터럴풀 오프셋 4에 값 0x12345678 배치
    let pool_value: u32 = 0x12345678;
    let (space, lines) = setup_with_pool(
        &[0xD300],
        4,  // 오프셋 4 (바이트)
        &pool_value.to_le_bytes(),
    );
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000000).unwrap();
    assert_eq!(state.get(3), RegValue::Known(0x12345678));
}

#[test]
fn test_unknown_after_reg_add() {
    // MOV #10, R4 → 0xE40A
    // ADD R5, R4  → 0x345C  (ADD Rm,Rn: 0x3nmc where c=0xC)
    // R5는 Unknown이므로 결과도 Unknown
    let (space, lines) = setup(&[0xE40A, 0x345C]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(4), RegValue::Unknown);
}

#[test]
fn test_mov_reg_propagation() {
    // MOV #42, R3 → 0xE32A
    // MOV R3, R7  → 0x6373 (MOV Rm,Rn: 0x6nm3)
    let (space, lines) = setup(&[0xE32A, 0x6733]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(7), RegValue::Known(42));
    assert_eq!(state.get(3), RegValue::Known(42));
}

#[test]
fn test_sub_propagation() {
    // MOV #20, R4 → 0xE414
    // MOV #5, R5  → 0xE505
    // SUB R5, R4  → 0x3458  (SUB Rm,Rn: 0x3nm8)
    // R4 = 20 - 5 = 15
    let (space, lines) = setup(&[0xE414, 0xE505, 0x3458]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000004).unwrap();
    assert_eq!(state.get(4), RegValue::Known(15));
}

#[test]
fn test_and_or_xor() {
    // MOV #0xFF, R1 → 0xE1FF (= -1 → 0xFFFFFFFF)
    // MOV #0x0F, R2 → 0xE20F
    // AND R2, R1    → 0x2129 (AND Rm,Rn: 0x2nm9)
    // R1 = 0xFFFFFFFF & 0x0F = 0x0F
    let (space, lines) = setup(&[0xE1FF, 0xE20F, 0x2129]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000004).unwrap();
    assert_eq!(state.get(1), RegValue::Known(0x0F));
}

#[test]
fn test_neg() {
    // MOV #5, R3  → 0xE305
    // NEG R3, R4  → 0x600B  (NEG Rm,Rn: 0x6nmB) → NEG R0,R0...
    // 수정: NEG Rm,Rn: 0x6nm3? 아니, 그건 MOV
    // NEG: 0x600B format: 6nnn where nnn=nmB
    // NEG R3, R4 = 0x643B
    let (space, lines) = setup(&[0xE305, 0x643B]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(4), RegValue::Known((-5i32) as u32));
}

#[test]
fn test_extsb() {
    // MOV #0x80, R2 → 0xE280 (imm=0x80=-128 → 0xFFFFFF80)
    // EXTU.B R2, R3 → 0x6C (EXTU.B Rm,Rn: 0x6nmC) → 0x632C
    // R3 = 0xFFFFFF80 & 0xFF = 0x80
    let (space, lines) = setup(&[0xE280, 0x632C]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(3), RegValue::Known(0x80));
}

#[test]
fn test_dt() {
    // MOV #10, R6 → 0xE60A
    // DT R6       → 0x4610 (DT Rn: 0x4n10)
    // R6 = 10 - 1 = 9
    let (space, lines) = setup(&[0xE60A, 0x4610]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(6), RegValue::Known(9));
}

#[test]
fn test_not() {
    // MOV #0, R1 → 0xE100
    // NOT R1, R2 → 0x6217 (NOT Rm,Rn: 0x6nm7)
    // R2 = !0 = 0xFFFFFFFF
    let (space, lines) = setup(&[0xE100, 0x6217]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(2), RegValue::Known(0xFFFFFFFF));
}

#[test]
fn test_shll16_shlr16() {
    // MOV #1, R0  → 0xE001
    // SHLL16 R0   → 0x4028 (SHLL16 Rn: 0x4n28)
    // R0 = 0x00010000
    let (space, lines) = setup(&[0xE001, 0x4028]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000002).unwrap();
    assert_eq!(state.get(0), RegValue::Known(0x00010000));
}

#[test]
fn test_format_reg_state_empty() {
    let state = RegState::new();
    assert_eq!(format_reg_state(&state), "");
}

#[test]
fn test_format_reg_state_mixed() {
    let mut state = RegState::new();
    state.set(4, RegValue::Known(16));
    state.set(5, RegValue::Known(0x0EDE8C));
    let s = format_reg_state(&state);
    assert!(s.contains("R4=16"));
    assert!(s.contains("R5=0x0EDE8C"));
    assert!(s.starts_with("; "));
}

#[test]
fn test_format_reg_state_negative_small() {
    // -1 = 0xFFFFFFFF → 큰 값이므로 hex 출력
    let mut state = RegState::new();
    state.set(0, RegValue::Known(0xFFFFFFFF));
    let s = format_reg_state(&state);
    assert!(s.contains("R0=0x"));
}

#[test]
fn test_mov_w_pc_rel() {
    // MOV.W @(0,PC), R1 → 0x9100
    // PC = 0x0C000000, pool addr = PC + 4 + 0*2 = 0x0C000004
    // 리터럴풀 오프셋 4에 값 0x8000 (부호 확장 → 0xFFFF8000) 배치
    let pool_value: u16 = 0x8000;
    let (space, lines) = setup_with_pool(
        &[0x9100],
        4,
        &pool_value.to_le_bytes(),
    );
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000000).unwrap();
    // 0x8000 부호 확장 = 0xFFFF8000
    assert_eq!(state.get(1), RegValue::Known(0xFFFF8000));
}

#[test]
fn test_add_two_known_regs() {
    // MOV #10, R4 → 0xE40A
    // MOV #20, R5 → 0xE514
    // ADD R5, R4  → 0x345C (ADD Rm,Rn: 0x3nmc)
    // R4 = 10 + 20 = 30
    let (space, lines) = setup(&[0xE40A, 0xE514, 0x345C]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000004).unwrap();
    assert_eq!(state.get(4), RegValue::Known(30));
}

#[test]
fn test_chain_operations() {
    // MOV #2, R0   → 0xE002
    // SHLL2 R0     → 0x4008  (R0 = 8)
    // SHLL8 R0     → 0x4018  (R0 = 0x800)
    // ADD #1, R0   → 0x7001  (R0 = 0x801)
    let (space, lines) = setup(&[0xE002, 0x4008, 0x4018, 0x7001]);
    let result = analyze_dataflow(&lines, &space);
    let state = result.get(&0x0C000006).unwrap();
    assert_eq!(state.get(0), RegValue::Known(0x801));
}
