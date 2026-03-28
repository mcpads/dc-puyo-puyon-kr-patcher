//! GDI 디스크 이미지 파서.
//!
//! GDI는 드림캐스트 디스크 이미지의 표준 포맷으로, 텍스트 파일에
//! 트랙 정보를 기술하고 각 트랙의 바이너리 파일을 참조한다.

use anyhow::{Context, Result};
use std::path::Path;

/// GDI 디스크 이미지 메타데이터
pub struct GdiImage {
    pub tracks: Vec<GdiTrack>,
}

/// GDI 트랙 정보
pub struct GdiTrack {
    pub number: u32,
    pub lba_start: u32,
    pub track_type: u32,
    pub sector_size: u32,
    pub filename: String,
}

impl GdiImage {
    /// 데이터 트랙 반환 (track_type=4 중 최대 LBA).
    ///
    /// 드림캐스트 GDI에서 메인 데이터 트랙은 보통 track03이며,
    /// 외부 데이터 트랙이 있을 경우 더 높은 LBA를 가진다.
    pub fn data_track(&self) -> Option<&GdiTrack> {
        self.tracks
            .iter()
            .filter(|t| t.track_type == 4)
            .max_by_key(|t| t.lba_start)
    }

    /// IP.BIN 트랙 반환 (track01).
    pub fn ip_track(&self) -> Option<&GdiTrack> {
        self.tracks.iter().find(|t| t.number == 1)
    }

    /// 메인 데이터 트랙 반환 (track03, 가장 큰 데이터 트랙).
    ///
    /// 멀티 데이터 트랙 GDI에서 track03은 ISO9660 파일시스템을 포함한다.
    pub fn main_data_track(&self) -> Option<&GdiTrack> {
        self.tracks
            .iter()
            .find(|t| t.track_type == 4 && t.number == 3)
            .or_else(|| self.data_track())
    }
}

/// GDI 파일을 파싱하여 트랙 정보를 반환
pub fn parse_gdi(gdi_path: &str) -> Result<GdiImage> {
    let gdi_dir = Path::new(gdi_path)
        .parent()
        .context("GDI 파일의 부모 디렉토리를 찾을 수 없습니다")?;
    let content = std::fs::read_to_string(gdi_path)
        .with_context(|| format!("GDI 파일을 읽을 수 없습니다: {}", gdi_path))?;

    let mut lines = content.lines();
    let track_count: usize = lines
        .next()
        .context("GDI 파일이 비어 있습니다")?
        .trim()
        .parse()
        .context("트랙 수를 파싱할 수 없습니다")?;

    let mut tracks = Vec::with_capacity(track_count);
    for line in lines {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 5 {
            continue;
        }

        let filename_raw = parts[4].trim_matches('"');
        let full_path = gdi_dir.join(filename_raw);

        tracks.push(GdiTrack {
            number: parts[0].parse().context("트랙 번호 파싱 실패")?,
            lba_start: parts[1].parse().context("LBA 파싱 실패")?,
            track_type: parts[2].parse().context("트랙 타입 파싱 실패")?,
            sector_size: parts[3].parse().context("섹터 크기 파싱 실패")?,
            filename: full_path.to_string_lossy().into_owned(),
        });
    }

    Ok(GdiImage { tracks })
}

#[cfg(test)]
#[path = "gdi_tests.rs"]
mod tests;
