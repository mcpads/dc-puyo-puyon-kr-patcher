//! SH-4 명령어 타입 정의.
//!
//! SH-2 전체 명령어셋 + SH-4 FPU/시스템 확장.

#![allow(dead_code)]

/// SH-4 범용 레지스터 (R0-R15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reg(pub u8);

impl Reg {
    pub const R0: Reg = Reg(0);
    pub const SP: Reg = Reg(15);
}

impl std::fmt::Display for Reg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "R{}", self.0)
    }
}

/// SH-4 단정밀도 FPU 레지스터 (FR0-FR15).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FReg(pub u8);

impl std::fmt::Display for FReg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FR{}", self.0)
    }
}

/// SH-4 배정밀도 FPU 레지스터 (DR0, DR2, ..., DR14).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DReg(pub u8);

impl std::fmt::Display for DReg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "DR{}", self.0)
    }
}

/// SH-4 FPU 벡터 레지스터 (FV0, FV4, FV8, FV12).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FVReg(pub u8);

impl std::fmt::Display for FVReg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "FV{}", self.0)
    }
}

/// XMTRX (4x4 행렬 레지스터, FTRV에서 사용)
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct XmtrxReg;

impl std::fmt::Display for XmtrxReg {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "XMTRX")
    }
}

/// 명령어의 제어 흐름 분류.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FlowKind {
    Normal,
    UnconditionalBranch,
    ConditionalBranch,
    ConditionalBranchDelayed,
    Call,
    Return,
    ExceptionReturn,
}

/// 디코딩된 SH-4 명령어.
#[derive(Debug, Clone)]
pub struct Instruction {
    pub opcode: u16,
    pub kind: InstructionKind,
    pub flow: FlowKind,
}

/// SH-4 명령어 종류 (SH-2 전체 + FPU + SH-4 전용).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InstructionKind {
    // === Data transfer ===
    MovImm { imm: i8, rn: Reg },
    MovWPcRel { disp: u8, rn: Reg },
    MovLPcRel { disp: u8, rn: Reg },
    MovReg { rm: Reg, rn: Reg },
    MovBStore { rm: Reg, rn: Reg },
    MovWStore { rm: Reg, rn: Reg },
    MovLStore { rm: Reg, rn: Reg },
    MovBLoad { rm: Reg, rn: Reg },
    MovWLoad { rm: Reg, rn: Reg },
    MovLLoad { rm: Reg, rn: Reg },
    MovBStorePreDec { rm: Reg, rn: Reg },
    MovWStorePreDec { rm: Reg, rn: Reg },
    MovLStorePreDec { rm: Reg, rn: Reg },
    MovBLoadPostInc { rm: Reg, rn: Reg },
    MovWLoadPostInc { rm: Reg, rn: Reg },
    MovLLoadPostInc { rm: Reg, rn: Reg },
    MovBR0LoadIndexed { rm: Reg, rn: Reg },
    MovWR0LoadIndexed { rm: Reg, rn: Reg },
    MovLR0LoadIndexed { rm: Reg, rn: Reg },
    MovBR0StoreIndexed { rm: Reg, rn: Reg },
    MovWR0StoreIndexed { rm: Reg, rn: Reg },
    MovLR0StoreIndexed { rm: Reg, rn: Reg },
    MovBDispStore { disp: u8, rn: Reg },
    MovWDispStore { disp: u8, rn: Reg },
    MovLDispStore { disp: u8, rm: Reg, rn: Reg },
    MovBDispLoad { disp: u8, rm: Reg },
    MovWDispLoad { disp: u8, rm: Reg },
    MovLDispLoad { disp: u8, rm: Reg, rn: Reg },
    MovBGbr { disp: u8, store: bool },
    MovWGbr { disp: u8, store: bool },
    MovLGbr { disp: u8, store: bool },
    Mova { disp: u8 },
    MovT { rn: Reg },

    // === Arithmetic ===
    Add { rm: Reg, rn: Reg },
    AddImm { imm: i8, rn: Reg },
    Addc { rm: Reg, rn: Reg },
    Addv { rm: Reg, rn: Reg },
    Sub { rm: Reg, rn: Reg },
    Subc { rm: Reg, rn: Reg },
    Subv { rm: Reg, rn: Reg },
    Neg { rm: Reg, rn: Reg },
    Negc { rm: Reg, rn: Reg },
    Dt { rn: Reg },
    MulL { rm: Reg, rn: Reg },
    MulS { rm: Reg, rn: Reg },
    MulU { rm: Reg, rn: Reg },
    DmulS { rm: Reg, rn: Reg },
    DmulU { rm: Reg, rn: Reg },
    Div0S { rm: Reg, rn: Reg },
    Div0U,
    Div1 { rm: Reg, rn: Reg },
    MacL { rm: Reg, rn: Reg },
    MacW { rm: Reg, rn: Reg },

    // === Logical ===
    And { rm: Reg, rn: Reg },
    AndImm { imm: u8 },
    AndB { imm: u8 },
    Or { rm: Reg, rn: Reg },
    OrImm { imm: u8 },
    OrB { imm: u8 },
    Xor { rm: Reg, rn: Reg },
    XorImm { imm: u8 },
    XorB { imm: u8 },
    Not { rm: Reg, rn: Reg },
    Tst { rm: Reg, rn: Reg },
    TstImm { imm: u8 },
    TstB { imm: u8 },

    // === Shifts ===
    Shll { rn: Reg },
    Shlr { rn: Reg },
    Shal { rn: Reg },
    Shar { rn: Reg },
    Shll2 { rn: Reg },
    Shlr2 { rn: Reg },
    Shll8 { rn: Reg },
    Shlr8 { rn: Reg },
    Shll16 { rn: Reg },
    Shlr16 { rn: Reg },
    Rotl { rn: Reg },
    Rotr { rn: Reg },
    Rotcl { rn: Reg },
    Rotcr { rn: Reg },
    Shad { rm: Reg, rn: Reg },
    Shld { rm: Reg, rn: Reg },

    // === Sign/zero extension ===
    ExtsB { rm: Reg, rn: Reg },
    ExtsW { rm: Reg, rn: Reg },
    ExtuB { rm: Reg, rn: Reg },
    ExtuW { rm: Reg, rn: Reg },
    SwapB { rm: Reg, rn: Reg },
    SwapW { rm: Reg, rn: Reg },
    Xtrct { rm: Reg, rn: Reg },

    // === Comparisons ===
    CmpEq { rm: Reg, rn: Reg },
    CmpEqImm { imm: i8 },
    CmpGe { rm: Reg, rn: Reg },
    CmpGt { rm: Reg, rn: Reg },
    CmpHi { rm: Reg, rn: Reg },
    CmpHs { rm: Reg, rn: Reg },
    CmpPl { rn: Reg },
    CmpPz { rn: Reg },
    CmpStr { rm: Reg, rn: Reg },

    // === Branches ===
    Bt { disp: i8 },
    Bf { disp: i8 },
    Bts { disp: i8 },
    Bfs { disp: i8 },
    Bra { disp: i16 },
    Bsr { disp: i16 },
    Jmp { rm: Reg },
    Jsr { rm: Reg },
    Rts,
    Rte,

    // === System register transfer (SH-2 compatible) ===
    LdcGbr { rm: Reg },
    LdcVbr { rm: Reg },
    LdcSr { rm: Reg },
    LdcLGbr { rm: Reg },
    LdcLVbr { rm: Reg },
    LdcLSr { rm: Reg },
    StcGbr { rn: Reg },
    StcVbr { rn: Reg },
    StcSr { rn: Reg },
    StcLGbr { rn: Reg },
    StcLVbr { rn: Reg },
    StcLSr { rn: Reg },
    LdsMach { rm: Reg },
    LdsMacl { rm: Reg },
    LdsPr { rm: Reg },
    LdsLMach { rm: Reg },
    LdsLMacl { rm: Reg },
    LdsLPr { rm: Reg },
    StsMach { rn: Reg },
    StsMacl { rn: Reg },
    StsPr { rn: Reg },
    StsLMach { rn: Reg },
    StsLMacl { rn: Reg },
    StsLPr { rn: Reg },

    // === SH-4 system register transfer ===
    LdcSsr { rm: Reg },
    LdcSpc { rm: Reg },
    LdcDbr { rm: Reg },
    LdcRnBank { rm: Reg, bank: u8 },
    LdcLSsr { rm: Reg },
    LdcLSpc { rm: Reg },
    LdcLDbr { rm: Reg },
    LdcLRnBank { rm: Reg, bank: u8 },
    StcSsr { rn: Reg },
    StcSpc { rn: Reg },
    StcDbr { rn: Reg },
    StcRnBank { rn: Reg, bank: u8 },
    StcLSsr { rn: Reg },
    StcLSpc { rn: Reg },
    StcLDbr { rn: Reg },
    StcLRnBank { rn: Reg, bank: u8 },
    /// LDS Rm, FPSCR
    LdsFpscr { rm: Reg },
    /// STS FPSCR, Rn
    StsFpscr { rn: Reg },
    /// LDS.L @Rm+, FPSCR
    LdsLFpscr { rm: Reg },
    /// STS.L FPSCR, @-Rn
    StsLFpscr { rn: Reg },
    /// LDS Rm, FPUL
    LdsFpul { rm: Reg },
    /// STS FPUL, Rn
    StsFpul { rn: Reg },
    /// LDS.L @Rm+, FPUL
    LdsLFpul { rm: Reg },
    /// STS.L FPUL, @-Rn
    StsLFpul { rn: Reg },

    // === Special (SH-2 compatible) ===
    Nop,
    Sleep,
    SetT,
    ClrT,
    ClrMac,
    Trapa { imm: u8 },
    Bsrf { rm: Reg },
    Braf { rm: Reg },
    Tas { rn: Reg },

    // === SH-4 cache/memory ===
    /// PREF @Rn — 캐시 프리페치
    Pref { rn: Reg },
    /// OCBI @Rn — Operand cache block invalidate
    Ocbi { rn: Reg },
    /// OCBP @Rn — Operand cache block purge
    Ocbp { rn: Reg },
    /// OCBWB @Rn — Operand cache block write-back
    Ocbwb { rn: Reg },
    /// MOVCA.L R0, @Rn
    MovcaL { rn: Reg },

    // === SH-4 FPU ===
    /// FMOV FRm, FRn
    FMov { frm: FReg, frn: FReg },
    /// FMOV.S @Rm, FRn
    FMovSLoad { rm: Reg, frn: FReg },
    /// FMOV.S FRm, @Rn
    FMovSStore { frm: FReg, rn: Reg },
    /// FMOV.S @Rm+, FRn
    FMovSLoadInc { rm: Reg, frn: FReg },
    /// FMOV.S FRm, @-Rn
    FMovSStoreDec { frm: FReg, rn: Reg },
    /// FMOV.S @(R0,Rm), FRn
    FMovSLoadR0 { rm: Reg, frn: FReg },
    /// FMOV.S FRm, @(R0,Rn)
    FMovSStoreR0 { frm: FReg, rn: Reg },
    /// FLDI0 FRn — Load 0.0
    Fldi0 { frn: FReg },
    /// FLDI1 FRn — Load 1.0
    Fldi1 { frn: FReg },
    /// FLDS FRm, FPUL
    Flds { frm: FReg },
    /// FSTS FPUL, FRn
    Fsts { frn: FReg },
    /// FABS FRn
    Fabs { frn: FReg },
    /// FNEG FRn
    Fneg { frn: FReg },
    /// FADD FRm, FRn
    Fadd { frm: FReg, frn: FReg },
    /// FSUB FRm, FRn
    Fsub { frm: FReg, frn: FReg },
    /// FMUL FRm, FRn
    Fmul { frm: FReg, frn: FReg },
    /// FDIV FRm, FRn
    Fdiv { frm: FReg, frn: FReg },
    /// FSQRT FRn
    Fsqrt { frn: FReg },
    /// FMAC FR0, FRm, FRn
    Fmac { frm: FReg, frn: FReg },
    /// FCMP/EQ FRm, FRn
    FcmpEq { frm: FReg, frn: FReg },
    /// FCMP/GT FRm, FRn
    FcmpGt { frm: FReg, frn: FReg },
    /// FLOAT FPUL, FRn
    Float { frn: FReg },
    /// FTRC FRm, FPUL
    Ftrc { frm: FReg },
    /// FCNVDS DRm, FPUL
    Fcnvds { drm: DReg },
    /// FCNVSD FPUL, DRn
    Fcnvsd { drn: DReg },
    /// FIPR FVm, FVn — 내적
    Fipr { fvm: FVReg, fvn: FVReg },
    /// FTRV XMTRX, FVn — 행렬-벡터 곱
    Ftrv { fvn: FVReg },
    /// FRCHG — FR 뱅크 교환
    Frchg,
    /// FSCHG — SZ 비트 토글
    Fschg,

    /// 디코딩 불가 옵코드.
    Unknown { opcode: u16 },
}

impl Instruction {
    pub fn has_delay_slot(&self) -> bool {
        matches!(
            self.flow,
            FlowKind::UnconditionalBranch
                | FlowKind::ConditionalBranchDelayed
                | FlowKind::Call
                | FlowKind::Return
                | FlowKind::ExceptionReturn
        )
    }

    /// PC-relative 분기 대상 주소 계산.
    pub fn branch_target(&self, pc: u32) -> Option<u32> {
        match &self.kind {
            InstructionKind::Bt { disp }
            | InstructionKind::Bf { disp }
            | InstructionKind::Bts { disp }
            | InstructionKind::Bfs { disp } => {
                Some((pc as i64 + 4 + (*disp as i64) * 2) as u32)
            }
            InstructionKind::Bra { disp } | InstructionKind::Bsr { disp } => {
                Some((pc as i64 + 4 + (*disp as i64) * 2) as u32)
            }
            _ => None,
        }
    }

    /// 리터럴풀 주소 계산.
    pub fn literal_pool_addr(&self, pc: u32) -> Option<u32> {
        match &self.kind {
            InstructionKind::MovLPcRel { disp, .. } => {
                Some((pc & 0xFFFF_FFFC) + 4 + (*disp as u32) * 4)
            }
            InstructionKind::MovWPcRel { disp, .. } => {
                Some(pc + 4 + (*disp as u32) * 2)
            }
            InstructionKind::Mova { disp } => {
                Some((pc & 0xFFFF_FFFC) + 4 + (*disp as u32) * 4)
            }
            _ => None,
        }
    }
}

#[cfg(test)]
#[path = "instruction_tests.rs"]
mod tests;
