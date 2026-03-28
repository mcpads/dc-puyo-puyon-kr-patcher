use anyhow::{Context, Result};
use std::path::Path;

use crate::disc;

pub fn cmd_info(gdi_path: &str) -> Result<()> {
    println!("=== GDI 정보 ===");
    let gdi = disc::parse_gdi(gdi_path)?;
    println!("트랙 수: {}", gdi.tracks.len());
    for track in &gdi.tracks {
        println!(
            "  트랙 {:2}: LBA {:6}, 타입: {:4}, 섹터크기: {}, 파일: {}",
            track.number, track.lba_start, track.track_type, track.sector_size, track.filename
        );
    }

    // IP.BIN 헤더 출력
    if let Some(ip_track) = gdi.ip_track() {
        let ip_disc = disc::DiscImage::from_bin_file(Path::new(&ip_track.filename))
            .context("IP.BIN 트랙 로드 실패")?;
        let ip_data = ip_disc.read_user_data(0)
            .context("IP.BIN 섹터 0 읽기 실패")?;
        match disc::DreamcastHeader::parse(ip_data) {
            Ok(header) => {
                println!("\n=== IP.BIN 헤더 ===");
                println!("{}", header);
                if !header.is_valid() {
                    println!("  (경고: 유효하지 않은 DC 매직)");
                }
            }
            Err(e) => println!("IP.BIN 파싱 실패: {}", e),
        }
    }

    // ISO9660 파일 목록
    if let Some(data_track) = gdi.main_data_track() {
        let mut data_disc = disc::DiscImage::from_bin_file(Path::new(&data_track.filename))
            .context("데이터 트랙 로드 실패")?;
        data_disc.set_lba_offset(data_track.lba_start as usize);
        match disc::Iso9660::parse(&data_disc) {
            Ok(iso) => {
                println!("\n=== ISO9660 파일시스템 ===");
                println!("Volume ID: {}", iso.pvd.volume_id);
                println!("Volume Size: {} 섹터", iso.pvd.volume_space_size);
                let entries = iso.list_root(&data_disc)?;
                let file_count = entries.iter().filter(|e| e.name != "." && e.name != "..").count();
                println!("루트 디렉토리 파일 수: {}", file_count);
                for entry in &entries {
                    if entry.name == "." || entry.name == ".." {
                        continue;
                    }
                    let kind = if entry.is_directory { "DIR " } else { "FILE" };
                    println!(
                        "  {} {:20} LBA:{:6} Size:{:>10}",
                        kind, entry.name, entry.lba, entry.size
                    );
                }
            }
            Err(e) => println!("ISO9660 파싱 실패: {}", e),
        }
    }

    Ok(())
}
