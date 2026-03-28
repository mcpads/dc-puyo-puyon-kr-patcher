use super::*;

#[test]
fn test_decode_nop() {
    let inst = decode(0x0009);
    assert_eq!(inst.kind, InstructionKind::Nop);
}

#[test]
fn test_decode_mov_imm() {
    let inst = decode(0xE1FF);
    assert_eq!(inst.kind, InstructionKind::MovImm { imm: -1, rn: Reg(1) });
}

#[test]
fn test_decode_bra() {
    let inst = decode(0xA004);
    assert_eq!(inst.kind, InstructionKind::Bra { disp: 4 });
    assert_eq!(inst.flow, FlowKind::UnconditionalBranch);
}

#[test]
fn test_decode_fadd() {
    let inst = decode(0xF120); // FADD FR2, FR1
    assert_eq!(inst.kind, InstructionKind::Fadd { frm: FReg(2), frn: FReg(1) });
}

#[test]
fn test_decode_fmov() {
    let inst = decode(0xF12C); // FMOV FR2, FR1
    assert_eq!(inst.kind, InstructionKind::FMov { frm: FReg(2), frn: FReg(1) });
}

#[test]
fn test_decode_flds() {
    let inst = decode(0xF13D); // FLDS FR1, FPUL
    assert_eq!(inst.kind, InstructionKind::Flds { frm: FReg(1) });
}

#[test]
fn test_decode_fldi0() {
    let inst = decode(0xF18D); // FLDI0 FR1
    assert_eq!(inst.kind, InstructionKind::Fldi0 { frn: FReg(1) });
}

#[test]
fn test_decode_pref() {
    let inst = decode(0x0183); // PREF @R1
    assert_eq!(inst.kind, InstructionKind::Pref { rn: Reg(1) });
}

#[test]
fn test_decode_shad() {
    let inst = decode(0x412C); // SHAD R2, R1
    assert_eq!(inst.kind, InstructionKind::Shad { rm: Reg(2), rn: Reg(1) });
}

#[test]
fn test_decode_fschg() {
    let inst = decode(0xF3FD); // FSCHG
    assert_eq!(inst.kind, InstructionKind::Fschg);
}

#[test]
fn test_decode_frchg() {
    let inst = decode(0xFBFD); // FRCHG
    assert_eq!(inst.kind, InstructionKind::Frchg);
}

#[test]
fn test_decode_ftrv() {
    // FTRV XMTRX, FV0: 1111 00 01 1111 1101 = 0xF1FD
    let inst = decode(0xF1FD);
    assert_eq!(inst.kind, InstructionKind::Ftrv { fvn: FVReg(0) });

    // FTRV XMTRX, FV4: 0xF5FD (n=5, n>>2 = 1)
    let inst = decode(0xF5FD);
    assert_eq!(inst.kind, InstructionKind::Ftrv { fvn: FVReg(1) });

    // FTRV XMTRX, FV8: 0xF9FD
    let inst = decode(0xF9FD);
    assert_eq!(inst.kind, InstructionKind::Ftrv { fvn: FVReg(2) });

    // FTRV XMTRX, FV12: 0xFDFD
    let inst = decode(0xFDFD);
    assert_eq!(inst.kind, InstructionKind::Ftrv { fvn: FVReg(3) });
}

#[test]
fn test_decode_fipr() {
    // FIPR FV0, FV0: 1111 00 00 1110 1101 = 0xF0ED
    let inst = decode(0xF0ED);
    assert_eq!(inst.kind, InstructionKind::Fipr { fvm: FVReg(0), fvn: FVReg(0) });

    // FIPR FV4, FV8: n=0b1000=8, m=0xE → fvm = (8>>0)&3 = 0... wait
    // Actually: 1111 nnn0 mmm0 1101 → FIPR encoding
    // FIPR FV4, FV8: fvm=1(FV4), fvn=2(FV8)
    // nnn0 = fvn<<2 = 2<<2 = 8, mmm0 = fvm<<2 = 1<<2 = 4
    // But m field here is 0xE always for FIPR (bits 7-4 = 1110)
    // Re-reading: 1111nnn0mmm01101
    //   n field (bits 11-8) encodes: nnn0 where nnn = fvn bits
    //   m field (bits 7-4) encodes: mmm0 where mmm = fvm bits
    //   But d4 = 0xD, and m as extracted = (opcode>>4)&0xF
    // For FIPR FV0,FV0: opcode = F0ED → n=0, m=0xE, d4=0xD
    // bits 9-8 of opcode = 0 → fvm=0, bits 11-10 = 0 → fvn=0. Correct.
    // FIPR FV4,FV8: fvm=(opcode>>8)&3=?, fvn=(opcode>>10)&3=?
    // We want fvm=1, fvn=2 → bits 9-8 = 01, bits 11-10 = 10
    // n = bits 11-8 = 1001 = 9, m = 0xE, d4 = 0xD
    // opcode = 0xF9ED
    let inst = decode(0xF9ED);
    assert_eq!(inst.kind, InstructionKind::Fipr { fvm: FVReg(1), fvn: FVReg(2) });
}

#[test]
fn test_decode_sts_fpul() {
    // STS FPUL, R0: 0x005A → d4=0xA, m=5, n=0
    let inst = decode(0x005A);
    assert_eq!(inst.kind, InstructionKind::StsFpul { rn: Reg(0) });

    // STS FPUL, R3: 0x035A
    let inst = decode(0x035A);
    assert_eq!(inst.kind, InstructionKind::StsFpul { rn: Reg(3) });
}

#[test]
fn test_decode_sts_fpscr() {
    // STS FPSCR, R0: 0x006A → d4=0xA, m=6, n=0
    let inst = decode(0x006A);
    assert_eq!(inst.kind, InstructionKind::StsFpscr { rn: Reg(0) });

    // STS FPSCR, R5: 0x056A
    let inst = decode(0x056A);
    assert_eq!(inst.kind, InstructionKind::StsFpscr { rn: Reg(5) });
}

#[test]
fn stc_dbr() {
    let inst = decode(0x00FA);
    assert_eq!(inst.kind, InstructionKind::StcDbr { rn: Reg(0) });
    let inst = decode(0x05FA);
    assert_eq!(inst.kind, InstructionKind::StcDbr { rn: Reg(5) });
}
