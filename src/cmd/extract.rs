use anyhow::{Context, Result};
use std::path::Path;

use crate::disc;
use crate::compression;

pub fn cmd_extract(gdi_path: &str, output_dir: &str, decompress: bool) -> Result<()> {
    let gdi = disc::parse_gdi(gdi_path)?;

    // 모든 데이터 트랙 로드 (track_type == 4)
    let mut data_tracks: Vec<(u32, disc::DiscImage)> = Vec::new();
    for track in &gdi.tracks {
        if track.track_type == 4 {
            let mut disc = disc::DiscImage::from_bin_file(Path::new(&track.filename))
                .with_context(|| format!("트랙 {} 로드 실패", track.number))?;
            disc.set_lba_offset(track.lba_start as usize);
            let sc = disc.sector_count();
            let end_lba = track.lba_start + sc as u32;
            println!("트랙 {}: LBA {}..{} ({} 섹터)",
                track.number, track.lba_start, end_lba, sc);
            data_tracks.push((track.lba_start, disc));
        }
    }

    // ISO9660은 메인 데이터 트랙(track03)에서 파싱
    let main_track = gdi.main_data_track()
        .context("메인 데이터 트랙을 찾을 수 없습니다")?;
    let main_disc = data_tracks.iter()
        .find(|(lba, _)| *lba == main_track.lba_start)
        .map(|(_, disc)| disc)
        .context("메인 데이터 트랙 DiscImage를 찾을 수 없습니다")?;
    let iso = disc::Iso9660::parse(main_disc)?;

    std::fs::create_dir_all(output_dir)?;

    let entries = iso.list_root(main_disc)?;
    let mut extracted = 0;
    let mut skipped = 0;

    for entry in &entries {
        if entry.name == "." || entry.name == ".." || entry.is_directory {
            continue;
        }

        // 파일 LBA에 맞는 트랙 찾기
        let disc_for_file = data_tracks.iter()
            .find(|(lba_start, disc)| {
                let lba_end = *lba_start + disc.sector_count() as u32;
                entry.lba >= *lba_start && entry.lba < lba_end
            })
            .map(|(_, disc)| disc);

        let disc_ref = match disc_for_file {
            Some(d) => d,
            None => {
                println!("  {} (LBA {} — 해당 트랙 없음, 건너뜀)", entry.name, entry.lba);
                skipped += 1;
                continue;
            }
        };

        let data = match iso.extract_file(disc_ref, entry) {
            Ok(d) => d,
            Err(e) => {
                println!("  {} (추출 실패: {})", entry.name, e);
                skipped += 1;
                continue;
            }
        };
        let out_path = Path::new(output_dir).join(&entry.name);

        // 항상 원본 파일 저장
        std::fs::write(&out_path, &data)?;

        if decompress && compression::is_cnx(&data) {
            match compression::decompress(&data) {
                Ok(decompressed) => {
                    let stem = entry.name.trim_end_matches(".CNX");
                    let dec_path = Path::new(output_dir).join(format!("{}.dec", stem));
                    std::fs::write(&dec_path, &decompressed)?;
                    println!("  {} -> {} (CNX 해제: {} -> {} bytes)",
                        entry.name, dec_path.display(), data.len(), decompressed.len());
                }
                Err(e) => {
                    println!("  {} (CNX 해제 실패: {})", entry.name, e);
                }
            }
        } else if !compression::is_cnx(&data) {
            println!("  {} ({} bytes)", entry.name, data.len());
        }

        extracted += 1;
    }

    println!("추출 완료: {} 파일 ({} 건너뜀) -> {}", extracted, skipped, output_dir);
    Ok(())
}
