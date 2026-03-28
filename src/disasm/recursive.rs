//! 재귀적 (제어흐름 추적) 디스어셈블러.
//!
//! DC(SH-4) 용: 리틀엔디언 옵코드/리터럴풀, DC 메모리 맵.

#![allow(dead_code)]

use std::collections::{HashSet, VecDeque};

use super::address::{AddressSpace, VAddr};
use super::analysis::{AnalysisDb, XRef, XRefKind};
use super::linear::DisasmLine;
use crate::sh4::{self, FlowKind, InstructionKind, Reg};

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
            let inst = sh4::decode(opcode);

            self.db.mark_code(pc);

            let branch_target = inst.branch_target(pc);
            let literal_pool_addr = inst.literal_pool_addr(pc);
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
                instruction: inst.clone(),
                branch_target, literal_pool_addr, literal_pool_value,
            };
            self.db.instructions.insert(pc, line);

            match inst.flow {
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
                    if let InstructionKind::Jmp { rm } = inst.kind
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
                    if let InstructionKind::Jsr { rm } = inst.kind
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
            let inst = sh4::decode(opcode);
            self.db.mark_code(delay_pc);

            let literal_pool_addr = inst.literal_pool_addr(delay_pc);
            let literal_pool_value = literal_pool_addr.and_then(|a| self.space.read_u32_le(a));

            if let Some(pool_addr) = literal_pool_addr
                && let Some(value) = literal_pool_value {
                    self.db.mark_literal_pool(pool_addr, value);
                    self.db.add_xref(XRef {
                        from: delay_pc, to: pool_addr, kind: XRefKind::LiteralPoolRef,
                    });
                }

            let line = DisasmLine {
                addr: delay_pc, opcode, instruction: inst,
                branch_target: None, literal_pool_addr, literal_pool_value,
            };
            self.db.instructions.insert(delay_pc, line);
        }
    }

    fn resolve_register_target(&self, jsr_pc: VAddr, target_reg: Reg) -> Option<VAddr> {
        for offset in (2..=40).step_by(2) {
            let check_addr = jsr_pc.checked_sub(offset)?;
            if let Some(line) = self.db.instructions.get(&check_addr) {
                match &line.instruction.kind {
                    InstructionKind::MovLPcRel { rn, .. } if *rn == target_reg => {
                        return line.literal_pool_value;
                    }
                    _ => {
                        if instruction_writes_reg(&line.instruction.kind, target_reg) {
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

/// 명령어가 지정 레지스터에 쓰는지 확인.
fn instruction_writes_reg(kind: &InstructionKind, reg: Reg) -> bool {
    match kind {
        InstructionKind::MovImm { rn, .. }
        | InstructionKind::MovWPcRel { rn, .. }
        | InstructionKind::MovLPcRel { rn, .. }
        | InstructionKind::MovReg { rn, .. }
        | InstructionKind::MovBLoad { rn, .. }
        | InstructionKind::MovWLoad { rn, .. }
        | InstructionKind::MovLLoad { rn, .. }
        | InstructionKind::MovBLoadPostInc { rn, .. }
        | InstructionKind::MovWLoadPostInc { rn, .. }
        | InstructionKind::MovLLoadPostInc { rn, .. }
        | InstructionKind::MovBR0LoadIndexed { rn, .. }
        | InstructionKind::MovWR0LoadIndexed { rn, .. }
        | InstructionKind::MovLR0LoadIndexed { rn, .. }
        | InstructionKind::MovLDispLoad { rn, .. }
        | InstructionKind::Add { rn, .. }
        | InstructionKind::AddImm { rn, .. }
        | InstructionKind::Addc { rn, .. }
        | InstructionKind::Addv { rn, .. }
        | InstructionKind::Sub { rn, .. }
        | InstructionKind::Subc { rn, .. }
        | InstructionKind::Subv { rn, .. }
        | InstructionKind::Neg { rn, .. }
        | InstructionKind::Negc { rn, .. }
        | InstructionKind::Not { rn, .. }
        | InstructionKind::And { rn, .. }
        | InstructionKind::Or { rn, .. }
        | InstructionKind::Xor { rn, .. }
        | InstructionKind::Xtrct { rn, .. }
        | InstructionKind::Div1 { rn, .. }
        | InstructionKind::ExtsB { rn, .. }
        | InstructionKind::ExtsW { rn, .. }
        | InstructionKind::ExtuB { rn, .. }
        | InstructionKind::ExtuW { rn, .. }
        | InstructionKind::SwapB { rn, .. }
        | InstructionKind::SwapW { rn, .. }
        | InstructionKind::Dt { rn }
        | InstructionKind::MovT { rn }
        | InstructionKind::Shll { rn }
        | InstructionKind::Shlr { rn }
        | InstructionKind::Shal { rn }
        | InstructionKind::Shar { rn }
        | InstructionKind::Shll2 { rn }
        | InstructionKind::Shlr2 { rn }
        | InstructionKind::Shll8 { rn }
        | InstructionKind::Shlr8 { rn }
        | InstructionKind::Shll16 { rn }
        | InstructionKind::Shlr16 { rn }
        | InstructionKind::Rotl { rn }
        | InstructionKind::Rotr { rn }
        | InstructionKind::Rotcl { rn }
        | InstructionKind::Rotcr { rn }
        | InstructionKind::Shad { rn, .. }
        | InstructionKind::Shld { rn, .. }
        | InstructionKind::StcGbr { rn }
        | InstructionKind::StcVbr { rn }
        | InstructionKind::StcSr { rn }
        | InstructionKind::StcSsr { rn }
        | InstructionKind::StcSpc { rn }
        | InstructionKind::StcDbr { rn }
        | InstructionKind::StcRnBank { rn, .. }
        | InstructionKind::StsMach { rn }
        | InstructionKind::StsMacl { rn }
        | InstructionKind::StsPr { rn }
        | InstructionKind::StsFpscr { rn }
        | InstructionKind::StsFpul { rn } => *rn == reg,

        InstructionKind::MovBDispLoad { .. }
        | InstructionKind::MovWDispLoad { .. }
        | InstructionKind::Mova { .. }
        | InstructionKind::MovBGbr { store: false, .. }
        | InstructionKind::MovWGbr { store: false, .. }
        | InstructionKind::MovLGbr { store: false, .. } => reg == Reg::R0,

        // FPU 명령어는 GP 레지스터를 쓰지 않음
        _ => false,
    }
}

#[cfg(test)]
#[path = "recursive_tests.rs"]
mod tests;
