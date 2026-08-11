//! 레지스터 데이터플로우 분석 — 상수 전파를 통한 레지스터 값 추적.
//!
//! 선형 디스어셈블리 결과를 순방향으로 스캔하며 각 명령어 실행 후
//! R0-R15의 값을 가능한 한 상수로 추적한다.

#![allow(dead_code)]

use std::collections::BTreeMap;

use super::address::{AddressSpace, VAddr};
use super::linear::DisasmLine;
use crate::sh4::Instruction;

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
    use Instruction::*;

    let Some(instruction) = line.typed_instruction() else {
        return;
    };

    match instruction {
        // --- MOV #imm, Rn (부호 확장 i8 → u32) ---
        MovImm { imm, rn } => {
            let val = *imm as i32 as u32;
            state.set(rn.index(), RegValue::Known(val));
        }

        // --- MOV.L @(disp,PC), Rn — 리터럴풀에서 32비트 로드 ---
        MovLPcRel { rn, .. } => {
            if let Some(val) = line.literal_pool_value {
                state.set(rn.index(), RegValue::Known(val));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }

        // --- MOV.W @(disp,PC), Rn — 리터럴풀에서 16비트 부호 확장 로드 ---
        MovWPcRel { rn, .. } => {
            // literal_pool_value는 u32로 읽으므로 직접 u16 읽기
            if let Some(pool_addr) = line.literal_pool_addr {
                if let Some(val16) = space.read_u16_le(pool_addr) {
                    let val = val16 as i16 as i32 as u32;
                    state.set(rn.index(), RegValue::Known(val));
                } else {
                    state.set(rn.index(), RegValue::Unknown);
                }
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }

        // --- MOV Rm, Rn ---
        MovReg { rm, rn } => {
            state.set(rn.index(), state.get(rm.index()));
        }

        // --- ADD #imm, Rn ---
        AddImm { imm, rn } => {
            if let RegValue::Known(v) = state.get(rn.index()) {
                let result = v.wrapping_add(*imm as i32 as u32);
                state.set(rn.index(), RegValue::Known(result));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }

        // --- ADD Rm, Rn ---
        Add { rm, rn } => {
            match (state.get(rm.index()), state.get(rn.index())) {
                (RegValue::Known(a), RegValue::Known(b)) => {
                    state.set(rn.index(), RegValue::Known(a.wrapping_add(b)));
                }
                _ => state.set(rn.index(), RegValue::Unknown),
            }
        }

        // --- SUB Rm, Rn ---
        Sub { rm, rn } => {
            match (state.get(rm.index()), state.get(rn.index())) {
                (RegValue::Known(a), RegValue::Known(b)) => {
                    state.set(rn.index(), RegValue::Known(b.wrapping_sub(a)));
                }
                _ => state.set(rn.index(), RegValue::Unknown),
            }
        }

        // --- 시프트 연산 ---
        Shll { rn } => propagate_unary(state, rn.index(), |v| v << 1),
        Shlr { rn } => propagate_unary(state, rn.index(), |v| v >> 1),
        Shll2 { rn } => propagate_unary(state, rn.index(), |v| v << 2),
        Shlr2 { rn } => propagate_unary(state, rn.index(), |v| v >> 2),
        Shll8 { rn } => propagate_unary(state, rn.index(), |v| v << 8),
        Shlr8 { rn } => propagate_unary(state, rn.index(), |v| v >> 8),
        Shll16 { rn } => propagate_unary(state, rn.index(), |v| v << 16),
        Shlr16 { rn } => propagate_unary(state, rn.index(), |v| v >> 16),
        Shal { rn } => propagate_unary(state, rn.index(), |v| v << 1),

        Shar { rn } => propagate_unary(state, rn.index(), |v| ((v as i32) >> 1) as u32),

        // --- 논리 연산 ---
        And { rm, rn } => {
            propagate_binary(state, rm.index(), rn.index(), |a, b| a & b);
        }
        Or { rm, rn } => {
            propagate_binary(state, rm.index(), rn.index(), |a, b| a | b);
        }
        Xor { rm, rn } => {
            propagate_binary(state, rm.index(), rn.index(), |a, b| a ^ b);
        }
        Not { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.index()) {
                state.set(rn.index(), RegValue::Known(!v));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }

        // --- 부호/제로 확장 ---
        ExtsB { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.index()) {
                state.set(rn.index(), RegValue::Known(v as u8 as i8 as i32 as u32));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }
        ExtsW { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.index()) {
                state.set(rn.index(), RegValue::Known(v as u16 as i16 as i32 as u32));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }
        ExtuB { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.index()) {
                state.set(rn.index(), RegValue::Known(v & 0xFF));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }
        ExtuW { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.index()) {
                state.set(rn.index(), RegValue::Known(v & 0xFFFF));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }

        // --- NEG Rm, Rn ---
        Neg { rm, rn } => {
            if let RegValue::Known(v) = state.get(rm.index()) {
                state.set(rn.index(), RegValue::Known((-(v as i32)) as u32));
            } else {
                state.set(rn.index(), RegValue::Unknown);
            }
        }

        // --- DT Rn (Rn = Rn - 1) ---
        Dt { rn } => {
            propagate_unary(state, rn.index(), |v| v.wrapping_sub(1));
        }

        // --- MOVA @(disp,PC), R0 ---
        Mova { .. } => {
            if let Some(pool_addr) = line.literal_pool_addr {
                state.set(0, RegValue::Known(pool_addr));
            } else {
                state.set(0, RegValue::Unknown);
            }
        }

        // --- 기타: typed static semantics가 쓰기로 표시한 GPR을 Unknown 처리 ---
        other => {
            let written = crate::sh4::written_general_registers(other, line.addr)
                .expect("aligned decoded SH-4 instruction must have static semantics");
            for register in written {
                state.set(register.index(), RegValue::Unknown);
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
