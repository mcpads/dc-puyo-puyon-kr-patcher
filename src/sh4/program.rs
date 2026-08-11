//! Origin-bound wrapper over the checked `retro-typed-isa` SH-4 assembler.

use super::{GAME_FPSCR, Instruction, Register};

/// SH-4 program builder tied to its Dreamcast load address.
pub struct ProgramAssembler {
    assembler: ::sh4::Assembler,
    origin: u32,
    instruction_bytes: u32,
}

impl ProgramAssembler {
    pub fn new(origin: u32) -> Self {
        Self {
            assembler: ::sh4::Assembler::new(),
            origin,
            instruction_bytes: 0,
        }
    }

    /// Address at which the next instruction will be emitted.
    pub fn next_instruction_address(&self) -> u32 {
        self.origin
            .checked_add(self.instruction_bytes)
            .expect("SH-4 program address overflow")
    }

    pub fn emit(&mut self, instruction: Instruction) {
        self.assembler.emit(instruction);
        self.instruction_bytes = self
            .instruction_bytes
            .checked_add(2)
            .expect("SH-4 program size overflow");
    }

    pub fn nop(&mut self) {
        self.emit(Instruction::Nop);
    }

    pub fn label(&mut self, name: &str) {
        self.assembler.label(name);
    }

    pub fn bra(&mut self, label: &str) {
        self.assembler.bra(label);
        self.advance_instruction();
    }

    pub fn bsr(&mut self, label: &str) {
        self.assembler.bsr(label);
        self.advance_instruction();
    }

    pub fn bf(&mut self, label: &str) {
        self.assembler.bf(label);
        self.advance_instruction();
    }

    pub fn bt(&mut self, label: &str) {
        self.assembler.bt(label);
        self.advance_instruction();
    }

    pub fn load_long_literal(&mut self, value: u32, register: Register) {
        self.assembler.mov_l_literal(value, register);
        self.advance_instruction();
    }

    pub fn load_word_literal(&mut self, value: u16, register: Register) {
        self.assembler.mov_w_literal(value, register);
        self.advance_instruction();
    }

    pub fn finish(self) -> Result<Vec<u8>, ::sh4::AssemblerError> {
        self.assembler
            .assemble(self.origin, GAME_FPSCR)
            .map(::sh4::AssembledProgram::into_bytes)
    }

    fn advance_instruction(&mut self) {
        self.instruction_bytes = self
            .instruction_bytes
            .checked_add(2)
            .expect("SH-4 program size overflow");
    }
}
