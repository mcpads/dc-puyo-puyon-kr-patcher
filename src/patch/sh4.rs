//! SH-4 명령어 인코딩 & 주소 변환 (바이너리 패치용).
//!
//! 인코딩은 `sh4::encode`에 위임. 여기서는 패치 편의 함수만 제공.

#![allow(dead_code)]

use crate::sh4::{Instruction, Register};
use crate::sh4::encode_instruction;

// ---------------------------------------------------------------------------
// 레지스터 상수 (u8 — 기존 호출자 호환)
// ---------------------------------------------------------------------------

pub const R7: u8 = 7;
pub const R12: u8 = 12;

// ---------------------------------------------------------------------------
// 명령어 인코딩 (sh4::encode 위임)
// ---------------------------------------------------------------------------

/// `MOV Rm,Rn` — 32비트 범용 레지스터 복사.
pub fn mov_rr(rm: u8, rn: u8) -> [u8; 2] {
    let rm = Register::new(rm).expect("MOV source register must be R0-R15");
    let rn = Register::new(rn).expect("MOV destination register must be R0-R15");
    encode_instruction(&Instruction::MovReg { rm, rn }).to_le_bytes()
}

/// `MOV.W @(disp,PC),Rn` — PC 상대 리터럴풀에서 16비트 값 로드.
pub fn mov_w_pc(disp: u8, rn: u8) -> [u8; 2] {
    let rn = Register::new(rn).expect("MOV.W destination register must be R0-R15");
    encode_instruction(&Instruction::MovWPcRel { disp, rn }).to_le_bytes()
}

// ---------------------------------------------------------------------------
// 주소 변환
// ---------------------------------------------------------------------------

/// 1ST_READ.BIN RAM 로드 주소. 정의는 `crate::addr::RAM_BASE`.
pub use crate::addr::RAM_BASE;

/// RAM 주소 → 파일 오프셋. 범용 변환은 `crate::addr::DcAddr` 참조.
#[allow(dead_code)]
pub const fn ram_to_file(ram: u32) -> usize {
    (ram as usize).wrapping_sub(RAM_BASE as usize)
}

/// 파일 오프셋 → RAM 주소. 범용 변환은 `crate::addr::FileOffset` 참조.
pub const fn file_to_ram(off: usize) -> u32 {
    (off as u32).wrapping_add(RAM_BASE)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mov_rr_encoding() {
        assert_eq!(mov_rr(R12, R7), [0xC3, 0x67]);
    }

    #[test]
    fn mov_w_pc_encoding() {
        assert_eq!(mov_w_pc(0x27, R7), [0x27, 0x97]);
    }

    #[test]
    fn address_roundtrip() {
        let file_off = 0x0D6990usize;
        let ram = file_to_ram(file_off);
        assert_eq!(ram, 0x8C0E6990);
        assert_eq!(ram_to_file(ram), file_off);
    }
}
