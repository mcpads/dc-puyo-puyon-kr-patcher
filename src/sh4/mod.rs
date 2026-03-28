//! SH-4 명령어 디코더/인코더 (드림캐스트 CPU).

pub mod asm;
pub mod decode;
pub mod encode;
mod display;
pub mod instruction;

pub use decode::decode;
pub use instruction::{FlowKind, Instruction, InstructionKind, Reg};
