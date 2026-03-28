//! 디스크 I/O 유틸리티 — 파일 교체, ISO 디렉토리 패치, EDC/ECC 재생성, 출력 저장.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};

use crate::disc::{self, DiscImage};

/// 폰트 파일 로드 헬퍼.
pub(crate) fn load_font(path: &str) -> Result<fontdue::Font> {
    let data = std::fs::read(path)
        .with_context(|| format!("폰트 읽기 실패: {}", path))?;
    fontdue::Font::from_bytes(data.as_slice(), fontdue::FontSettings::default())
        .map_err(|e| anyhow::anyhow!("폰트 로드 실패 ({}): {}", path, e))
}

/// LBA가 속하는 트랙 인덱스를 반환.
pub(crate) fn find_track_for_lba(tracks: &[(u32, DiscImage)], lba: u32) -> Option<usize> {
    tracks.iter().position(|(lba_start, disc)| {
        let lba_end = *lba_start + disc.sector_count() as u32;
        lba >= *lba_start && lba < lba_end
    })
}

/// 바이트 크기 → 필요 섹터 수.
pub(crate) fn sectors_for_size(size: usize) -> usize {
    size.div_ceil(disc::sector::USER_DATA_SIZE)
}

/// 디스크 파일 교체 (인플레이스 또는 재배치).
///
/// 새 데이터가 원본 섹터 수 이하이면 인플레이스, 초과이면
/// next_free_lba 위치로 재배치하고 ISO 디렉토리를 갱신한다.
pub(crate) fn replace_disc_file(
    data_tracks: &mut [(u32, DiscImage)],
    patched_root_dir: &mut [u8],
    filename: &str,
    old_lba: u32,
    old_size: u32,
    new_data: &[u8],
    next_free_lba: &mut u32,
) -> Result<()> {
    let old_sectors = sectors_for_size(old_size as usize);
    let new_sectors = sectors_for_size(new_data.len());

    if new_sectors <= old_sectors {
        // 원본 공간에 들어감 — 인플레이스 교체
        let track_idx = find_track_for_lba(data_tracks, old_lba)
            .with_context(|| format!("{} 이 위치한 트랙을 찾을 수 없습니다", filename))?;
        #[allow(deprecated)]
        data_tracks[track_idx].1.write_file_at(old_lba, new_data)?;
        patch_directory_entry(patched_root_dir, filename, new_data.len() as u32, None)?;
        println!("  {} — {} → {} bytes ({}/{} 섹터, 인플레이스)",
            filename, old_size, new_data.len(), new_sectors, old_sectors);
    } else {
        // 원본 공간 초과 — 디스크 끝 빈 공간으로 재배치
        let free_lba = *next_free_lba;
        *next_free_lba += new_sectors as u32;
        let reloc_track_idx = find_track_for_lba(data_tracks, free_lba)
            .with_context(|| format!("{} 재배치 LBA {}가 트랙에 없음", filename, free_lba))?;

        // 트랙 공간 부족 시 자동 확장
        let track = &mut data_tracks[reloc_track_idx].1;
        let needed_end = (free_lba as usize - track.lba_offset()) + new_sectors;
        if needed_end > track.sector_count() {
            let extend = needed_end - track.sector_count() + 16; // 여유 16섹터
            println!("    트랙 {} 확장: +{} 섹터", reloc_track_idx, extend);
            track.extend_sectors(extend)
                .with_context(|| format!("트랙 확장 실패 ({})", filename))?;
        }

        #[allow(deprecated)]
        data_tracks[reloc_track_idx].1.write_file_at(free_lba, new_data)?;
        patch_directory_entry(patched_root_dir, filename, new_data.len() as u32, Some(free_lba))?;
        println!("  {} — {} → {} bytes ({}/{} 섹터, 재배치 LBA {}→{})",
            filename, old_size, new_data.len(), new_sectors, old_sectors, old_lba, free_lba);
    }
    Ok(())
}

/// ISO 디렉토리 데이터에서 파일명에 해당하는 디렉토리 레코드의 바이트 오프셋을 찾는다.
pub(crate) fn find_directory_entry_offset(dir_data: &[u8], filename: &str) -> Result<usize> {
    let target = filename.to_uppercase();
    let target_with_ver = format!("{};1", target);
    let mut offset = 0usize;

    while offset < dir_data.len() {
        let record_len = dir_data[offset] as usize;
        if record_len == 0 {
            // 다음 섹터 경계로 이동
            let next = (offset / disc::sector::USER_DATA_SIZE + 1) * disc::sector::USER_DATA_SIZE;
            if next >= dir_data.len() {
                break;
            }
            offset = next;
            continue;
        }
        if offset + record_len > dir_data.len() {
            break;
        }

        let name_len = dir_data[offset + 32] as usize;
        if name_len > 1 && offset + 33 + name_len <= dir_data.len() {
            let name_bytes = &dir_data[offset + 33..offset + 33 + name_len];
            let name = String::from_utf8_lossy(name_bytes).to_uppercase();
            if name == target || name == target_with_ver {
                return Ok(offset);
            }
        }

        offset += record_len;
    }

    anyhow::bail!("디렉토리에서 '{}' 을 찾을 수 없습니다", filename);
}

/// ISO 디렉토리 데이터에서 파일명에 해당하는 엔트리의 LBA(선택) + size 필드를 패치.
/// `new_lba`가 Some이면 LBA도 함께 업데이트한다 (파일 재배치 시).
pub(crate) fn patch_directory_entry(
    dir_data: &mut [u8],
    filename: &str,
    new_size: u32,
    new_lba: Option<u32>,
) -> Result<()> {
    let offset = find_directory_entry_offset(dir_data, filename)?;

    if let Some(lba) = new_lba {
        // LBA 필드: both-endian u32 at record offset 2
        let lba_offset = offset + 2;
        dir_data[lba_offset..lba_offset + 4].copy_from_slice(&lba.to_le_bytes());
        dir_data[lba_offset + 4..lba_offset + 8].copy_from_slice(&lba.to_be_bytes());
    }

    // size 필드: both-endian u32 at record offset 10
    let size_offset = offset + 10;
    dir_data[size_offset..size_offset + 4].copy_from_slice(&new_size.to_le_bytes());
    dir_data[size_offset + 4..size_offset + 8].copy_from_slice(&new_size.to_be_bytes());

    Ok(())
}

/// Phase 7: EDC/ECC 재생성.
pub(crate) fn regenerate_edc_ecc(data_tracks: &mut [(u32, DiscImage)]) -> Result<()> {
    println!("\nEDC/ECC 재생성...");
    for (lba_start, disc) in data_tracks.iter_mut() {
        if disc.is_raw() {
            let sc = disc.sector_count();
            let fixed = disc.regenerate_edc_ecc(sc)
                .with_context(|| format!("트랙 LBA {} EDC/ECC 재생성 실패", lba_start))?;
            if fixed > 0 {
                println!("  트랙 LBA {} — {} 섹터 수정", lba_start, fixed);
            }
        }
    }
    Ok(())
}

/// Phase 8: 출력 디렉토리에 GDI + 트랙 파일 저장.
pub(crate) fn save_output(
    data_tracks: &[(u32, DiscImage)],
    gdi: &disc::GdiImage,
    output_dir: &str,
) -> Result<()> {
    println!("\n출력 저장: {}", output_dir);
    std::fs::create_dir_all(output_dir)?;

    let modified_lbas: HashSet<u32> = data_tracks.iter().map(|(lba, _)| *lba).collect();

    for track in &gdi.tracks {
        let src = Path::new(&track.filename);
        let filename = src.file_name()
            .context("트랙 파일명 추출 실패")?;
        let dst = Path::new(output_dir).join(filename);

        if modified_lbas.contains(&track.lba_start) && track.track_type == 4 {
            let (_, disc) = data_tracks.iter()
                .find(|(lba, _)| *lba == track.lba_start)
                .ok_or_else(|| anyhow::anyhow!(
                    "트랙 {} (LBA {})에 대응하는 패치 데이터 없음",
                    track.number, track.lba_start
                ))?;
            disc.save(&dst)
                .with_context(|| format!("트랙 {} 저장 실패", track.number))?;
            println!("  트랙 {} — 패치 저장 → {}", track.number, dst.display());
        } else {
            std::fs::copy(src, &dst)
                .with_context(|| format!("트랙 {} 복사 실패", track.number))?;
        }
    }

    let gdi_out = Path::new(output_dir).join("disc.gdi");
    let mut gdi_content = format!("{}\n", gdi.tracks.len());
    for track in &gdi.tracks {
        let filename = Path::new(&track.filename)
            .file_name()
            .ok_or_else(|| anyhow::anyhow!(
                "트랙 {} 파일명에서 이름 추출 실패: {}",
                track.number, track.filename
            ))?
            .to_string_lossy();
        gdi_content.push_str(&format!(
            "{} {} {} {} \"{}\" 0\n",
            track.number, track.lba_start, track.track_type,
            track.sector_size, filename
        ));
    }
    std::fs::write(&gdi_out, &gdi_content)?;
    println!("  GDI → {}", gdi_out.display());

    println!("\n빌드 완료!");
    Ok(())
}
