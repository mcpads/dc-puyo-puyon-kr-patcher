use super::*;

#[test]
fn test_branch_target_bt() {
    let inst = Instruction {
        opcode: 0x8902,
        kind: InstructionKind::Bt { disp: 2 },
        flow: FlowKind::ConditionalBranch,
    };
    assert_eq!(inst.branch_target(0x1000), Some(0x1008));
}

#[test]
fn test_literal_pool_addr() {
    let inst = Instruction {
        opcode: 0xD102,
        kind: InstructionKind::MovLPcRel { disp: 2, rn: Reg(1) },
        flow: FlowKind::Normal,
    };
    // (0x1000 & 0xFFFFFFFC) + 4 + 2*4 = 0x100C
    assert_eq!(inst.literal_pool_addr(0x1000), Some(0x100C));
}

#[test]
fn test_freg_display() {
    assert_eq!(format!("{}", FReg(0)), "FR0");
    assert_eq!(format!("{}", FReg(15)), "FR15");
}
