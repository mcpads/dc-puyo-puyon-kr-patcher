//! SH-4 명령어 디코더/인코더 (드림캐스트 CPU).

//! Dreamcast SH-4 profile and project-specific assembly boundary.

mod program;

pub use ::sh4::{
    DecodedWord, FloatRegister, FpscrState, FpuPrecision, FpuTransferSize, Instruction, Register,
};
pub use program::ProgramAssembler;

use ::sh4::{
    AnalysisPoint, FloatBank, GeneralRegisterBank, GeneralRegisterLocation, Location, Sh4Pr0Sz0,
    classify_word, encode_word,
};
use typed_isa_core::{AccessKind, ControlAction, ControlTarget, StaticSemantics};

/// FPSCR interpretation used by the Dreamcast code patched by this project.
pub const GAME_FPSCR: FpscrState = FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single);

/// Project-level control-flow category used by the recursive disassembler.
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

/// Static facts consumed by the project's disassembler.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InstructionAnalysis {
    pub flow: FlowKind,
    pub branch_target: Option<u32>,
    pub literal_pool_address: Option<u32>,
}

/// Classify one Dreamcast SH-4 word without losing reserved words.
pub fn classify_game_word(word: u16) -> DecodedWord {
    classify_word(word, GAME_FPSCR)
}

/// Encode a project-generated instruction, failing closed on an invalid typed form.
pub fn encode_instruction(instruction: &Instruction) -> u16 {
    encode_word(instruction).expect("project-generated SH-4 instruction must be encodable")
}

/// Derive placed control-flow and PC-relative reference facts for one instruction.
pub fn analyze_game_instruction(
    instruction: &Instruction,
    location: u32,
) -> Result<InstructionAnalysis, ::sh4::SemanticError> {
    let point = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        location,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    let semantics = Sh4Pr0Sz0::semantics(instruction, &point)?;
    let control = &semantics.control_flow;

    let flow = match &control.action {
        ControlAction::Continue | ControlAction::Boundary(_) => FlowKind::Normal,
        ControlAction::Transfer { .. } if control.fallthrough.is_some() => {
            if control.delay_slot.is_some() {
                FlowKind::ConditionalBranchDelayed
            } else {
                FlowKind::ConditionalBranch
            }
        }
        ControlAction::Transfer { .. } => FlowKind::UnconditionalBranch,
        ControlAction::LinkedTransfer { .. } => FlowKind::Call,
        ControlAction::Return { .. } => FlowKind::Return,
        ControlAction::ExceptionReturn { .. } => FlowKind::ExceptionReturn,
    };

    let branch_target = match &control.action {
        ControlAction::Transfer {
            target: ControlTarget::Direct(target),
        }
        | ControlAction::LinkedTransfer {
            target: ControlTarget::Direct(target),
            ..
        } => Some(target.location),
        _ => None,
    };

    let literal_pool_address = instruction.literal_pool_address(location);

    Ok(InstructionAnalysis {
        flow,
        branch_target,
        literal_pool_address,
    })
}

/// Return every primary-bank general register written by a placed instruction.
pub fn written_general_registers(
    instruction: &Instruction,
    location: u32,
) -> Result<Vec<Register>, ::sh4::SemanticError> {
    let point = AnalysisPoint::for_profile::<Sh4Pr0Sz0>(
        location,
        GeneralRegisterBank::Primary,
        FloatBank::Primary,
    );
    let semantics = Sh4Pr0Sz0::semantics(instruction, &point)?;
    let mut registers = Vec::new();

    for access in semantics.location_accesses {
        if access.kind != AccessKind::Write {
            continue;
        }
        if let Location::General(GeneralRegisterLocation::Primary(register)) = access.location
            && !registers.contains(&register)
        {
            registers.push(register);
        }
    }
    registers.sort_by_key(|register| register.index());

    Ok(registers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reserved_words_remain_explicit() {
        assert!(matches!(
            classify_game_word(0x0000),
            DecodedWord::Unknown { word: 0x0000 }
        ));
        assert_eq!(
            classify_game_word(0x0009),
            DecodedWord::Instruction(Instruction::Nop)
        );
    }

    #[test]
    fn analysis_uses_typed_control_flow() {
        let analysis = analyze_game_instruction(&Instruction::Bts { disp: -2 }, 0x8C01_1000)
            .expect("valid placed BTS");
        assert_eq!(analysis.flow, FlowKind::ConditionalBranchDelayed);
        assert_eq!(analysis.branch_target, Some(0x8C01_1000));
    }

    #[test]
    fn register_writes_come_from_static_semantics() {
        let written = written_general_registers(
            &Instruction::MovLLoadPostInc {
                rm: Register::R2,
                rn: Register::R3,
            },
            0x8C01_1000,
        )
        .expect("valid placed MOV.L");
        assert_eq!(written, vec![Register::R2, Register::R3]);
    }

    #[test]
    fn program_assembler_checks_delay_slots() {
        let mut assembler = ProgramAssembler::new(0x8C01_1000);
        assembler.emit(Instruction::Rts);
        let error = assembler
            .finish()
            .expect_err("RTS without a delay slot must fail");
        assert!(matches!(
            error,
            ::sh4::AssemblerError::MissingDelaySlot { .. }
        ));
    }

    #[test]
    fn float_instruction_uses_hardware_selector() {
        let fr3 = FloatRegister::new(3).unwrap();
        assert_eq!(encode_instruction(&Instruction::Float { frn: fr3 }), 0xF32D);
    }

    fn assert_golden_blob(bytes: &[u8], expected_len: usize, expected_md5: &str) {
        assert_eq!(bytes.len(), expected_len);
        assert_eq!(format!("{:x}", md5::compute(bytes)), expected_md5);
    }

    #[test]
    fn generated_patch_machine_code_matches_golden_blobs() {
        let chunks = crate::option_title_engine::generate_title_engine_chunks(
            crate::option_title::KO_CAVE_RAM,
        )
        .unwrap();
        let mut title = Vec::new();
        for (offset, bytes) in chunks {
            title.extend_from_slice(&(offset as u64).to_le_bytes());
            title.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
            title.extend_from_slice(&bytes);
        }
        assert_golden_blob(&title, 560, "490627efb37112b8532e97222e010a1b");

        let controller = crate::subtitle::code_gen::build_controller(
            0x8C10_0000,
            0x8C10_0004,
            0x8C10_0008,
            0x8C10_000C,
            0x8C10_0010,
            0x0138,
            0x8C10_0014,
            21,
        );
        assert_golden_blob(&controller, 98, "43df7a488708c4d8c217763019d29241");

        let (fsm, reloc) = crate::subtitle::code_gen::build_fsm_callback();
        assert_golden_blob(&fsm, 270, "c73f4d41928d6a45cdbf99df98eb509b");
        assert_eq!(
            (
                reloc.coords,
                reloc.dismiss_timing,
                reloc.scene_map,
                reloc.scene_count
            ),
            (248, 220, 240, 244)
        );

        let init = crate::subtitle::code_gen::build_init_code(
            0x8C01_0000,
            0x8C10_0000,
            0x1122_3344,
            0x5566_7788,
            0x8C01_0100,
        );
        assert_golden_blob(&init, 32, "a770695c06a20817cdf934737fd847b6");

        let nazo = crate::nazo_text::generate_hook_code(
            0x8C01_0000,
            0x8C10_0000,
            0x8C11_0000,
            0x8C01_0200,
        )
        .unwrap();
        assert_golden_blob(&nazo, 264, "c40df098cc7678e5ed145142e8915f43");
    }
}
