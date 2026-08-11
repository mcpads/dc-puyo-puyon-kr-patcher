//! 선형 디스어셈블리.
//!
//! 주소 범위 내의 모든 2바이트 워드를 명령어로 디코딩.

use super::address::{AddressSpace, VAddr};
use crate::sh4::{self, DecodedWord, Instruction};

/// 디스어셈블된 한 줄.
#[derive(Debug, Clone)]
pub struct DisasmLine {
    pub addr: VAddr,
    pub opcode: u16,
    pub instruction: DecodedWord,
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
        let decoded = sh4::classify_game_word(opcode);
        let (branch_target, literal_pool_addr) = match decoded {
            DecodedWord::Instruction(instruction) => {
                let analysis = sh4::analyze_game_instruction(&instruction, pc)
                    .expect("aligned decoded SH-4 instruction must have static semantics");
                (analysis.branch_target, analysis.literal_pool_address)
            }
            DecodedWord::Unknown { .. } => (None, None),
        };
        // 리터럴풀 값도 리틀엔디언으로 읽기
        let literal_pool_value = literal_pool_addr.and_then(|a| space.read_u32_le(a));

        lines.push(DisasmLine {
            addr: pc,
            opcode,
            instruction: decoded,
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
        write!(
            f,
            "{:08X}: {:04X}  {}",
            self.addr,
            self.opcode,
            self.instruction_text()
        )?;
        if let Some(target) = self.branch_target {
            write!(f, "  ; -> 0x{target:08X}")?;
        }
        if let Some(value) = self.literal_pool_value {
            write!(f, "  ; =0x{value:08X}")?;
        }
        Ok(())
    }
}

impl DisasmLine {
    /// Return the typed instruction, or `None` for a reserved opcode word.
    pub fn typed_instruction(&self) -> Option<&Instruction> {
        match &self.instruction {
            DecodedWord::Instruction(instruction) => Some(instruction),
            DecodedWord::Unknown { .. } => None,
        }
    }

    /// Render either the typed instruction or an explicit reserved-word marker.
    pub fn instruction_text(&self) -> String {
        match &self.instruction {
            DecodedWord::Instruction(instruction) => instruction.to_string(),
            DecodedWord::Unknown { word } => format!(".WORD 0x{word:04X}"),
        }
    }
}

#[cfg(test)]
#[path = "linear_tests.rs"]
mod tests;
