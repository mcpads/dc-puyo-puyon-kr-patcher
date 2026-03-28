//! 레지스터 데이터플로우 분석 — 상수 전파를 통한 레지스터 값 추적.
//!
//! 선형 디스어셈블리 결과를 순방향으로 스캔하며 각 명령어 실행 후
//! R0-R15의 값을 가능한 한 상수로 추적한다.

#![allow(dead_code)]

use std::collections::BTreeMap;

use super::address::{AddressSpace, VAddr};
use super::linear::DisasmLine;
use crate::sh4::instruction::InstructionKind;

/// 레지스터 값 상태.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegValue {
    /// 값을 알 수 없음.
    Unknown,
    /// 상수 값으로 확정.
    Known(u32),
}

/// R0-R15 레지스터 상태.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegState {
    pub regs: [RegValue; 16],
}

impl RegState {
    /// 모든 레지스터를 Unknown으로 초기화.
    pub fn new() -> Self {
        Self {
            regs: [RegValue::Unknown; 16],
        }
    }

    /// 레지스터 값 조회.
    pub fn get(&self, idx: u8) -> RegValue {
        self.regs[idx as usize]
    }

    /// 레지스터 값 설정.
    pub fn set(&mut self, idx: u8, val: RegValue) {
        self.regs[idx as usize] = val;
    }
}

impl Default for RegState {
    fn default() -> Self {
        Self::new()
    }
}

/// 명령어의 대상 범용 레지스터(GPR) 인덱스 추출.
///
/// 메모리 로드, 시스템 레지스터 전송 등 GPR에 쓰는 명령어의
/// 대상 레지스터를 반환한다. 데이터플로우에서 catch-all로
/// 해당 레지스터를 Unknown 처리하는 데 사용.
fn extract_dest_gpr(kind: &InstructionKind) -> Option<u8> {
    use InstructionKind::*;
    match kind {
        // 메모리 로드 → Rn에 쓰기
        MovBLoad { rn, .. }
        | MovWLoad { rn, .. }
        | MovLLoad { rn, .. }
        | MovBLoadPostInc { rn, .. }
        | MovWLoadPostInc { rn, .. }
        | MovLLoadPostInc { rn, .. }
        | MovBR0LoadIndexed { rn, .. }
        | MovWR0LoadIndexed { rn, .. }
        | MovLR0LoadIndexed { rn, .. }
        | MovLDispLoad { rn, .. } => Some(rn.0),

        // R0에 로드하는 GBR/Disp 명령어
        MovBDispLoad { rm, .. } | MovWDispLoad { rm, .. } => Some(rm.0),

        // GBR 로드 (store=false면 R0에 로드)
        MovBGbr { store: false, .. }
        | MovWGbr { store: false, .. }
        | MovLGbr { store: false, .. } => Some(0),

        // 시스템 레지스터 → GPR
        MovT { rn } => Some(rn.0),
        StcGbr { rn }
        | StcVbr { rn }
        | StcSr { rn }
        | StcSsr { rn }
        | StcSpc { rn }
        | StcDbr { rn }
        | StcRnBank { rn, .. } => Some(rn.0),

        // STS → GPR
        StsMach { rn }
        | StsMacl { rn }
        | StsPr { rn }
        | StsFpscr { rn }
        | StsFpul { rn } => Some(rn.0),

        // LDC.L / LDS.L @Rm+  — Rm 증가 (post-increment)
        LdcLGbr { rm }
        | LdcLVbr { rm }
        | LdcLSr { rm }
        | LdcLSsr { rm }
        | LdcLSpc { rm }
        | LdcLDbr { rm }
        | LdcLRnBank { rm, .. }
        | LdsLMach { rm }
        | LdsLMacl { rm }
        | LdsLPr { rm }
        | LdsLFpscr { rm }
        | LdsLFpul { rm } => Some(rm.0),

        // STC.L / STS.L @-Rn — Rn 감소 (pre-decrement)
        StcLGbr { rn }
        | StcLVbr { rn }
        | StcLSr { rn }
        | StcLSsr { rn }
        | StcLSpc { rn }
        | StcLDbr { rn }
        | StcLRnBank { rn, .. }
        | StsLMach { rn }
        | StsLMacl { rn }
        | StsLPr { rn }
        | StsLFpscr { rn }
        | StsLFpul { rn } => Some(rn.0),

        // Pre-dec 스토어 — Rn 감소
        MovBStorePreDec { rn, .. }
        | MovWStorePreDec { rn, .. }
        | MovLStorePreDec { rn, .. } => Some(rn.0),

        // FPU 로드 — Rm post-inc
        FMovSLoadInc { rm, .. } => Some(rm.0),
        // FPU 스토어 — Rn pre-dec
        FMovSStoreDec { rn, .. } => Some(rn.0),

        // SwapB/SwapW/Xtrct — Rn에 결과
        SwapB { rn, .. } | SwapW { rn, .. } | Xtrct { rn, .. } => Some(rn.0),

        // Shad/Shld — Rn
        Shad { rn, .. } | Shld { rn, .. } => Some(rn.0),

        // Rotl/Rotr/Rotcl/Rotcr — Rn
        Rotl { rn } | Rotr { rn } | Rotcl { rn } | Rotcr { rn } => Some(rn.0),

        // Addc/Addv/Subc/Subv — Rn
        Addc { rn, .. } | Addv { rn, .. } | Subc { rn, .. } | Subv { rn, .. } => Some(rn.0),

        // Negc — Rn
        Negc { rn, .. } => Some(rn.0),

        // Div1 — Rn
        Div1 { rn, .. } => Some(rn.0),

        // MAC — PostInc 양쪽 레지스터 수정, 첫 번째만 반환
        // (두 번째는 별도 처리 필요하지만 Unknown 처리에는 충분)
        MacL { rm, .. } | MacW { rm, .. } => Some(rm.0),

        // TAS — Rn 메모리 수정이지만 GPR 자체는 불변
        // BSRF/BRAF — PR에 쓰기 (GPR 불변)
        // 분기, 비교, 스토어, NOP 등 — GPR 불변
        _ => None,
    }
}

/// 선형 디스어셈블리 결과에 대해 순방향 레지스터 값 추적 수행.
///
/// 반환값: 명령어 주소 → 해당 명령어 실행 후 레지스터 상태.
pub fn analyze_dataflow(
    lines: &[DisasmLine],
    space: &AddressSpace,
) -> BTreeMap<VAddr, RegState> {
    let mut result = BTreeMap::new();
    let mut state = RegState::new();

    for line in lines {
        step_instruction(line, space, &mut state);
        result.insert(line.addr, state.clone());
    }

    result
}

/// 단일 명령어를 실행하여 레지스터 상태 갱신.
fn step_instruction(line: &DisasmLine, space: &AddressSpace, state: &mut RegState) {
    use InstructionKind::*;

    match &line.instruction.kind {
        // --- MOV #imm, Rn (부호 확장 i8 → u32) ---
        MovImm { imm, rn } => {
            let val = *imm as i32 as u32;
            state.set(rn.0, RegValue::Known(val));
        }

        // --- MOV.L @(disp,PC), Rn — 리터럴풀에서 32비트 로드 ---
        MovLPcRel { rn, .. } => {
            if let Some(val) = line.literal_pool_value {
                state.set(rn.0, RegValue::Known(val));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }

        // --- MOV.W @(disp,PC), Rn — 리터럴풀에서 16비트 부호 확장 로드 ---
        MovWPcRel { rn, .. } => {
            // literal_pool_value는 u32로 읽으므로 직접 u16 읽기
            if let Some(pool_addr) = line.literal_pool_addr {
                if let Some(val16) = space.read_u16_le(pool_addr) {
                    let val = val16 as i16 as i32 as u32;
                    state.set(rn.0, RegValue::Known(val));
                } else {
                    state.set(rn.0, RegValue::Unknown);
                }
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }

        // --- MOV Rm, Rn ---
        MovReg { rm, rn } => {
            state.set(rn.0, state.get(rm.0));
        }

        // --- ADD #imm, Rn ---
        AddImm { imm, rn } => {
            if let RegValue::Known(v) = state.get(rn.0) {
                let result = v.wrapping_add(*imm as i32 as u32);
                state.set(rn.0, RegValue::Known(result));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }

        // --- ADD Rm, Rn ---
        Add { rm, rn } => {
            match (state.get(rm.0), state.get(rn.0)) {
                (RegValue::Known(a), RegValue::Known(b)) => {
                    state.set(rn.0, RegValue::Known(a.wrapping_add(b)));
                }
                _ => state.set(rn.0, RegValue::Unknown),
            }
        }

        // --- SUB Rm, Rn ---
        Sub { rm, rn } => {
            match (state.get(rm.0), state.get(rn.0)) {
                (RegValue::Known(a), RegValue::Known(b)) => {
                    state.set(rn.0, RegValue::Known(b.wrapping_sub(a)));
                }
                _ => state.set(rn.0, RegValue::Unknown),
            }
        }

        // --- 시프트 연산 ---
        Shll { rn } => propagate_unary(state, rn.0, |v| v << 1),
        Shlr { rn } => propagate_unary(state, rn.0, |v| v >> 1),
        Shll2 { rn } => propagate_unary(state, rn.0, |v| v << 2),
        Shlr2 { rn } => propagate_unary(state, rn.0, |v| v >> 2),
        Shll8 { rn } => propagate_unary(state, rn.0, |v| v << 8),
        Shlr8 { rn } => propagate_unary(state, rn.0, |v| v >> 8),
        Shll16 { rn } => propagate_unary(state, rn.0, |v| v << 16),
        Shlr16 { rn } => propagate_unary(state, rn.0, |v| v >> 16),
        Shal { rn } => propagate_unary(state, rn.0, |v| v << 1),

        Shar { rn } => propagate_unary(state, rn.0, |v| ((v as i32) >> 1) as u32),

        // --- 논리 연산 ---
        And { rm, rn } => {
            propagate_binary(state, rm.0, rn.0, |a, b| a & b);
        }
        Or { rm, rn } => {
            propagate_binary(state, rm.0, rn.0, |a, b| a | b);
        }
        Xor { rm, rn } => {
            propagate_binary(state, rm.0, rn.0, |a, b| a ^ b);
        }
        Not { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.0) {
                state.set(rn.0, RegValue::Known(!v));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }

        // --- 부호/제로 확장 ---
        ExtsB { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.0) {
                state.set(rn.0, RegValue::Known(v as u8 as i8 as i32 as u32));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }
        ExtsW { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.0) {
                state.set(rn.0, RegValue::Known(v as u16 as i16 as i32 as u32));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }
        ExtuB { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.0) {
                state.set(rn.0, RegValue::Known(v & 0xFF));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }
        ExtuW { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.0) {
                state.set(rn.0, RegValue::Known(v & 0xFFFF));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }

        // --- NEG Rm, Rn ---
        Neg { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.0) {
                state.set(rn.0, RegValue::Known((-(v as i32)) as u32));
            } else {
                state.set(rn.0, RegValue::Unknown);
            }
        }

        // --- DT Rn (Rn = Rn - 1) ---
        Dt { rn } => {
            propagate_unary(state, rn.0, |v| v.wrapping_sub(1));
        }

        // --- MOVA @(disp,PC), R0 ---
        Mova { .. } => {
            if let Some(pool_addr) = line.literal_pool_addr {
                state.set(0, RegValue::Known(pool_addr));
            } else {
                state.set(0, RegValue::Unknown);
            }
        }

        // --- 기타: 대상 GPR이 있으면 Unknown 처리 ---
        other => {
            if let Some(dest) = extract_dest_gpr(other) {
                state.set(dest, RegValue::Unknown);
            }
            // MAC 계열은 두 번째 레지스터도 수정
            match other {
                MacL { rn, .. } | MacW { rn, .. } => {
                    state.set(rn.0, RegValue::Unknown);
                }
                _ => {}
            }
        }
    }
}

/// 단항 연산 상수 전파 헬퍼.
fn propagate_unary(state: &mut RegState, rn: u8, op: impl FnOnce(u32) -> u32) {
    if let RegValue::Known(v) = state.get(rn) {
        state.set(rn, RegValue::Known(op(v)));
    } else {
        state.set(rn, RegValue::Unknown);
    }
}

/// 이항 연산 상수 전파 헬퍼 (Rm op Rn → Rn).
fn propagate_binary(state: &mut RegState, rm: u8, rn: u8, op: impl FnOnce(u32, u32) -> u32) {
    match (state.get(rm), state.get(rn)) {
        (RegValue::Known(a), RegValue::Known(b)) => {
            state.set(rn, RegValue::Known(op(a, b)));
        }
        _ => state.set(rn, RegValue::Unknown),
    }
}

/// 레지스터 상태를 사람이 읽기 좋은 문자열로 포맷.
///
/// 예: `"; R4=16, R5=0x0EDE8C"` (작은 값은 10진수, 큰 값은 16진수)
/// Known 레지스터가 없으면 빈 문자열 반환.
pub fn format_reg_state(state: &RegState) -> String {
    let mut parts = Vec::new();
    for i in 0..16u8 {
        if let RegValue::Known(v) = state.get(i) {
            let formatted = if v <= 255 {
                format!("R{}={}", i, v as i32)
            } else {
                format!("R{}=0x{:06X}", i, v)
            };
            parts.push(formatted);
        }
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("; {}", parts.join(", "))
    }
}

#[cfg(test)]
#[path = "dataflow_tests.rs"]
mod tests;
