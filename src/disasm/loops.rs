//! 백엣지 기반 루프 감지 및 반복 횟수 추정.
//!
//! AnalysisDb의 xref 정보에서 백엣지(from >= to)를 찾아 루프를 식별하고,
//! CMP/DT 명령어를 역추적하여 반복 횟수를 추정한다.

use super::address::VAddr;
use super::analysis::{AnalysisDb, XRefKind};
use crate::sh4::{self, Instruction, Register};

/// 감지된 루프 정보.
#[derive(Debug, Clone)]
pub struct Loop {
    /// 백엣지 대상 — 루프 시작 주소.
    pub header: VAddr,
    /// 백엣지 발생 위치 — 루프 끝에서 되돌아가는 분기 주소.
    pub backedge_from: VAddr,
    /// 추정 반복 횟수 (CMP/DT 분석 결과).
    pub estimated_bound: Option<u32>,
    /// 비교에 사용된 상수값.
    pub bound_constant: Option<u32>,
}

/// AnalysisDb에서 백엣지를 찾아 루프를 감지한다.
///
/// 백엣지: Branch 또는 ConditionalBranch xref 중 from >= to인 것.
/// 결과는 header 주소로 정렬되며, (header, backedge_from) 쌍으로 중복 제거.
pub fn detect_loops(db: &AnalysisDb) -> Vec<Loop> {
    let mut loops = Vec::new();

    // 모든 xref를 순회하여 백엣지 찾기
    for (target, xrefs) in &db.xrefs_to {
        for xref in xrefs {
            // Branch 또는 ConditionalBranch만 고려
            let is_branch = matches!(
                xref.kind,
                XRefKind::Branch | XRefKind::ConditionalBranch
            );
            if !is_branch {
                continue;
            }

            // 백엣지 조건: from >= to (뒤쪽에서 앞쪽으로 분기)
            if xref.from >= *target {
                let (estimated_bound, bound_constant) =
                    match find_loop_bound(db, xref.from) {
                        Some((est, cst)) => (Some(est), Some(cst)),
                        None => (None, None),
                    };

                loops.push(Loop {
                    header: *target,
                    backedge_from: xref.from,
                    estimated_bound,
                    bound_constant,
                });
            }
        }
    }

    // header로 정렬, 같은 header면 backedge_from으로 정렬
    loops.sort_by_key(|l| (l.header, l.backedge_from));

    // (header, backedge_from) 쌍으로 중복 제거
    loops.dedup_by_key(|l| (l.header, l.backedge_from));

    loops
}

/// 백엣지 주소에서 역방향 스캔하여 루프 반복 횟수를 추정한다.
///
/// 백엣지 직전(최대 10개 명령어)에서 CMP 또는 DT 명령어를 찾고,
/// 비교 상수를 역추적하여 반복 횟수를 반환한다.
///
/// 반환값: (estimated_bound, constant_value)
fn find_loop_bound(db: &AnalysisDb, backedge_addr: VAddr) -> Option<(u32, u32)> {
    // 백엣지 주소에서 역방향으로 최대 10개 명령어(20바이트) 스캔
    for offset in (2..=20u32).step_by(2) {
        let check_addr = backedge_addr.checked_sub(offset)?;
        let line = db.instructions.get(&check_addr)?;

        let Some(instruction) = line.typed_instruction() else {
            continue;
        };
        match instruction {
            // CMP/EQ #imm, R0 — 즉시값으로 비교
            Instruction::CmpEqImm { imm } => {
                let val = *imm as i32 as u32;
                return Some((val, val));
            }

            // CMP/GE Rm, Rn — Rm의 값을 역추적
            Instruction::CmpGe { rm, .. } => {
                let val = backtrack_register_value(db, check_addr, rm.index())?;
                return Some((val, val));
            }

            // CMP/GT Rm, Rn — Rm의 값을 역추적
            Instruction::CmpGt { rm, .. } => {
                let val = backtrack_register_value(db, check_addr, rm.index())?;
                return Some((val, val));
            }

            // CMP/HI Rm, Rn — 부호 없는 대소 비교
            Instruction::CmpHi { rm, .. } => {
                let val = backtrack_register_value(db, check_addr, rm.index())?;
                return Some((val, val));
            }

            // CMP/HS Rm, Rn — 부호 없는 이상 비교
            Instruction::CmpHs { rm, .. } => {
                let val = backtrack_register_value(db, check_addr, rm.index())?;
                return Some((val, val));
            }

            // DT Rn — Decrement and Test: 초기값이 반복 횟수
            Instruction::Dt { rn } => {
                let val = backtrack_register_value(db, check_addr, rn.index())?;
                return Some((val, val));
            }

            _ => continue,
        }
    }

    None
}

/// 대상 레지스터에 마지막으로 기록된 상수값을 역추적한다.
///
/// from_addr에서 역방향으로 최대 40바이트를 탐색하며,
/// MOV #imm 또는 MOV.L @(x,PC)로 설정된 값을 찾는다.
/// 다른 명령어가 대상 레지스터를 덮어쓰면 탐색을 중단한다.
fn backtrack_register_value(db: &AnalysisDb, from_addr: VAddr, reg_idx: u8) -> Option<u32> {
    let target_reg = Register::new(reg_idx)?;

    for offset in (2..=40u32).step_by(2) {
        let check_addr = from_addr.checked_sub(offset)?;
        let line = db.instructions.get(&check_addr)?;

        let Some(instruction) = line.typed_instruction() else {
            continue;
        };
        match instruction {
            // MOV #imm, Rn — 즉시값 로드
            Instruction::MovImm { imm, rn } if *rn == target_reg => {
                // 부호 확장된 i8 → u32 변환
                return Some(*imm as i32 as u32);
            }

            // MOV.L @(disp,PC), Rn — 리터럴풀에서 로드
            Instruction::MovLPcRel { rn, .. } if *rn == target_reg => {
                return line.literal_pool_value;
            }

            // 대상 레지스터를 덮어쓰는 다른 명령어 → 탐색 중단
            _ => {
                let written = sh4::written_general_registers(instruction, check_addr)
                    .expect("aligned decoded SH-4 instruction must have static semantics");
                if written.contains(&target_reg) {
                    return None;
                }
            }
        }
    }

    None
}

#[cfg(test)]
#[path = "loops_tests.rs"]
mod tests;
