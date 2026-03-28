//! 선형 디스어셈블리.
//!
//! 주소 범위 내의 모든 2바이트 워드를 명령어로 디코딩.

use super::address::{AddressSpace, VAddr};
use crate::sh4::{self, Instruction};

/// 디스어셈블된 한 줄.
#[derive(Debug, Clone)]
pub struct DisasmLine {
    pub addr: VAddr,
    pub opcode: u16,
    pub instruction: Instruction,
    pub branch_target: Option<VAddr>,
    pub literal_pool_addr: Option<VAddr>,
    pub literal_pool_value: Option<u32>,
}

/// 선형 디스어셈블리 수행. 옵코드를 리틀엔디언으로 읽음.
pub fn disassemble_linear(space: &AddressSpace, start: VAddr, end: VAddr) -> Vec<DisasmLine> {
    let mut lines = Vec::new();
    let mut pc = start;

    while pc < end {
        let Some(opcode) = space.read_u16_le(pc) else {
            break;
        };
        let inst = sh4::decode(opcode);

        let branch_target = inst.branch_target(pc);
        let literal_pool_addr = inst.literal_pool_addr(pc);
        // 리터럴풀 값도 리틀엔디언으로 읽기
        let literal_pool_value = literal_pool_addr.and_then(|a| space.read_u32_le(a));

        lines.push(DisasmLine {
            addr: pc,
            opcode,
            instruction: inst,
            branch_target,
            literal_pool_addr,
            literal_pool_value,
        });

        pc += 2;
    }

    lines
}

impl std::fmt::Display for DisasmLine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:08X}: {:04X}  {}", self.addr, self.opcode, self.instruction)?;
        if let Some(target) = self.branch_target {
            write!(f, "  ; -> 0x{target:08X}")?;
        }
        if let Some(value) = self.literal_pool_value {
            write!(f, "  ; =0x{value:08X}")?;
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "linear_tests.rs"]
mod tests;
