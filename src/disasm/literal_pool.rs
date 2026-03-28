//! DC 리터럴풀 분석 및 하드웨어 레지스터 DB.

use super::address::VAddr;
use super::analysis::{AddrType, AnalysisDb};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LiteralPoolInterpretation {
    CodePointer(VAddr),
    DataPointer(VAddr),
    HardwareRegister(VAddr, &'static str),
    Constant(u32),
}

pub struct LiteralPoolAnalyzer;

impl LiteralPoolAnalyzer {
    pub fn interpret(value: u32, db: &AnalysisDb) -> LiteralPoolInterpretation {
        if let Some(name) = Self::hardware_register_name(value) {
            return LiteralPoolInterpretation::HardwareRegister(value, name);
        }

        // DC Main RAM: 0x0C000000..0x0D000000 (물리) / P0/P1/P2 미러
        let phys = value & 0x1FFF_FFFF;
        if (0x0C00_0000..0x0D00_0000).contains(&phys) && value.is_multiple_of(2) {
            if matches!(
                db.addr_types.get(&value),
                Some(AddrType::Code) | Some(AddrType::FunctionEntry)
            ) {
                return LiteralPoolInterpretation::CodePointer(value);
            }
            return LiteralPoolInterpretation::DataPointer(value);
        }

        // DC Video RAM: 0x0A000000..0x0A800000
        if (0x0A00_0000..0x0A80_0000).contains(&phys) {
            return LiteralPoolInterpretation::DataPointer(value);
        }

        LiteralPoolInterpretation::Constant(value)
    }

    /// DC 하드웨어 레지스터 이름 조회.
    fn hardware_register_name(addr: u32) -> Option<&'static str> {
        match addr {
            // Holly ASIC — PVR (PowerVR2)
            0xA05F_8000 => Some("PVR_ID"),
            0xA05F_8004 => Some("PVR_REVISION"),
            0xA05F_8014 => Some("PVR_RESET"),
            0xA05F_8020 => Some("PVR_STARTRENDER"),
            0xA05F_8044 => Some("PVR_OBJ_ADDR"),
            0xA05F_804C => Some("PVR_TILESIZE"),
            0xA05F_8050 => Some("PVR_BORDER_COL"),
            0xA05F_8060 => Some("PVR_FB_RENDER_CFG"),
            0xA05F_8068 => Some("PVR_FB_ADDR1"),
            0xA05F_806C => Some("PVR_FB_ADDR2"),
            0xA05F_8074 => Some("PVR_FB_SIZE"),
            0xA05F_80E8 => Some("PVR_FOG_TABLE"),
            0xA05F_80EC => Some("PVR_FOG_VERTEX_COL"),

            // Holly — GD-ROM
            0xA05F_7018 => Some("GD_ALTSTAT"),
            0xA05F_7080 => Some("GD_DATA"),
            0xA05F_7084 => Some("GD_FEATURES"),
            0xA05F_7088 => Some("GD_SECCNT"),
            0xA05F_708C => Some("GD_SECNUM"),
            0xA05F_7090 => Some("GD_BYCTLO"),
            0xA05F_7094 => Some("GD_BYCTHI"),
            0xA05F_7098 => Some("GD_DRVSEL"),
            0xA05F_709C => Some("GD_CMDSTAT"),

            // Holly — Maple (컨트롤러)
            0xA05F_6C00 => Some("MAPLE_STATE"),
            0xA05F_6C04 => Some("MAPLE_DMAADDR"),
            0xA05F_6C10 => Some("MAPLE_ENABLE"),
            0xA05F_6C14 => Some("MAPLE_SPEED"),
            0xA05F_6C18 => Some("MAPLE_STATUS"),
            0xA05F_6C80 => Some("MAPLE_RESET"),

            // Holly — SPU (AICA)
            0xA05F_6808 => Some("HOLLY_SPU_IRQ"),

            // Holly — SB
            0xA05F_6900 => Some("SB_ISTNRM"),
            0xA05F_6910 => Some("SB_ISTEXT"),
            0xA05F_6920 => Some("SB_ISTERR"),
            0xA05F_6930 => Some("SB_IML2NRM"),
            0xA05F_6940 => Some("SB_IML2EXT"),
            0xA05F_6950 => Some("SB_IML2ERR"),
            0xA05F_6960 => Some("SB_IML4NRM"),
            0xA05F_6970 => Some("SB_IML4EXT"),
            0xA05F_6980 => Some("SB_IML4ERR"),
            0xA05F_6990 => Some("SB_IML6NRM"),
            0xA05F_69A0 => Some("SB_IML6EXT"),
            0xA05F_69B0 => Some("SB_IML6ERR"),

            // AICA (사운드)
            0x0080_0000 => Some("AICA_ARM_BASE"),
            0x0080_0800 => Some("AICA_COMMON_BASE"),
            0x00A0_0000 => Some("AICA_ARM_RAM_END"),

            // SH-4 내부 레지스터
            0xFF00_0000 => Some("SH4_PTEH"),
            0xFF00_0004 => Some("SH4_PTEL"),
            0xFF00_0008 => Some("SH4_TTB"),
            0xFF00_000C => Some("SH4_TEA"),
            0xFF00_0010 => Some("SH4_MMUCR"),
            0xFF00_0030 => Some("SH4_CCR"),
            0xFE08_0000 => Some("SH4_ICR"),
            0xFE09_0000 => Some("SH4_IPRA"),
            0xFE09_0004 => Some("SH4_IPRB"),
            0xFE09_0008 => Some("SH4_IPRC"),
            0xFFD0_0000 => Some("SH4_SCSMR1"),
            0xFFD0_0008 => Some("SH4_SCSCR1"),
            0xFFD8_0000 => Some("SH4_SCSMR2"),
            0xFFD8_0008 => Some("SH4_SCSCR2"),
            0xFFC0_0000 => Some("SH4_TMU_TOCR"),
            0xFFC0_0004 => Some("SH4_TMU_TSTR"),
            0xFFC0_0008 => Some("SH4_TMU_TCOR0"),
            0xFFC0_000C => Some("SH4_TMU_TCNT0"),
            0xFFC0_0010 => Some("SH4_TMU_TCR0"),

            _ => None,
        }
    }

    pub fn classify_all(db: &AnalysisDb) -> LiteralPoolStats {
        let mut stats = LiteralPoolStats::default();
        for &value in db.literal_pool_values.values() {
            match Self::interpret(value, db) {
                LiteralPoolInterpretation::CodePointer(_) => stats.code_pointers += 1,
                LiteralPoolInterpretation::DataPointer(_) => stats.data_pointers += 1,
                LiteralPoolInterpretation::HardwareRegister(_, _) => stats.hardware_regs += 1,
                LiteralPoolInterpretation::Constant(_) => stats.constants += 1,
            }
        }
        stats.total = db.literal_pool_values.len();
        stats
    }
}

#[derive(Debug, Default)]
pub struct LiteralPoolStats {
    pub total: usize,
    pub code_pointers: usize,
    pub data_pointers: usize,
    pub hardware_regs: usize,
    pub constants: usize,
}

impl std::fmt::Display for LiteralPoolStats {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "Literal pool: {} total ({} code ptrs, {} data ptrs, {} hw regs, {} constants)",
            self.total, self.code_pointers, self.data_pointers, self.hardware_regs, self.constants
        )
    }
}

#[cfg(test)]
#[path = "literal_pool_tests.rs"]
mod tests;
