//! 드림캐스트 디스크 이미지 처리 모듈.

pub mod bps;
pub mod edc_ecc;
pub mod gdi;
pub mod ip_bin;
pub mod iso9660;
pub mod sector;

// BPS 테스트는 내부 함수 접근 필요 — bps.rs 안에 #[cfg(test)] 추가 필요
// #[cfg(test)]
// #[path = "bps_tests.rs"]
// mod bps_tests;

pub use gdi::{parse_gdi, GdiImage};
pub use ip_bin::DreamcastHeader;
pub use iso9660::{DirectoryEntry, Iso9660};
pub use sector::DiscImage;
