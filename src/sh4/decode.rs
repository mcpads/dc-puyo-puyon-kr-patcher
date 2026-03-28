//! SH-4 명령어 디코더.
//!
//! SH-2 디코더를 기반으로 SH-4 FPU/시스템 명령어를 추가.

use super::instruction::*;

fn sign_ext8(val: u8) -> i8 {
    val as i8
}

fn sign_ext12(val: u16) -> i16 {
    if val & 0x800 != 0 {
        (val | 0xF000) as i16
    } else {
        val as i16
    }
}

fn inst(opcode: u16, kind: InstructionKind, flow: FlowKind) -> Instruction {
    Instruction { opcode, kind, flow }
}

fn normal(opcode: u16, kind: InstructionKind) -> Instruction {
    inst(opcode, kind, FlowKind::Normal)
}

fn unknown(opcode: u16) -> Instruction {
    normal(opcode, InstructionKind::Unknown { opcode })
}

/// Decode a 16-bit SH-4 opcode into an `Instruction`.
///
/// 호출자가 리틀엔디언으로 읽어서 전달해야 한다.
pub fn decode(opcode: u16) -> Instruction {
    let n = ((opcode >> 8) & 0x0F) as u8;
    let m = ((opcode >> 4) & 0x0F) as u8;
    let d4 = (opcode & 0x0F) as u8;
    let d8 = (opcode & 0xFF) as u8;
    let d12 = opcode & 0x0FFF;

    match opcode >> 12 {
        0x0 => decode_0xxx(opcode, n, m, d4),
        0x1 => normal(opcode, InstructionKind::MovLDispStore { disp: d4, rm: Reg(m), rn: Reg(n) }),
        0x2 => decode_2xxx(opcode, n, m, d4),
        0x3 => decode_3xxx(opcode, n, m, d4),
        0x4 => decode_4xxx(opcode, n, m, d4),
        0x5 => normal(opcode, InstructionKind::MovLDispLoad { disp: d4, rm: Reg(m), rn: Reg(n) }),
        0x6 => decode_6xxx(opcode, n, m, d4),
        0x7 => normal(opcode, InstructionKind::AddImm { imm: sign_ext8(d8), rn: Reg(n) }),
        0x8 => decode_8xxx(opcode, n, d8),
        0x9 => normal(opcode, InstructionKind::MovWPcRel { disp: d8, rn: Reg(n) }),
        0xA => inst(opcode, InstructionKind::Bra { disp: sign_ext12(d12) }, FlowKind::UnconditionalBranch),
        0xB => inst(opcode, InstructionKind::Bsr { disp: sign_ext12(d12) }, FlowKind::Call),
        0xC => decode_cxxx(opcode, d8),
        0xD => normal(opcode, InstructionKind::MovLPcRel { disp: d8, rn: Reg(n) }),
        0xE => normal(opcode, InstructionKind::MovImm { imm: sign_ext8(d8), rn: Reg(n) }),
        0xF => decode_fxxx(opcode, n, m, d4),
        _ => unreachable!(),
    }
}

fn decode_0xxx(opcode: u16, n: u8, m: u8, d4: u8) -> Instruction {
    match d4 {
        0x2 => {
            // STC 계열: SH-4 매뉴얼 정규 인코딩만 디코딩.
            // m 필드가 정규값이 아닌 경우 Unknown 반환 (라운드트립 보장).
            match m {
                0x0 => normal(opcode, InstructionKind::StcSr { rn: Reg(n) }),
                0x1 => normal(opcode, InstructionKind::StcGbr { rn: Reg(n) }),
                0x2 => normal(opcode, InstructionKind::StcVbr { rn: Reg(n) }),
                0x3 => normal(opcode, InstructionKind::StcSsr { rn: Reg(n) }),
                0x4 => normal(opcode, InstructionKind::StcSpc { rn: Reg(n) }),
                // STC Rm_BANK, Rn: 0000nnnn1mmm0010 (m=8..15, bank=m-8)
                0x8..=0xF => {
                    let bank = m - 0x8;
                    normal(opcode, InstructionKind::StcRnBank { rn: Reg(n), bank })
                }
                _ => unknown(opcode),
            }
        }
        0x3 => {
            match m {
                0 => inst(opcode, InstructionKind::Bsrf { rm: Reg(n) }, FlowKind::Call),
                2 => inst(opcode, InstructionKind::Braf { rm: Reg(n) }, FlowKind::UnconditionalBranch),
                8 => normal(opcode, InstructionKind::Pref { rn: Reg(n) }),
                9 => normal(opcode, InstructionKind::Ocbi { rn: Reg(n) }),
                10 => normal(opcode, InstructionKind::Ocbp { rn: Reg(n) }),
                11 => normal(opcode, InstructionKind::Ocbwb { rn: Reg(n) }),
                12 => normal(opcode, InstructionKind::MovcaL { rn: Reg(n) }),
                _ => unknown(opcode),
            }
        }
        0x4 => normal(opcode, InstructionKind::MovBR0StoreIndexed { rm: Reg(m), rn: Reg(n) }),
        0x5 => normal(opcode, InstructionKind::MovWR0StoreIndexed { rm: Reg(m), rn: Reg(n) }),
        0x6 => normal(opcode, InstructionKind::MovLR0StoreIndexed { rm: Reg(m), rn: Reg(n) }),
        0x7 => normal(opcode, InstructionKind::MulL { rm: Reg(m), rn: Reg(n) }),
        0x8 => {
            match opcode {
                0x0008 => normal(opcode, InstructionKind::ClrT),
                0x0018 => normal(opcode, InstructionKind::SetT),
                0x0028 => normal(opcode, InstructionKind::ClrMac),
                _ => unknown(opcode),
            }
        }
        0x9 => {
            match opcode {
                0x0009 => normal(opcode, InstructionKind::Nop),
                0x0019 => normal(opcode, InstructionKind::Div0U),
                _ => {
                    if m == 2 {
                        normal(opcode, InstructionKind::MovT { rn: Reg(n) })
                    } else {
                        unknown(opcode)
                    }
                }
            }
        }
        0xA => {
            match m {
                0 => normal(opcode, InstructionKind::StsMach { rn: Reg(n) }),
                1 => normal(opcode, InstructionKind::StsMacl { rn: Reg(n) }),
                2 => normal(opcode, InstructionKind::StsPr { rn: Reg(n) }),
                5 => normal(opcode, InstructionKind::StsFpul { rn: Reg(n) }),
                6 => normal(opcode, InstructionKind::StsFpscr { rn: Reg(n) }),
                0xF => normal(opcode, InstructionKind::StcDbr { rn: Reg(n) }),
                _ => unknown(opcode),
            }
        }
        0xB => {
            match opcode {
                0x000B => inst(opcode, InstructionKind::Rts, FlowKind::Return),
                0x001B => normal(opcode, InstructionKind::Sleep),
                0x002B => inst(opcode, InstructionKind::Rte, FlowKind::ExceptionReturn),
                _ => unknown(opcode),
            }
        }
        0xC => normal(opcode, InstructionKind::MovBR0LoadIndexed { rm: Reg(m), rn: Reg(n) }),
        0xD => normal(opcode, InstructionKind::MovWR0LoadIndexed { rm: Reg(m), rn: Reg(n) }),
        0xE => normal(opcode, InstructionKind::MovLR0LoadIndexed { rm: Reg(m), rn: Reg(n) }),
        0xF => normal(opcode, InstructionKind::MacL { rm: Reg(m), rn: Reg(n) }),
        _ => unknown(opcode),
    }
}

fn decode_2xxx(opcode: u16, n: u8, m: u8, d4: u8) -> Instruction {
    match d4 {
        0x0 => normal(opcode, InstructionKind::MovBStore { rm: Reg(m), rn: Reg(n) }),
        0x1 => normal(opcode, InstructionKind::MovWStore { rm: Reg(m), rn: Reg(n) }),
        0x2 => normal(opcode, InstructionKind::MovLStore { rm: Reg(m), rn: Reg(n) }),
        0x4 => normal(opcode, InstructionKind::MovBStorePreDec { rm: Reg(m), rn: Reg(n) }),
        0x5 => normal(opcode, InstructionKind::MovWStorePreDec { rm: Reg(m), rn: Reg(n) }),
        0x6 => normal(opcode, InstructionKind::MovLStorePreDec { rm: Reg(m), rn: Reg(n) }),
        0x7 => normal(opcode, InstructionKind::Div0S { rm: Reg(m), rn: Reg(n) }),
        0x8 => normal(opcode, InstructionKind::Tst { rm: Reg(m), rn: Reg(n) }),
        0x9 => normal(opcode, InstructionKind::And { rm: Reg(m), rn: Reg(n) }),
        0xA => normal(opcode, InstructionKind::Xor { rm: Reg(m), rn: Reg(n) }),
        0xB => normal(opcode, InstructionKind::Or { rm: Reg(m), rn: Reg(n) }),
        0xC => normal(opcode, InstructionKind::CmpStr { rm: Reg(m), rn: Reg(n) }),
        0xD => normal(opcode, InstructionKind::Xtrct { rm: Reg(m), rn: Reg(n) }),
        0xE => normal(opcode, InstructionKind::MulU { rm: Reg(m), rn: Reg(n) }),
        0xF => normal(opcode, InstructionKind::MulS { rm: Reg(m), rn: Reg(n) }),
        _ => unknown(opcode),
    }
}

fn decode_3xxx(opcode: u16, n: u8, m: u8, d4: u8) -> Instruction {
    match d4 {
        0x0 => normal(opcode, InstructionKind::CmpEq { rm: Reg(m), rn: Reg(n) }),
        0x2 => normal(opcode, InstructionKind::CmpHs { rm: Reg(m), rn: Reg(n) }),
        0x3 => normal(opcode, InstructionKind::CmpGe { rm: Reg(m), rn: Reg(n) }),
        0x4 => normal(opcode, InstructionKind::Div1 { rm: Reg(m), rn: Reg(n) }),
        0x5 => normal(opcode, InstructionKind::DmulU { rm: Reg(m), rn: Reg(n) }),
        0x6 => normal(opcode, InstructionKind::CmpHi { rm: Reg(m), rn: Reg(n) }),
        0x7 => normal(opcode, InstructionKind::CmpGt { rm: Reg(m), rn: Reg(n) }),
        0x8 => normal(opcode, InstructionKind::Sub { rm: Reg(m), rn: Reg(n) }),
        0xA => normal(opcode, InstructionKind::Subc { rm: Reg(m), rn: Reg(n) }),
        0xB => normal(opcode, InstructionKind::Subv { rm: Reg(m), rn: Reg(n) }),
        0xC => normal(opcode, InstructionKind::Add { rm: Reg(m), rn: Reg(n) }),
        0xD => normal(opcode, InstructionKind::DmulS { rm: Reg(m), rn: Reg(n) }),
        0xE => normal(opcode, InstructionKind::Addc { rm: Reg(m), rn: Reg(n) }),
        0xF => normal(opcode, InstructionKind::Addv { rm: Reg(m), rn: Reg(n) }),
        _ => unknown(opcode),
    }
}

fn decode_4xxx(opcode: u16, n: u8, m: u8, d4: u8) -> Instruction {
    let low_byte = ((m as u16) << 4) | d4 as u16;

    match low_byte as u8 {
        0x00 => normal(opcode, InstructionKind::Shll { rn: Reg(n) }),
        0x01 => normal(opcode, InstructionKind::Shlr { rn: Reg(n) }),
        0x02 => normal(opcode, InstructionKind::StsLMach { rn: Reg(n) }),
        0x03 => normal(opcode, InstructionKind::StcLSr { rn: Reg(n) }),
        0x04 => normal(opcode, InstructionKind::Rotl { rn: Reg(n) }),
        0x05 => normal(opcode, InstructionKind::Rotr { rn: Reg(n) }),
        0x06 => normal(opcode, InstructionKind::LdsLMach { rm: Reg(n) }),
        0x07 => normal(opcode, InstructionKind::LdcLSr { rm: Reg(n) }),
        0x08 => normal(opcode, InstructionKind::Shll2 { rn: Reg(n) }),
        0x09 => normal(opcode, InstructionKind::Shlr2 { rn: Reg(n) }),
        0x0A => normal(opcode, InstructionKind::LdsMach { rm: Reg(n) }),
        0x0B => inst(opcode, InstructionKind::Jsr { rm: Reg(n) }, FlowKind::Call),
        0x0E => normal(opcode, InstructionKind::LdcSr { rm: Reg(n) }),
        0x10 => normal(opcode, InstructionKind::Dt { rn: Reg(n) }),
        0x11 => normal(opcode, InstructionKind::CmpPz { rn: Reg(n) }),
        0x12 => normal(opcode, InstructionKind::StsLMacl { rn: Reg(n) }),
        0x13 => normal(opcode, InstructionKind::StcLGbr { rn: Reg(n) }),
        0x15 => normal(opcode, InstructionKind::CmpPl { rn: Reg(n) }),
        0x16 => normal(opcode, InstructionKind::LdsLMacl { rm: Reg(n) }),
        0x17 => normal(opcode, InstructionKind::LdcLGbr { rm: Reg(n) }),
        0x18 => normal(opcode, InstructionKind::Shll8 { rn: Reg(n) }),
        0x19 => normal(opcode, InstructionKind::Shlr8 { rn: Reg(n) }),
        0x1A => normal(opcode, InstructionKind::LdsMacl { rm: Reg(n) }),
        0x1B => normal(opcode, InstructionKind::Tas { rn: Reg(n) }),
        0x1E => normal(opcode, InstructionKind::LdcGbr { rm: Reg(n) }),
        0x20 => normal(opcode, InstructionKind::Shal { rn: Reg(n) }),
        0x21 => normal(opcode, InstructionKind::Shar { rn: Reg(n) }),
        0x22 => normal(opcode, InstructionKind::StsLPr { rn: Reg(n) }),
        0x23 => normal(opcode, InstructionKind::StcLVbr { rn: Reg(n) }),
        0x24 => normal(opcode, InstructionKind::Rotcl { rn: Reg(n) }),
        0x25 => normal(opcode, InstructionKind::Rotcr { rn: Reg(n) }),
        0x26 => normal(opcode, InstructionKind::LdsLPr { rm: Reg(n) }),
        0x27 => normal(opcode, InstructionKind::LdcLVbr { rm: Reg(n) }),
        0x28 => normal(opcode, InstructionKind::Shll16 { rn: Reg(n) }),
        0x29 => normal(opcode, InstructionKind::Shlr16 { rn: Reg(n) }),
        0x2A => normal(opcode, InstructionKind::LdsPr { rm: Reg(n) }),
        0x2B => inst(opcode, InstructionKind::Jmp { rm: Reg(n) }, FlowKind::UnconditionalBranch),
        0x2E => normal(opcode, InstructionKind::LdcVbr { rm: Reg(n) }),
        // SH-4 extensions
        0x33 => normal(opcode, InstructionKind::StcLSsr { rn: Reg(n) }),
        0x37 => normal(opcode, InstructionKind::LdcLSsr { rm: Reg(n) }),
        0x3E => normal(opcode, InstructionKind::LdcSsr { rm: Reg(n) }),
        0x43 => normal(opcode, InstructionKind::StcLSpc { rn: Reg(n) }),
        0x47 => normal(opcode, InstructionKind::LdcLSpc { rm: Reg(n) }),
        0x4E => normal(opcode, InstructionKind::LdcSpc { rm: Reg(n) }),
        0x52 => normal(opcode, InstructionKind::StsLFpul { rn: Reg(n) }),
        0x56 => normal(opcode, InstructionKind::LdsLFpul { rm: Reg(n) }),
        0x5A => normal(opcode, InstructionKind::LdsFpul { rm: Reg(n) }),
        0x62 => normal(opcode, InstructionKind::StsLFpscr { rn: Reg(n) }),
        0x66 => normal(opcode, InstructionKind::LdsLFpscr { rm: Reg(n) }),
        0x6A => normal(opcode, InstructionKind::LdsFpscr { rm: Reg(n) }),
        0xF2 => normal(opcode, InstructionKind::StcLDbr { rn: Reg(n) }),
        0xF6 => normal(opcode, InstructionKind::LdcLDbr { rm: Reg(n) }),
        0xFA => normal(opcode, InstructionKind::LdcDbr { rm: Reg(n) }),
        _ => {
            // STC.L Rn_BANK, @-Rn (4n83, 4n93, ..., 4nF3)
            if d4 == 0x3 && (0x08..=0x0F).contains(&m) {
                let bank = m - 0x08;
                return normal(opcode, InstructionKind::StcLRnBank { rn: Reg(n), bank });
            }
            // LDC.L @Rm+, Rn_BANK (4n87, 4n97, ..., 4nF7)
            if d4 == 0x7 && (0x08..=0x0F).contains(&m) {
                let bank = m - 0x08;
                return normal(opcode, InstructionKind::LdcLRnBank { rm: Reg(n), bank });
            }
            // LDC Rm, Rn_BANK (4n8E, 4n9E, ..., 4nFE)
            if d4 == 0xE && (0x08..=0x0F).contains(&m) {
                let bank = m - 0x08;
                return normal(opcode, InstructionKind::LdcRnBank { rm: Reg(n), bank });
            }
            // MAC.W @Rm+, @Rn+ (4nmF)
            if d4 == 0xF {
                return normal(opcode, InstructionKind::MacW { rm: Reg(m), rn: Reg(n) });
            }
            // SHAD Rm, Rn (4nmC)
            if d4 == 0xC {
                return normal(opcode, InstructionKind::Shad { rm: Reg(m), rn: Reg(n) });
            }
            // SHLD Rm, Rn (4nmD)
            if d4 == 0xD {
                return normal(opcode, InstructionKind::Shld { rm: Reg(m), rn: Reg(n) });
            }
            unknown(opcode)
        }
    }
}

fn decode_6xxx(opcode: u16, n: u8, m: u8, d4: u8) -> Instruction {
    match d4 {
        0x0 => normal(opcode, InstructionKind::MovBLoad { rm: Reg(m), rn: Reg(n) }),
        0x1 => normal(opcode, InstructionKind::MovWLoad { rm: Reg(m), rn: Reg(n) }),
        0x2 => normal(opcode, InstructionKind::MovLLoad { rm: Reg(m), rn: Reg(n) }),
        0x3 => normal(opcode, InstructionKind::MovReg { rm: Reg(m), rn: Reg(n) }),
        0x4 => normal(opcode, InstructionKind::MovBLoadPostInc { rm: Reg(m), rn: Reg(n) }),
        0x5 => normal(opcode, InstructionKind::MovWLoadPostInc { rm: Reg(m), rn: Reg(n) }),
        0x6 => normal(opcode, InstructionKind::MovLLoadPostInc { rm: Reg(m), rn: Reg(n) }),
        0x7 => normal(opcode, InstructionKind::Not { rm: Reg(m), rn: Reg(n) }),
        0x8 => normal(opcode, InstructionKind::SwapB { rm: Reg(m), rn: Reg(n) }),
        0x9 => normal(opcode, InstructionKind::SwapW { rm: Reg(m), rn: Reg(n) }),
        0xA => normal(opcode, InstructionKind::Negc { rm: Reg(m), rn: Reg(n) }),
        0xB => normal(opcode, InstructionKind::Neg { rm: Reg(m), rn: Reg(n) }),
        0xC => normal(opcode, InstructionKind::ExtuB { rm: Reg(m), rn: Reg(n) }),
        0xD => normal(opcode, InstructionKind::ExtuW { rm: Reg(m), rn: Reg(n) }),
        0xE => normal(opcode, InstructionKind::ExtsB { rm: Reg(m), rn: Reg(n) }),
        0xF => normal(opcode, InstructionKind::ExtsW { rm: Reg(m), rn: Reg(n) }),
        _ => unreachable!(),
    }
}

fn decode_8xxx(opcode: u16, n: u8, d8: u8) -> Instruction {
    match n {
        0x0 => {
            let rn = (d8 >> 4) & 0x0F;
            let disp = d8 & 0x0F;
            normal(opcode, InstructionKind::MovBDispStore { disp, rn: Reg(rn) })
        }
        0x1 => {
            let rn = (d8 >> 4) & 0x0F;
            let disp = d8 & 0x0F;
            normal(opcode, InstructionKind::MovWDispStore { disp, rn: Reg(rn) })
        }
        0x4 => {
            let rm = (d8 >> 4) & 0x0F;
            let disp = d8 & 0x0F;
            normal(opcode, InstructionKind::MovBDispLoad { disp, rm: Reg(rm) })
        }
        0x5 => {
            let rm = (d8 >> 4) & 0x0F;
            let disp = d8 & 0x0F;
            normal(opcode, InstructionKind::MovWDispLoad { disp, rm: Reg(rm) })
        }
        0x8 => normal(opcode, InstructionKind::CmpEqImm { imm: sign_ext8(d8) }),
        0x9 => inst(opcode, InstructionKind::Bt { disp: sign_ext8(d8) }, FlowKind::ConditionalBranch),
        0xB => inst(opcode, InstructionKind::Bf { disp: sign_ext8(d8) }, FlowKind::ConditionalBranch),
        0xD => inst(opcode, InstructionKind::Bts { disp: sign_ext8(d8) }, FlowKind::ConditionalBranchDelayed),
        0xF => inst(opcode, InstructionKind::Bfs { disp: sign_ext8(d8) }, FlowKind::ConditionalBranchDelayed),
        _ => unknown(opcode),
    }
}

fn decode_cxxx(opcode: u16, d8: u8) -> Instruction {
    let sub = (opcode >> 8) & 0x0F;
    match sub {
        0x0 => normal(opcode, InstructionKind::MovBGbr { disp: d8, store: true }),
        0x1 => normal(opcode, InstructionKind::MovWGbr { disp: d8, store: true }),
        0x2 => normal(opcode, InstructionKind::MovLGbr { disp: d8, store: true }),
        0x3 => normal(opcode, InstructionKind::Trapa { imm: d8 }),
        0x4 => normal(opcode, InstructionKind::MovBGbr { disp: d8, store: false }),
        0x5 => normal(opcode, InstructionKind::MovWGbr { disp: d8, store: false }),
        0x6 => normal(opcode, InstructionKind::MovLGbr { disp: d8, store: false }),
        0x7 => normal(opcode, InstructionKind::Mova { disp: d8 }),
        0x8 => normal(opcode, InstructionKind::TstImm { imm: d8 }),
        0x9 => normal(opcode, InstructionKind::AndImm { imm: d8 }),
        0xA => normal(opcode, InstructionKind::XorImm { imm: d8 }),
        0xB => normal(opcode, InstructionKind::OrImm { imm: d8 }),
        0xC => normal(opcode, InstructionKind::TstB { imm: d8 }),
        0xD => normal(opcode, InstructionKind::AndB { imm: d8 }),
        0xE => normal(opcode, InstructionKind::XorB { imm: d8 }),
        0xF => normal(opcode, InstructionKind::OrB { imm: d8 }),
        _ => unreachable!(),
    }
}

/// SH-4 FPU 명령어 디코딩 (0xFxxx).
///
/// FPSCR.SZ 비트에 따라 FMOV 크기가 변경되지만,
/// 정적 분석에서는 Single (SZ=0) 기본 가정.
fn decode_fxxx(opcode: u16, n: u8, m: u8, d4: u8) -> Instruction {
    let frn = FReg(n);
    let frm = FReg(m);

    match d4 {
        0x0 => normal(opcode, InstructionKind::Fadd { frm, frn }),
        0x1 => normal(opcode, InstructionKind::Fsub { frm, frn }),
        0x2 => normal(opcode, InstructionKind::Fmul { frm, frn }),
        0x3 => normal(opcode, InstructionKind::Fdiv { frm, frn }),
        0x4 => normal(opcode, InstructionKind::FcmpEq { frm, frn }),
        0x5 => normal(opcode, InstructionKind::FcmpGt { frm, frn }),
        0x6 => normal(opcode, InstructionKind::FMovSLoadR0 { rm: Reg(m), frn }),
        0x7 => normal(opcode, InstructionKind::FMovSStoreR0 { frm, rn: Reg(n) }),
        0x8 => normal(opcode, InstructionKind::FMovSLoad { rm: Reg(m), frn }),
        0x9 => normal(opcode, InstructionKind::FMovSLoadInc { rm: Reg(m), frn }),
        0xA => normal(opcode, InstructionKind::FMovSStore { frm, rn: Reg(n) }),
        0xB => normal(opcode, InstructionKind::FMovSStoreDec { frm, rn: Reg(n) }),
        0xC => normal(opcode, InstructionKind::FMov { frm, frn }),
        0xD => {
            // 0xFnmD: various single-operand FPU instructions
            match m {
                0x0 => normal(opcode, InstructionKind::Float { frn }),
                0x1 => normal(opcode, InstructionKind::Ftrc { frm: frn }),
                0x2 => normal(opcode, InstructionKind::Fsts { frn }),
                0x3 => normal(opcode, InstructionKind::Flds { frm: frn }),
                0x4 => normal(opcode, InstructionKind::Fneg { frn }),
                0x5 => normal(opcode, InstructionKind::Fabs { frn }),
                0x6 => normal(opcode, InstructionKind::Fsqrt { frn }),
                0x8 => normal(opcode, InstructionKind::Fldi0 { frn }),
                0x9 => normal(opcode, InstructionKind::Fldi1 { frn }),
                0xA => {
                    // FCNVDS DRm, FPUL: n must be even (DR register)
                    if n & 1 == 0 {
                        normal(opcode, InstructionKind::Fcnvds { drm: DReg(n) })
                    } else {
                        unknown(opcode)
                    }
                }
                0xB => {
                    // FCNVSD FPUL, DRn: n must be even (DR register)
                    if n & 1 == 0 {
                        normal(opcode, InstructionKind::Fcnvsd { drn: DReg(n) })
                    } else {
                        unknown(opcode)
                    }
                }
                0xE => {
                    // FIPR FVm, FVn: 1111nnn0mmm01101 → d4=0xD, m=0xE
                    normal(opcode, InstructionKind::Fipr {
                        fvm: FVReg(((opcode >> 8) & 0x3) as u8),
                        fvn: FVReg(((opcode >> 10) & 0x3) as u8),
                    })
                }
                0xF => {
                    // m=0xF: FSCHG / FRCHG / FTRV
                    match opcode {
                        0xF3FD => normal(opcode, InstructionKind::Fschg),
                        0xFBFD => normal(opcode, InstructionKind::Frchg),
                        _ => {
                            // FTRV XMTRX,FVn: 1111nn0111111101 = F1FD, F5FD, F9FD, FDFD
                            // bit 9 must be 0 (nn01 패턴)
                            if (opcode & 0xF3FF) == 0xF1FD {
                                let fvn = FVReg(n >> 2);
                                normal(opcode, InstructionKind::Ftrv { fvn })
                            } else {
                                unknown(opcode)
                            }
                        }
                    }
                }
                _ => unknown(opcode),
            }
        }
        0xE => {
            // 0xFnnE: FMAC FR0, FRm, FRn
            normal(opcode, InstructionKind::Fmac { frm, frn })
        }
        0xF => unknown(opcode),
        _ => unreachable!(),
    }
}

#[cfg(test)]
#[path = "decode_tests.rs"]
mod tests;
