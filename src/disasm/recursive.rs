//! 재귀적 (제어흐름 추적) 디스어셈블러.
//!
//! DC(SH-4) 용: 리틀엔디언 옵코드/리터럴풀, DC 메모리 맵.

#![allow(dead_code)]

use std::collections::{HashSet, VecDeque};

use super::address::{AddressSpace, VAddr};
use super::analysis::{AnalysisDb, XRef, XRefKind};
use super::linear::DisasmLine;
use crate::sh4::{self, DecodedWord, FlowKind, Instruction, Register};

pub struct RecursiveDisassembler<'a> {
    space: &'a AddressSpace,
    db: AnalysisDb,
    queue: VecDeque<VAddr>,
    visited: HashSet<VAddr>,
}

impl<'a> RecursiveDisassembler<'a> {
    pub fn new(space: &'a AddressSpace) -> Self {
        Self {
            space,
            db: AnalysisDb::new(),
            queue: VecDeque::new(),
            visited: HashSet::new(),
        }
    }

    pub fn add_entry_point(&mut self, addr: VAddr, name: Option<String>) {
        self.db.mark_function(addr, name);
        self.queue.push_back(addr);
    }

    pub fn run(mut self) -> AnalysisDb {
        while let Some(addr) = self.queue.pop_front() {
            if self.visited.contains(&addr) { continue; }
            self.analyze_block(addr);
        }
        self.db
    }

    pub fn run_deep(mut self) -> AnalysisDb {
        while let Some(addr) = self.queue.pop_front() {
            if self.visited.contains(&addr) { continue; }
            self.analyze_block(addr);
        }

        loop {
            let new_entries: Vec<VAddr> = self.db.literal_pool_values
                .values()
                .filter(|&&v| is_plausible_code_addr(v) && !self.visited.contains(&v))
                .copied()
                .collect();

            if new_entries.is_empty() { break; }

            for addr in new_entries {
                if !self.visited.contains(&addr) {
                    self.db.mark_function(addr, None);
                    self.queue.push_back(addr);
                }
            }

            while let Some(addr) = self.queue.pop_front() {
                if self.visited.contains(&addr) { continue; }
                self.analyze_block(addr);
            }
        }

        self.db
    }

    fn analyze_block(&mut self, start: VAddr) {
        let mut pc = start;

        loop {
            if self.visited.contains(&pc) { break; }
            self.visited.insert(pc);

            // SH-4: 옵코드를 리틀엔디언으로 읽기
            let Some(opcode) = self.space.read_u16_le(pc) else { break; };
            let decoded = sh4::classify_game_word(opcode);

            self.db.mark_code(pc);

            let (flow, branch_target, literal_pool_addr) = match decoded {
                DecodedWord::Instruction(instruction) => {
                    let analysis = sh4::analyze_game_instruction(&instruction, pc)
                        .expect("aligned decoded SH-4 instruction must have static semantics");
                    (
                        analysis.flow,
                        analysis.branch_target,
                        analysis.literal_pool_address,
                    )
                }
                DecodedWord::Unknown { .. } => (FlowKind::Normal, None, None),
            };
            // 리터럴풀 값도 리틀엔디언으로 읽기
            let literal_pool_value = literal_pool_addr.and_then(|a| self.space.read_u32_le(a));

            if let Some(pool_addr) = literal_pool_addr
                && let Some(value) = literal_pool_value {
                    self.db.mark_literal_pool(pool_addr, value);
                    self.db.add_xref(XRef {
                        from: pc, to: pool_addr, kind: XRefKind::LiteralPoolRef,
                    });
                    if is_plausible_code_addr(value) {
                        self.db.add_xref(XRef {
                            from: pool_addr, to: value, kind: XRefKind::IndirectRef,
                        });
                    }
                }

            let line = DisasmLine {
                addr: pc, opcode,
                instruction: decoded,
                branch_target, literal_pool_addr, literal_pool_value,
            };
            self.db.instructions.insert(pc, line);

            match flow {
                FlowKind::Normal => { pc += 2; continue; }

                FlowKind::ConditionalBranch => {
                    if let Some(target) = branch_target {
                        self.db.add_xref(XRef { from: pc, to: target, kind: XRefKind::ConditionalBranch });
                        self.enqueue(target);
                    }
                    pc += 2;
                    continue;
                }

                FlowKind::ConditionalBranchDelayed => {
                    self.decode_delay_slot(pc);
                    if let Some(target) = branch_target {
                        self.db.add_xref(XRef { from: pc, to: target, kind: XRefKind::ConditionalBranch });
                        self.enqueue(target);
                    }
                    pc += 4;
                    continue;
                }

                FlowKind::UnconditionalBranch => {
                    self.decode_delay_slot(pc);
                    if let Some(target) = branch_target {
                        self.db.add_xref(XRef { from: pc, to: target, kind: XRefKind::Branch });
                        self.enqueue(target);
                    }
                    if let DecodedWord::Instruction(Instruction::Jmp { rm }) = decoded
                        && let Some(target) = self.resolve_register_target(pc, rm) {
                            self.db.add_xref(XRef { from: pc, to: target, kind: XRefKind::Branch });
                            self.enqueue(target);
                        }
                    break;
                }

                FlowKind::Call => {
                    self.decode_delay_slot(pc);
                    if let Some(target) = branch_target {
                        self.db.mark_function(target, None);
                        self.db.add_xref(XRef { from: pc, to: target, kind: XRefKind::Call });
                        self.enqueue(target);
                    }
                    if let DecodedWord::Instruction(Instruction::Jsr { rm }) = decoded
                        && let Some(target) = self.resolve_register_target(pc, rm) {
                            self.db.mark_function(target, None);
                            self.db.add_xref(XRef { from: pc, to: target, kind: XRefKind::Call });
                            self.enqueue(target);
                        }
                    pc += 4;
                    continue;
                }

                FlowKind::Return | FlowKind::ExceptionReturn => {
                    self.decode_delay_slot(pc);
                    break;
                }
            }
        }
    }

    fn decode_delay_slot(&mut self, branch_pc: VAddr) {
        let delay_pc = branch_pc + 2;
        if self.visited.contains(&delay_pc) { return; }
        self.visited.insert(delay_pc);

        if let Some(opcode) = self.space.read_u16_le(delay_pc) {
            let decoded = sh4::classify_game_word(opcode);
            self.db.mark_code(delay_pc);

            let literal_pool_addr = match decoded {
                DecodedWord::Instruction(instruction) => sh4::analyze_game_instruction(
                    &instruction,
                    delay_pc,
                )
                .expect("aligned decoded SH-4 instruction must have static semantics")
                .literal_pool_address,
                DecodedWord::Unknown { .. } => None,
            };
            let literal_pool_value = literal_pool_addr.and_then(|a| self.space.read_u32_le(a));

            if let Some(pool_addr) = literal_pool_addr
                && let Some(value) = literal_pool_value {
                    self.db.mark_literal_pool(pool_addr, value);
                    self.db.add_xref(XRef {
                        from: delay_pc, to: pool_addr, kind: XRefKind::LiteralPoolRef,
                    });
                }

            let line = DisasmLine {
                addr: delay_pc, opcode, instruction: decoded,
                branch_target: None, literal_pool_addr, literal_pool_value,
            };
            self.db.instructions.insert(delay_pc, line);
        }
    }

    fn resolve_register_target(&self, jsr_pc: VAddr, target_reg: Register) -> Option<VAddr> {
        for offset in (2..=40).step_by(2) {
            let check_addr = jsr_pc.checked_sub(offset)?;
            if let Some(line) = self.db.instructions.get(&check_addr) {
                let Some(instruction) = line.typed_instruction() else {
                    continue;
                };
                match instruction {
                    Instruction::MovLPcRel { rn, .. } if *rn == target_reg => {
                        return line.literal_pool_value;
                    }
                    _ => {
                        let written = sh4::written_general_registers(instruction, check_addr)
                            .expect("aligned decoded SH-4 instruction must have static semantics");
                        if written.contains(&target_reg) {
                            return None;
                        }
                    }
                }
            }
        }
        None
    }

    fn enqueue(&mut self, addr: VAddr) {
        if !self.visited.contains(&addr) {
            self.queue.push_back(addr);
        }
    }
}

/// DC Main RAM 내의 코드 주소인지 확인.
///
/// P0/P1/P2 가상 주소 대응: `addr & 0x1FFF_FFFF`로 마스킹 후
/// 0x0C00_0000..0x0D00_0000 범위 체크.
fn is_plausible_code_addr(addr: VAddr) -> bool {
    let phys = addr & 0x1FFF_FFFF;
    (0x0C00_0000..0x0D00_0000).contains(&phys) && addr.is_multiple_of(2)
}

#[cfg(test)]
#[path = "recursive_tests.rs"]
mod tests;
