//! Raw 2352-byte CD-ROM sector parsing for BIN disc images.
//!
//! A CD-ROM MODE1/2352 sector is laid out as:
//!
//! | Offset | Size  | Field          |
//! |--------|-------|----------------|
//! | 0x000  | 12    | Sync pattern   |
//! | 0x00C  | 4     | Header (MSF+Mode) |
//! | 0x010  | 2048  | User data      |
//! | 0x810  | 4     | EDC            |
//! | 0x814  | 8     | Reserved       |
//! | 0x81C  | 276   | ECC            |
//!
//! Total: 2352 bytes per sector.
//!

//! GDI 데이터 트랙은 2352B 또는 2048B 섹터를 가질 수 있다.
//! `from_bin_file()`은 파일 시작 12바이트가 sync pattern이면 2352,
//! 아니면 2048로 자동감지한다.

#![allow(dead_code)]

use std::path::Path;
use thiserror::Error;

use super::gdi::GdiImage;

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

/// Total size of one raw CD-ROM sector (MODE1/2352).
pub const RAW_SECTOR_SIZE: usize = 2352;

/// Size of one user-data-only sector (no ECC/EDC).
pub const COOKED_SECTOR_SIZE: usize = 2048;

/// Size of the sync pattern at the start of every Mode 1 sector.
pub const SYNC_SIZE: usize = 12;

/// Size of the sector header (minutes, seconds, frames, mode).
pub const HEADER_SIZE: usize = 4;

/// Byte offset where user data begins within a raw sector.
pub const USER_DATA_OFFSET: usize = SYNC_SIZE + HEADER_SIZE; // 16

/// Size of the user data payload in a Mode 1 sector.
pub const USER_DATA_SIZE: usize = 2048;

/// The fixed 12-byte sync pattern that marks the start of every Mode 1 sector.
pub const SYNC_PATTERN: [u8; 12] = [
    0x00, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x00,
];

// ---------------------------------------------------------------------------
// Error type
// ---------------------------------------------------------------------------

/// 디스크 이미지 작업 중 발생할 수 있는 에러.
#[derive(Debug, Error)]
pub enum DiscError {
    #[error("I/O 에러: {0}")]
    Io(#[from] std::io::Error),

    #[error("파일 크기 {size}가 섹터 크기 {sector_size}의 배수가 아닙니다")]
    InvalidFileSize { size: u64, sector_size: usize },

    #[error("섹터 인덱스 {index}가 범위 밖입니다 (총 {count} 섹터)")]
    SectorOutOfRange { index: usize, count: usize },

    #[error("섹터 {sector}의 sync 패턴이 올바르지 않습니다")]
    InvalidSync { sector: usize },

    #[error("올바르지 않은 ISO 9660 시그니처 (섹터 16)")]
    InvalidIsoSignature,

    #[error("ISO 9660 파싱 에러: {0}")]
    IsoParse(String),

    #[error("DC 헤더 파싱 에러: {0}")]
    HeaderParse(String),
}

// ---------------------------------------------------------------------------
// Sector
// ---------------------------------------------------------------------------

/// A parsed Mode 1 sector, borrowing its data from the underlying disc image.
#[derive(Debug)]
pub struct Sector<'a> {
    pub index: usize,
    pub minutes: u8,
    pub seconds: u8,
    pub frames: u8,
    pub mode: u8,
    pub user_data: &'a [u8],
}

// ---------------------------------------------------------------------------
// DiscImage
// ---------------------------------------------------------------------------

/// Wrapper around raw BIN file data providing sector-level access.
///
/// 2352B (raw) 또는 2048B (cooked) 섹터를 자동으로 감지한다.
pub struct DiscImage {
    data: Vec<u8>,
    sector_count: usize,
    /// 실제 섹터 크기 (2352 또는 2048).
    sector_size: usize,
    /// 트랙의 디스크상 시작 LBA (ISO9660 절대 LBA → 파일 상대 인덱스 변환에 사용).
    lba_offset: usize,
}

impl DiscImage {
    /// Load a BIN disc image from `path`.
    ///
    /// 파일 시작 12바이트가 sync pattern이면 2352B raw 섹터,
    /// 아니면 2048B cooked 섹터로 자동감지한다.
    pub fn from_bin_file(path: &Path) -> Result<Self, DiscError> {
        let data = std::fs::read(path)?;
        Self::from_bytes(data)
    }

    /// Create a `DiscImage` directly from an in-memory buffer.
    pub fn from_bytes(data: Vec<u8>) -> Result<Self, DiscError> {
        let sector_size = if data.len() >= SYNC_SIZE && data[..SYNC_SIZE] == SYNC_PATTERN {
            RAW_SECTOR_SIZE
        } else {
            COOKED_SECTOR_SIZE
        };

        let size = data.len() as u64;
        if !size.is_multiple_of(sector_size as u64) {
            return Err(DiscError::InvalidFileSize { size, sector_size });
        }
        let sector_count = data.len() / sector_size;
        Ok(Self { data, sector_count, sector_size, lba_offset: 0 })
    }

    /// LBA 오프셋 설정 (트랙의 디스크상 시작 LBA).
    /// GDI track03은 보통 LBA 45000부터 시작하므로, ISO9660의 절대 LBA에서
    /// 이 값을 빼야 파일 내 실제 섹터 인덱스를 얻을 수 있다.
    pub fn set_lba_offset(&mut self, offset: usize) {
        self.lba_offset = offset;
    }

    /// 현재 LBA 오프셋.
    pub fn lba_offset(&self) -> usize {
        self.lba_offset
    }

    /// Number of sectors contained in the image.
    pub fn sector_count(&self) -> usize {
        self.sector_count
    }

    /// Whether this image uses raw (2352B) sectors.
    pub fn is_raw(&self) -> bool {
        self.sector_size == RAW_SECTOR_SIZE
    }

    /// The sector size used by this image.
    pub fn sector_size(&self) -> usize {
        self.sector_size
    }

    /// Parse and return the sector at the given `index`.
    ///
    /// **Dual address scheme**: `index`는 절대 LBA(ISO9660 기준) 또는 파일 상대
    /// 인덱스(0-based) 모두 허용된다. `lba_offset`이 설정되어 있고 `index >= lba_offset`
    /// 이면 절대 LBA로 간주하여 오프셋을 빼고, 그렇지 않으면 파일 상대 인덱스로
    /// 사용한다. 호출자는 두 체계가 겹치지 않는 범위에서 사용해야 한다.
    pub fn read_sector(&self, index: usize) -> Result<Sector<'_>, DiscError> {
        // 절대 LBA → 파일 상대 인덱스 자동 보정.
        // lba_offset > 0이고 index >= lba_offset이면 절대 LBA로 간주.
        // lba_offset == 0이면 항상 상대 인덱스.
        debug_assert!(
            self.lba_offset == 0 || index >= self.lba_offset || index < self.sector_count,
            "LBA {}가 절대/상대 어느 쪽으로도 유효하지 않음 (offset={}, sectors={})",
            index, self.lba_offset, self.sector_count
        );
        let index = if index >= self.lba_offset {
            index - self.lba_offset
        } else {
            index
        };
        if index >= self.sector_count {
            return Err(DiscError::SectorOutOfRange {
                index,
                count: self.sector_count,
            });
        }
        let offset = index * self.sector_size;

        if self.is_raw() {
            let raw = &self.data[offset..offset + RAW_SECTOR_SIZE];
            if raw[..SYNC_SIZE] != SYNC_PATTERN {
                return Err(DiscError::InvalidSync { sector: index });
            }
            Ok(Sector {
                index,
                minutes: raw[SYNC_SIZE],
                seconds: raw[SYNC_SIZE + 1],
                frames: raw[SYNC_SIZE + 2],
                mode: raw[SYNC_SIZE + 3],
                user_data: &raw[USER_DATA_OFFSET..USER_DATA_OFFSET + USER_DATA_SIZE],
            })
        } else {
            Ok(Sector {
                index,
                minutes: 0,
                seconds: 0,
                frames: 0,
                mode: 1,
                user_data: &self.data[offset..offset + COOKED_SECTOR_SIZE],
            })
        }
    }

    /// Return a slice over the user data region of sector `lba`.
    ///
    /// **Dual address scheme**: `lba`는 절대 LBA(ISO9660 기준) 또는 파일 상대
    /// 인덱스(0-based) 모두 허용된다. `lba_offset`이 설정되어 있고 `lba >= lba_offset`
    /// 이면 절대 LBA로 간주하여 오프셋을 빼고, 그렇지 않으면 파일 상대 인덱스로
    /// 사용한다.
    pub fn read_user_data(&self, lba: usize) -> Result<&[u8], DiscError> {
        debug_assert!(
            self.lba_offset == 0 || lba >= self.lba_offset || lba < self.sector_count,
            "LBA {}가 절대/상대 어느 쪽으로도 유효하지 않음 (offset={}, sectors={})",
            lba, self.lba_offset, self.sector_count
        );
        let index = if lba >= self.lba_offset {
            lba - self.lba_offset
        } else {
            lba
        };
        if index >= self.sector_count {
            return Err(DiscError::SectorOutOfRange {
                index,
                count: self.sector_count,
            });
        }
        if self.is_raw() {
            let start = index * RAW_SECTOR_SIZE + USER_DATA_OFFSET;
            Ok(&self.data[start..start + USER_DATA_SIZE])
        } else {
            let start = index * COOKED_SECTOR_SIZE;
            Ok(&self.data[start..start + COOKED_SECTOR_SIZE])
        }
    }

    /// Extract a contiguous run of user data spanning multiple sectors.
    pub fn extract_file(&self, lba: u32, size: u32) -> Result<Vec<u8>, DiscError> {
        let mut result = Vec::with_capacity(size as usize);
        let sector_count = (size as usize).div_ceil(USER_DATA_SIZE);

        for i in 0..sector_count {
            let sector_lba = lba as usize + i;
            let user_data = self.read_user_data(sector_lba)?;
            let remaining = size as usize - result.len();
            let to_read = remaining.min(USER_DATA_SIZE);
            result.extend_from_slice(&user_data[..to_read]);
        }

        Ok(result)
    }

    /// GDI 메인 데이터 트랙에서 DiscImage 생성.
    /// 트랙의 LBA 시작 오프셋을 자동으로 설정한다.
    pub fn from_gdi_data_track(gdi: &GdiImage) -> Result<Self, DiscError> {
        let track = gdi
            .main_data_track()
            .ok_or_else(|| DiscError::IsoParse("데이터 트랙을 찾을 수 없습니다".into()))?;
        let mut disc = Self::from_bin_file(Path::new(&track.filename))?;
        disc.set_lba_offset(track.lba_start as usize);
        Ok(disc)
    }
}

// ---------------------------------------------------------------------------
// Disc writing
// ---------------------------------------------------------------------------

impl DiscImage {
    /// Write data to the user-data region of a single sector (raw mode only).
    ///
    /// **Dual address scheme**: `lba`는 절대 LBA 또는 파일 상대 인덱스 모두 허용.
    /// `read_sector`/`read_user_data`와 동일한 자동 보정 규칙을 적용한다.
    #[deprecated(note = "use TrackedBinary for tracked writes")]
    pub fn write_user_data_at(&mut self, lba: usize, data: &[u8]) -> Result<(), DiscError> {
        if !self.is_raw() {
            return Err(DiscError::IsoParse(
                "cooked 이미지에는 write_user_data_at을 사용할 수 없습니다".into(),
            ));
        }
        debug_assert!(
            self.lba_offset == 0 || lba >= self.lba_offset || lba < self.sector_count,
            "LBA {}가 절대/상대 어느 쪽으로도 유효하지 않음 (offset={}, sectors={})",
            lba, self.lba_offset, self.sector_count
        );
        let lba = if lba >= self.lba_offset {
            lba - self.lba_offset
        } else {
            lba
        };
        if lba >= self.sector_count {
            return Err(DiscError::SectorOutOfRange {
                index: lba,
                count: self.sector_count,
            });
        }
        let start = lba * RAW_SECTOR_SIZE + USER_DATA_OFFSET;
        let len = data.len().min(USER_DATA_SIZE);
        self.data[start..start + len].copy_from_slice(&data[..len]);
        for b in &mut self.data[start + len..start + USER_DATA_SIZE] {
            *b = 0;
        }
        Ok(())
    }

    /// Write a file spanning multiple consecutive sectors.
    #[deprecated(note = "use TrackedBinary for tracked writes")]
    #[allow(deprecated)]
    pub fn write_file_at(&mut self, lba: u32, data: &[u8]) -> Result<usize, DiscError> {
        let sectors_needed = data.len().div_ceil(USER_DATA_SIZE);
        for i in 0..sectors_needed {
            let sector_lba = lba as usize + i;
            let chunk_start = i * USER_DATA_SIZE;
            let chunk_end = (chunk_start + USER_DATA_SIZE).min(data.len());
            self.write_user_data_at(sector_lba, &data[chunk_start..chunk_end])?;
        }
        Ok(sectors_needed)
    }

    /// 디스크 이미지 끝에 유효한 빈 Mode 1 섹터를 추가하여 확장.
    ///
    /// 각 섹터는 sync pattern + MSF header + 빈 user data + EDC/ECC로 구성.
    /// 확장 후 sector_count 갱신.
    pub fn extend_sectors(&mut self, count: usize) -> Result<(), DiscError> {
        if !self.is_raw() {
            // cooked (2048B) 모드: 빈 섹터만 추가
            self.data.extend(vec![0u8; count * COOKED_SECTOR_SIZE]);
            self.sector_count += count;
            return Ok(());
        }

        let tables = crate::disc::edc_ecc::EdcEccTables::new();
        for i in 0..count {
            let lba = self.lba_offset + self.sector_count + i;
            // LBA → MSF 변환 (LBA + 150 pregap)
            let abs = lba + 150;
            let minutes = (abs / (75 * 60)) as u8;
            let seconds = ((abs / 75) % 60) as u8;
            let frames = (abs % 75) as u8;

            let mut sector = [0u8; RAW_SECTOR_SIZE];
            // Sync pattern
            sector[..SYNC_SIZE].copy_from_slice(&SYNC_PATTERN);
            // Header: BCD-encoded MSF + Mode 1
            sector[SYNC_SIZE] = to_bcd(minutes);
            sector[SYNC_SIZE + 1] = to_bcd(seconds);
            sector[SYNC_SIZE + 2] = to_bcd(frames);
            sector[SYNC_SIZE + 3] = 0x01; // Mode 1
            // User data: all zeros (빈 섹터)
            // EDC/ECC 생성
            tables.regenerate_sector(&mut sector)?;

            self.data.extend_from_slice(&sector);
        }
        self.sector_count += count;
        Ok(())
    }

    /// Save the disc image to a file.
    pub fn save(&self, path: &Path) -> Result<(), DiscError> {
        std::fs::write(path, &self.data)?;
        Ok(())
    }

    /// Regenerate EDC/ECC for all Mode 1 sectors (raw mode only).
    pub fn regenerate_edc_ecc(&mut self, data_sector_count: usize) -> Result<usize, DiscError> {
        if !self.is_raw() {
            return Ok(0);
        }
        let tables = crate::disc::edc_ecc::EdcEccTables::new();
        tables.regenerate_all_sectors(&mut self.data, data_sector_count)
    }

    /// Raw data access for low-level operations.
    pub fn raw_data(&self) -> &[u8] {
        &self.data
    }
}

// ---------------------------------------------------------------------------
// Utility helpers
// ---------------------------------------------------------------------------

/// Decode a BCD byte to its decimal value.
pub fn bcd_to_dec(bcd: u8) -> u8 {
    (bcd >> 4) * 10 + (bcd & 0x0F)
}

/// Encode a decimal value (0-99) to BCD.
fn to_bcd(val: u8) -> u8 {
    ((val / 10) << 4) | (val % 10)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "sector_tests.rs"]
mod tests;
