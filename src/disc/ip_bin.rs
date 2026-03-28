//! Dreamcast IP.BIN header parser.
//!
//! IP.BIN의 처음 256바이트에 드림캐스트 디스크 헤더가 들어 있다.
//!
//! ## Header layout (offsets relative to sector 0 user data)
//!
//! | Offset | Size | Field              |
//! |--------|------|--------------------|
//! | 0x000  | 16   | Hardware ID        |
//! | 0x010  | 16   | Maker ID           |
//! | 0x020  | 16   | Device Info        |
//! | 0x030  | 8    | Area Symbols       |
//! | 0x038  | 8    | Peripherals        |
//! | 0x040  | 10   | Product Number     |
//! | 0x04A  | 6    | Version            |
//! | 0x050  | 16   | Release Date       |
//! | 0x060  | 16   | Boot Filename      |
//! | 0x070  | 16   | Company Name       |
//! | 0x080  | 128  | Product Name       |

use super::sector::DiscError;

/// Expected content of the Hardware Identifier field.
pub const DC_MAGIC: &str = "SEGA SEGAKATANA ";

/// Minimum size of the header data we need.
pub const DC_HEADER_SIZE: usize = 256;

/// Parsed Dreamcast disc header from IP.BIN.
#[derive(Debug, Clone)]
pub struct DreamcastHeader {
    /// Hardware identifier ("SEGA SEGAKATANA").
    pub hardware_id: String,
    /// Maker/publisher identifier.
    pub maker_id: String,
    /// Device compatibility information.
    pub device_info: String,
    /// Region/area symbols (e.g. "JUE").
    pub area_symbols: String,
    /// Peripheral support codes.
    pub peripherals: String,
    /// Product number.
    pub product_number: String,
    /// Version string.
    pub version: String,
    /// Release date.
    pub release_date: String,
    /// Boot filename (e.g. "1ST_READ.BIN").
    pub boot_filename: String,
    /// Company name.
    pub company_name: String,
    /// Product name / game title.
    pub product_name: String,
}

impl DreamcastHeader {
    /// Parse a Dreamcast header from the first 256 bytes of sector 0 user data.
    pub fn parse(data: &[u8]) -> Result<Self, DiscError> {
        if data.len() < DC_HEADER_SIZE {
            return Err(DiscError::HeaderParse(format!(
                "데이터가 너무 짧습니다: {} 바이트 (최소 {DC_HEADER_SIZE} 필요)",
                data.len()
            )));
        }

        let read_str = |offset: usize, len: usize| -> String {
            String::from_utf8_lossy(&data[offset..offset + len])
                .trim()
                .to_string()
        };

        Ok(DreamcastHeader {
            hardware_id: read_str(0x00, 16),
            maker_id: read_str(0x10, 16),
            device_info: read_str(0x20, 16),
            area_symbols: read_str(0x30, 8),
            peripherals: read_str(0x38, 8),
            product_number: read_str(0x40, 10),
            version: read_str(0x4A, 6),
            release_date: read_str(0x50, 16),
            boot_filename: read_str(0x60, 16),
            company_name: read_str(0x70, 16),
            product_name: read_str(0x80, 128),
        })
    }

    /// Hardware identifier가 DC 매직 스트링과 일치하는지 확인.
    pub fn is_valid(&self) -> bool {
        self.hardware_id == DC_MAGIC.trim()
    }
}

impl std::fmt::Display for DreamcastHeader {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Hardware ID:    {}", self.hardware_id)?;
        writeln!(f, "Maker ID:       {}", self.maker_id)?;
        writeln!(f, "Device Info:    {}", self.device_info)?;
        writeln!(f, "Area Symbols:   {}", self.area_symbols)?;
        writeln!(f, "Peripherals:    {}", self.peripherals)?;
        writeln!(f, "Product Number: {}", self.product_number)?;
        writeln!(f, "Version:        {}", self.version)?;
        writeln!(f, "Release Date:   {}", self.release_date)?;
        writeln!(f, "Boot Filename:  {}", self.boot_filename)?;
        writeln!(f, "Company Name:   {}", self.company_name)?;
        write!(f, "Product Name:   {}", self.product_name)
    }
}

#[cfg(test)]
#[path = "ip_bin_tests.rs"]
mod tests;
