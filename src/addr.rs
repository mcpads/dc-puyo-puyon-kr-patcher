//! 파일 오프셋 / DC RAM 주소 newtype — 타입 안전 변환.

#![allow(dead_code)]

use std::fmt;

/// DC 메모리 주소 (0x8C010000+). 1ST_READ.BIN 로드 베이스 기준.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct DcAddr(pub u32);

/// 1ST_READ.BIN 파일 내 바이트 오프셋.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct FileOffset(pub usize);

/// DC 1ST_READ.BIN 로드 베이스 주소
pub const RAM_BASE: u32 = 0x8C010000;

impl DcAddr {
    /// RAM 주소 → 파일 오프셋 변환. 범위 밖이면 None.
    pub const fn to_file_offset(self) -> Option<FileOffset> {
        if self.0 >= RAM_BASE {
            Some(FileOffset((self.0 - RAM_BASE) as usize))
        } else {
            None
        }
    }

    /// 파일 오프셋에서 생성. 1ST_READ.BIN(~1.8MB) 범위 내 오프셋 전용.
    pub const fn from_file_offset(off: FileOffset) -> Self {
        Self(off.0 as u32 + RAM_BASE)
    }

    /// 내부 u32 값
    pub const fn raw(self) -> u32 {
        self.0
    }
}

impl FileOffset {
    /// 파일 오프셋 → RAM 주소 변환
    pub const fn to_dc_addr(self) -> DcAddr {
        DcAddr(self.0 as u32 + RAM_BASE)
    }

    /// 내부 usize 값
    pub const fn raw(self) -> usize {
        self.0
    }
}

impl fmt::Debug for DcAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DcAddr(0x{:08X})", self.0)
    }
}

impl fmt::Display for DcAddr {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:08X}", self.0)
    }
}

impl fmt::Debug for FileOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "FileOffset(0x{:X})", self.0)
    }
}

impl fmt::Display for FileOffset {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "0x{:X}", self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_dc_addr_roundtrip() {
        let addr = DcAddr(0x8C010000);
        let off = addr.to_file_offset().unwrap();
        assert_eq!(off.0, 0);
        let back = DcAddr::from_file_offset(off);
        assert_eq!(back, DcAddr(0x8C010000));
    }

    #[test]
    fn test_file_offset_roundtrip() {
        let off = FileOffset(0x100);
        let addr = off.to_dc_addr();
        assert_eq!(addr, DcAddr(0x8C010100));
        let back = addr.to_file_offset().unwrap();
        assert_eq!(back, FileOffset(0x100));
    }

    #[test]
    fn test_below_ram_base_returns_none() {
        assert_eq!(DcAddr(0x8C00FFFF).to_file_offset(), None);
    }

    #[test]
    fn test_display_formatting() {
        assert_eq!(format!("{}", DcAddr(0x8C010000)), "0x8C010000");
        assert_eq!(format!("{}", FileOffset(0x100)), "0x100");
        assert_eq!(format!("{:?}", DcAddr(0x8C010000)), "DcAddr(0x8C010000)");
        assert_eq!(format!("{:?}", FileOffset(0x100)), "FileOffset(0x100)");
    }
}
