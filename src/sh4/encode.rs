//! SH-4 명령어 인코더 — decode의 역함수.
//!
//! `InstructionKind → u16` 변환.
//! 디코더와 라운드트립 보장: `decode(encode(kind)).kind == kind`.

use super::instruction::*;

/// InstructionKind → 16비트 옵코드.
pub fn encode(kind: &InstructionKind) -> u16 {
    use InstructionKind::*;
    match kind {
        // === 0x0xxx: Special ===
        Nop => 0x0009,
        Rts => 0x000B,
        Sleep => 0x001B,
        Rte => 0x002B,
        ClrT => 0x0008,
        SetT => 0x0018,
        ClrMac => 0x0028,
        Div0U => 0x0019,

        // Bsrf/Braf
        Bsrf { rm } => 0x0003 | ((rm.0 as u16) << 8),
        Braf { rm } => 0x0023 | ((rm.0 as u16) << 8),

        // MOV.B/W/L @(R0,Rm), Rn  (0x0xxC/D/E)
        MovBR0LoadIndexed { rm, rn } => 0x000C | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovWR0LoadIndexed { rm, rn } => 0x000D | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovLR0LoadIndexed { rm, rn } => 0x000E | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),

        // MOV.B/W/L Rm, @(R0,Rn)  (0x0xx4/5/6)
        MovBR0StoreIndexed { rm, rn } => 0x0004 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovWR0StoreIndexed { rm, rn } => 0x0005 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovLR0StoreIndexed { rm, rn } => 0x0006 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),

        MulL { rm, rn } => 0x0007 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MacL { rm, rn } => 0x000F | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovT { rn } => 0x0029 | ((rn.0 as u16) << 8),
        Pref { rn } => 0x0083 | ((rn.0 as u16) << 8),
        Ocbi { rn } => 0x0093 | ((rn.0 as u16) << 8),
        Ocbp { rn } => 0x00A3 | ((rn.0 as u16) << 8),
        Ocbwb { rn } => 0x00B3 | ((rn.0 as u16) << 8),
        MovcaL { rn } => 0x00C3 | ((rn.0 as u16) << 8),

        // STS Rn (0x0xxA)
        StsMach { rn } => 0x000A | ((rn.0 as u16) << 8),
        StsMacl { rn } => 0x001A | ((rn.0 as u16) << 8),
        StsPr { rn } => 0x002A | ((rn.0 as u16) << 8),
        StsFpul { rn } => 0x005A | ((rn.0 as u16) << 8),
        StsFpscr { rn } => 0x006A | ((rn.0 as u16) << 8),

        // STC Rn (0x0xx2)
        StcSr { rn } => 0x0002 | ((rn.0 as u16) << 8),
        StcGbr { rn } => 0x0012 | ((rn.0 as u16) << 8),
        StcVbr { rn } => 0x0022 | ((rn.0 as u16) << 8),
        StcSsr { rn } => 0x0032 | ((rn.0 as u16) << 8),
        StcSpc { rn } => 0x0042 | ((rn.0 as u16) << 8),
        StcDbr { rn } => 0x00FA | ((rn.0 as u16) << 8),
        // STC Rm_BANK, Rn — 0xxx space: 0000nnnn1mmm0010, m=8+bank
        StcRnBank { rn, bank } => {
            0x0002 | ((rn.0 as u16) << 8) | ((*bank as u16 + 8) << 4)
        }

        Trapa { imm } => 0xC300 | (*imm as u16),
        Tas { rn } => 0x401B | ((rn.0 as u16) << 8),

        // === 0x1xxx: MOV.L Rm, @(disp,Rn) ===
        MovLDispStore { disp, rm, rn } =>
            0x1000 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4) | (*disp as u16 & 0xF),

        // === 0x2xxx ===
        MovBStore { rm, rn } => 0x2000 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovWStore { rm, rn } => 0x2001 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovLStore { rm, rn } => 0x2002 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovBStorePreDec { rm, rn } => 0x2004 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovWStorePreDec { rm, rn } => 0x2005 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovLStorePreDec { rm, rn } => 0x2006 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Div0S { rm, rn } => 0x2007 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Tst { rm, rn } => 0x2008 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        And { rm, rn } => 0x2009 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Xor { rm, rn } => 0x200A | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Or { rm, rn } => 0x200B | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        CmpStr { rm, rn } => 0x200C | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Xtrct { rm, rn } => 0x200D | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MulU { rm, rn } => 0x200E | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MulS { rm, rn } => 0x200F | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),

        // === 0x3xxx ===
        CmpEq { rm, rn } => 0x3000 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        CmpHs { rm, rn } => 0x3002 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        CmpGe { rm, rn } => 0x3003 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Div1 { rm, rn } => 0x3004 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        DmulU { rm, rn } => 0x3005 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        CmpHi { rm, rn } => 0x3006 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        CmpGt { rm, rn } => 0x3007 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Sub { rm, rn } => 0x3008 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Subc { rm, rn } => 0x300A | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Subv { rm, rn } => 0x300B | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Add { rm, rn } => 0x300C | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        DmulS { rm, rn } => 0x300D | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Addc { rm, rn } => 0x300E | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Addv { rm, rn } => 0x300F | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),

        // === 0x4xxx ===
        Shll { rn } => 0x4000 | ((rn.0 as u16) << 8),
        Shlr { rn } => 0x4001 | ((rn.0 as u16) << 8),
        Rotl { rn } => 0x4004 | ((rn.0 as u16) << 8),
        Rotr { rn } => 0x4005 | ((rn.0 as u16) << 8),
        Shll2 { rn } => 0x4008 | ((rn.0 as u16) << 8),
        Shlr2 { rn } => 0x4009 | ((rn.0 as u16) << 8),
        Dt { rn } => 0x4010 | ((rn.0 as u16) << 8),
        CmpPz { rn } => 0x4011 | ((rn.0 as u16) << 8),
        CmpPl { rn } => 0x4015 | ((rn.0 as u16) << 8),
        Shll8 { rn } => 0x4018 | ((rn.0 as u16) << 8),
        Shlr8 { rn } => 0x4019 | ((rn.0 as u16) << 8),
        Shal { rn } => 0x4020 | ((rn.0 as u16) << 8),
        Shar { rn } => 0x4021 | ((rn.0 as u16) << 8),
        Rotcl { rn } => 0x4024 | ((rn.0 as u16) << 8),
        Rotcr { rn } => 0x4025 | ((rn.0 as u16) << 8),
        Shll16 { rn } => 0x4028 | ((rn.0 as u16) << 8),
        Shlr16 { rn } => 0x4029 | ((rn.0 as u16) << 8),
        Jsr { rm } => 0x400B | ((rm.0 as u16) << 8),
        Jmp { rm } => 0x402B | ((rm.0 as u16) << 8),
        Shad { rm, rn } => 0x400C | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Shld { rm, rn } => 0x400D | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MacW { rm, rn } => 0x400F | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),

        // STS.L @-Rn (4xx2)
        StsLMach { rn } => 0x4002 | ((rn.0 as u16) << 8),
        StsLMacl { rn } => 0x4012 | ((rn.0 as u16) << 8),
        StsLPr { rn } => 0x4022 | ((rn.0 as u16) << 8),
        StsLFpul { rn } => 0x4052 | ((rn.0 as u16) << 8),
        StsLFpscr { rn } => 0x4062 | ((rn.0 as u16) << 8),

        // STC.L @-Rn (4xx3)
        StcLSr { rn } => 0x4003 | ((rn.0 as u16) << 8),
        StcLGbr { rn } => 0x4013 | ((rn.0 as u16) << 8),
        StcLVbr { rn } => 0x4023 | ((rn.0 as u16) << 8),
        StcLSsr { rn } => 0x4033 | ((rn.0 as u16) << 8),
        StcLSpc { rn } => 0x4043 | ((rn.0 as u16) << 8),
        StcLDbr { rn } => 0x40F2 | ((rn.0 as u16) << 8),
        StcLRnBank { rn, bank } =>
            0x4083 | ((rn.0 as u16) << 8) | ((*bank as u16) << 4),

        // LDS.L @Rm+ (4xx6)
        LdsLMach { rm } => 0x4006 | ((rm.0 as u16) << 8),
        LdsLMacl { rm } => 0x4016 | ((rm.0 as u16) << 8),
        LdsLPr { rm } => 0x4026 | ((rm.0 as u16) << 8),
        LdsLFpul { rm } => 0x4056 | ((rm.0 as u16) << 8),
        LdsLFpscr { rm } => 0x4066 | ((rm.0 as u16) << 8),

        // LDC.L @Rm+ (4xx7)
        LdcLSr { rm } => 0x4007 | ((rm.0 as u16) << 8),
        LdcLGbr { rm } => 0x4017 | ((rm.0 as u16) << 8),
        LdcLVbr { rm } => 0x4027 | ((rm.0 as u16) << 8),
        LdcLSsr { rm } => 0x4037 | ((rm.0 as u16) << 8),
        LdcLSpc { rm } => 0x4047 | ((rm.0 as u16) << 8),
        LdcLDbr { rm } => 0x40F6 | ((rm.0 as u16) << 8),
        LdcLRnBank { rm, bank } =>
            0x4087 | ((rm.0 as u16) << 8) | ((*bank as u16) << 4),

        // LDS Rm (4xxA)
        LdsMach { rm } => 0x400A | ((rm.0 as u16) << 8),
        LdsMacl { rm } => 0x401A | ((rm.0 as u16) << 8),
        LdsPr { rm } => 0x402A | ((rm.0 as u16) << 8),
        LdsFpul { rm } => 0x405A | ((rm.0 as u16) << 8),
        LdsFpscr { rm } => 0x406A | ((rm.0 as u16) << 8),

        // LDC Rm (4xxE)
        LdcSr { rm } => 0x400E | ((rm.0 as u16) << 8),
        LdcGbr { rm } => 0x401E | ((rm.0 as u16) << 8),
        LdcVbr { rm } => 0x402E | ((rm.0 as u16) << 8),
        LdcSsr { rm } => 0x403E | ((rm.0 as u16) << 8),
        LdcSpc { rm } => 0x404E | ((rm.0 as u16) << 8),
        LdcDbr { rm } => 0x40FA | ((rm.0 as u16) << 8),
        LdcRnBank { rm, bank } =>
            0x408E | ((rm.0 as u16) << 8) | ((*bank as u16) << 4),

        // === 0x5xxx: MOV.L @(disp,Rm), Rn ===
        MovLDispLoad { disp, rm, rn } =>
            0x5000 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4) | (*disp as u16 & 0xF),

        // === 0x6xxx ===
        MovBLoad { rm, rn } => 0x6000 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovWLoad { rm, rn } => 0x6001 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovLLoad { rm, rn } => 0x6002 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovReg { rm, rn } => 0x6003 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovBLoadPostInc { rm, rn } => 0x6004 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovWLoadPostInc { rm, rn } => 0x6005 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        MovLLoadPostInc { rm, rn } => 0x6006 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Not { rm, rn } => 0x6007 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        SwapB { rm, rn } => 0x6008 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        SwapW { rm, rn } => 0x6009 | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Negc { rm, rn } => 0x600A | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        Neg { rm, rn } => 0x600B | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        ExtuB { rm, rn } => 0x600C | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        ExtuW { rm, rn } => 0x600D | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        ExtsB { rm, rn } => 0x600E | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        ExtsW { rm, rn } => 0x600F | ((rn.0 as u16) << 8) | ((rm.0 as u16) << 4),

        // === 0x7xxx: ADD #imm, Rn ===
        AddImm { imm, rn } =>
            0x7000 | ((rn.0 as u16) << 8) | (*imm as u8 as u16),

        // === 0x8xxx ===
        MovBDispStore { disp, rn } =>
            0x8000 | ((rn.0 as u16) << 4) | (*disp as u16 & 0xF),
        MovWDispStore { disp, rn } =>
            0x8100 | ((rn.0 as u16) << 4) | (*disp as u16 & 0xF),
        MovBDispLoad { disp, rm } =>
            0x8400 | ((rm.0 as u16) << 4) | (*disp as u16 & 0xF),
        MovWDispLoad { disp, rm } =>
            0x8500 | ((rm.0 as u16) << 4) | (*disp as u16 & 0xF),
        CmpEqImm { imm } => 0x8800 | (*imm as u8 as u16),
        Bt { disp } => 0x8900 | (*disp as u8 as u16),
        Bf { disp } => 0x8B00 | (*disp as u8 as u16),
        Bts { disp } => 0x8D00 | (*disp as u8 as u16),
        Bfs { disp } => 0x8F00 | (*disp as u8 as u16),

        // === 0x9xxx: MOV.W @(disp,PC), Rn ===
        MovWPcRel { disp, rn } =>
            0x9000 | ((rn.0 as u16) << 8) | (*disp as u16),

        // === 0xAxxx: BRA disp ===
        Bra { disp } => 0xA000 | (*disp as u16 & 0x0FFF),

        // === 0xBxxx: BSR disp ===
        Bsr { disp } => 0xB000 | (*disp as u16 & 0x0FFF),

        // === 0xCxxx ===
        MovBGbr { disp, store: true } => 0xC000 | (*disp as u16),
        MovWGbr { disp, store: true } => 0xC100 | (*disp as u16),
        MovLGbr { disp, store: true } => 0xC200 | (*disp as u16),
        MovBGbr { disp, store: false } => 0xC400 | (*disp as u16),
        MovWGbr { disp, store: false } => 0xC500 | (*disp as u16),
        MovLGbr { disp, store: false } => 0xC600 | (*disp as u16),
        Mova { disp } => 0xC700 | (*disp as u16),
        TstImm { imm } => 0xC800 | (*imm as u16),
        AndImm { imm } => 0xC900 | (*imm as u16),
        XorImm { imm } => 0xCA00 | (*imm as u16),
        OrImm { imm } => 0xCB00 | (*imm as u16),
        TstB { imm } => 0xCC00 | (*imm as u16),
        AndB { imm } => 0xCD00 | (*imm as u16),
        XorB { imm } => 0xCE00 | (*imm as u16),
        OrB { imm } => 0xCF00 | (*imm as u16),

        // === 0xDxxx: MOV.L @(disp,PC), Rn ===
        MovLPcRel { disp, rn } =>
            0xD000 | ((rn.0 as u16) << 8) | (*disp as u16),

        // === 0xExxx: MOV #imm, Rn ===
        MovImm { imm, rn } =>
            0xE000 | ((rn.0 as u16) << 8) | (*imm as u8 as u16),

        // === 0xFxxx: FPU ===
        Fadd { frm, frn } => 0xF000 | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        Fsub { frm, frn } => 0xF001 | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        Fmul { frm, frn } => 0xF002 | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        Fdiv { frm, frn } => 0xF003 | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        FcmpEq { frm, frn } => 0xF004 | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        FcmpGt { frm, frn } => 0xF005 | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        FMovSLoadR0 { rm, frn } => 0xF006 | ((frn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        FMovSStoreR0 { frm, rn } => 0xF007 | ((rn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        FMovSLoad { rm, frn } => 0xF008 | ((frn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        FMovSLoadInc { rm, frn } => 0xF009 | ((frn.0 as u16) << 8) | ((rm.0 as u16) << 4),
        FMovSStore { frm, rn } => 0xF00A | ((rn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        FMovSStoreDec { frm, rn } => 0xF00B | ((rn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        FMov { frm, frn } => 0xF00C | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        Fmac { frm, frn } => 0xF00E | ((frn.0 as u16) << 8) | ((frm.0 as u16) << 4),
        Float { frn } => 0xF00D | ((frn.0 as u16) << 8),
        Ftrc { frm } => 0xF01D | ((frm.0 as u16) << 8),
        Fsts { frn } => 0xF02D | ((frn.0 as u16) << 8),
        Flds { frm } => 0xF03D | ((frm.0 as u16) << 8),
        Fneg { frn } => 0xF04D | ((frn.0 as u16) << 8),
        Fabs { frn } => 0xF05D | ((frn.0 as u16) << 8),
        Fsqrt { frn } => 0xF06D | ((frn.0 as u16) << 8),
        Fldi0 { frn } => 0xF08D | ((frn.0 as u16) << 8),
        Fldi1 { frn } => 0xF09D | ((frn.0 as u16) << 8),
        Fcnvds { drm } => 0xF0AD | ((drm.0 as u16) << 8),
        Fcnvsd { drn } => 0xF0BD | ((drn.0 as u16) << 8),
        Fipr { fvm, fvn } =>
            0xF0ED | ((fvn.0 as u16) << 10) | ((fvm.0 as u16) << 8),
        Ftrv { fvn } => 0xF1FD | ((fvn.0 as u16) << 10),
        Fschg => 0xF3FD,
        Frchg => 0xFBFD,

        Unknown { opcode } => *opcode,
    }
}

#[cfg(test)]
#[path = "encode_tests.rs"]
mod tests;
