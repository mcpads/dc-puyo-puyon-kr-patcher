//! 디스크 I/O 유틸리티 — ISO 재빌드, EDC/ECC 재생성, 출력 저장.

use std::collections::{HashMap, HashSet};
use std::path::Path;

use anyhow::{Context, Result};

use crate::disc::{self, DiscImage, Iso9660};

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

/// PVD volume_space_size 갱신.
///
/// 파일 재배치로 트랙이 확장되면 PVD의 volume_space_size가
/// 실제 볼륨 크기와 어긋난다. GDEMU 등 ODE 장치는 이 값으로
/// 읽기 범위를 제한하므로, 트랙 확장 후 반드시 갱신해야 한다.
pub(crate) fn update_pvd_volume_size(
    data_tracks: &mut [(u32, DiscImage)],
    main_idx: usize,
) -> Result<()> {
    // 전체 데이터 트랙의 최대 끝 LBA 계산
    let max_end_lba = data_tracks.iter()
        .map(|(lba_start, disc)| *lba_start as usize + disc.sector_count())
        .max()
        .context("데이터 트랙이 없습니다")?;

    // 볼륨 시작 = 메인 데이터 트랙 (ISO9660 PVD가 위치한 트랙)
    // Track01(IP.BIN)은 LD 영역이므로 볼륨에 포함하지 않음
    let volume_start_lba = data_tracks[main_idx].0 as usize;

    let new_volume_size = (max_end_lba - volume_start_lba) as u32;

    // PVD 섹터 16 읽기
    let pvd_data = data_tracks[main_idx].1
        .read_user_data(16)
        .context("PVD 섹터 읽기 실패")?;

    let old_volume_size = u32::from_le_bytes(
        pvd_data[0x50..0x54].try_into().context("PVD volume_space_size 읽기 실패")?
    );

    if new_volume_size != old_volume_size {
        // both-endian u32 갱신 (offset 0x50)
        let mut patch = [0u8; 8];
        patch[0..4].copy_from_slice(&new_volume_size.to_le_bytes());
        patch[4..8].copy_from_slice(&new_volume_size.to_be_bytes());

        #[allow(deprecated)]
        {
            // PVD는 섹터 16의 user data에 위치, offset 0x50에 8바이트 패치
            let mut pvd_buf = pvd_data.to_vec();
            pvd_buf[0x50..0x58].copy_from_slice(&patch);
            data_tracks[main_idx].1.write_user_data_at(16, &pvd_buf)?;
        }

        println!("  PVD volume_space_size 갱신: {} → {} 섹터 (+{})",
            old_volume_size, new_volume_size, new_volume_size - old_volume_size);
    }

    Ok(())
}

/// ISO 전체 재빌드 — replacements에 수집된 파일을 연속 배치 + 디렉토리 재생성.
///
/// 알고리즘:
/// 1. 원본 ISO9660에서 전체 파일 목록 파싱
/// 2. 각 파일: replacements에 있으면 새 데이터, 없으면 원본에서 extract_file()
/// 3. 원본 LBA순 정렬 (1ST_READ.BIN은 마지막 배치)
/// 4. track27에 빈틈없이 연속 기록
/// 5. 디렉토리 재생성 (22섹터, 알파벳순)
/// 6. track03에 디렉토리 기록
/// 7. PVD volume_space_size 갱신
pub(crate) fn rebuild_iso(
    data_tracks: &mut [(u32, DiscImage)],
    iso: &Iso9660,
    main_idx: usize,
    replacements: &HashMap<String, Vec<u8>>,
) -> Result<()> {
    let root_dir_lba = iso.pvd.root_directory_lba;
    let root_dir_size = iso.pvd.root_directory_size;

    // 1. 원본 파일 목록 파싱 (. / .. 제외)
    let main_disc = &data_tracks[main_idx].1;
    let entries = iso.list_root(main_disc)
        .map_err(|e| anyhow::anyhow!("루트 디렉토리 파싱 실패: {}", e))?;

    let file_entries: Vec<_> = entries.iter()
        .filter(|e| !e.is_directory && e.name != "." && e.name != "..")
        .collect();
    println!("  파일 목록: {}개 (교체 대상: {}개)", file_entries.len(), replacements.len());

    // 2. 각 파일의 데이터 수집 + 원본 LBA 보존
    struct FileData {
        name: String,
        data: Vec<u8>,
        original_lba: u32,
    }
    let mut files: Vec<FileData> = Vec::with_capacity(file_entries.len() + replacements.len());
    let mut seen_names: HashSet<String> = HashSet::new();
    for entry in &file_entries {
        let upper_name = entry.name.to_uppercase();
        seen_names.insert(upper_name.clone());
        let data = if let Some(replacement) = replacements.get(&upper_name) {
            replacement.clone()
        } else {
            // 원본에서 추출
            let track_idx = find_track_for_lba(data_tracks, entry.lba)
                .with_context(|| format!("{} 원본 트랙 찾기 실패 (LBA {})", upper_name, entry.lba))?;
            data_tracks[track_idx].1.extract_file(entry.lba, entry.size)?
        };
        files.push(FileData {
            name: upper_name,
            data,
            original_lba: entry.lba,
        });
    }

    let mut added_files = 0usize;
    for (name, replacement) in replacements {
        let upper_name = name.to_uppercase();
        if seen_names.insert(upper_name.clone()) {
            files.push(FileData {
                name: upper_name,
                data: replacement.clone(),
                original_lba: u32::MAX - 1,
            });
            added_files += 1;
        }
    }
    if added_files > 0 {
        println!("  신규 파일 추가: {}개", added_files);
    }

    // 3. 원본 LBA순 정렬, 1ST_READ.BIN은 마지막
    files.sort_by(|a, b| {
        let a_is_1st = a.name == "1ST_READ.BIN";
        let b_is_1st = b.name == "1ST_READ.BIN";
        match (a_is_1st, b_is_1st) {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => a.original_lba.cmp(&b.original_lba),
        }
    });

    // 4. track27에 연속 배치
    // track27 = data_tracks에서 마지막 데이터 트랙 (LBA가 가장 큰 것)
    let last_track_idx = data_tracks.iter()
        .enumerate()
        .max_by_key(|(_, (lba, _))| *lba)
        .map(|(idx, _)| idx)
        .context("데이터 트랙이 없습니다")?;

    let track27_start_lba = data_tracks[last_track_idx].0;
    let mut current_lba = track27_start_lba;

    // 배치 계획: (파일명, 할당 LBA, 데이터 크기)
    let mut placements: Vec<(String, u32, u32)> = Vec::with_capacity(files.len());

    for file in &files {
        let file_lba = current_lba;
        let file_sectors = sectors_for_size(file.data.len()) as u32;
        placements.push((file.name.clone(), file_lba, file.data.len() as u32));
        current_lba += file_sectors;
    }

    let total_sectors_needed = (current_lba - track27_start_lba) as usize;
    println!("  track27 배치: {} 섹터 필요 (LBA {}~{})",
        total_sectors_needed, track27_start_lba, current_lba);

    // 트랙 확장 (필요 시)
    {
        let track = &mut data_tracks[last_track_idx].1;
        let current_sectors = track.sector_count();
        if total_sectors_needed > current_sectors {
            let extend = total_sectors_needed - current_sectors + 16; // 여유 16섹터
            println!("  track27 확장: +{} 섹터 ({} → {})",
                extend, current_sectors, current_sectors + extend);
            track.extend_sectors(extend)
                .context("track27 확장 실패")?;
        }
    }

    // 파일 데이터 기록
    for (i, file) in files.iter().enumerate() {
        let (_, file_lba, _) = &placements[i];
        #[allow(deprecated)]
        data_tracks[last_track_idx].1
            .write_file_at(*file_lba, &file.data)?;
    }
    println!("  파일 데이터 기록 완료 ({}개)", files.len());

    // 5. 디렉토리 재생성 (알파벳순)
    let mut dir_entries: Vec<(String, u32, u32)> = placements.clone();
    dir_entries.sort_by(|a, b| a.0.cmp(&b.0));

    let new_root_dir = disc::iso9660::generate_root_directory(
        &dir_entries,
        root_dir_lba,
        root_dir_size,
    ).map_err(|e| anyhow::anyhow!("루트 디렉토리 생성 실패: {}", e))?;

    // 6. track03에 디렉토리 기록
    #[allow(deprecated)]
    data_tracks[main_idx].1
        .write_file_at(root_dir_lba, &new_root_dir)?;
    println!("  루트 디렉토리 재생성 완료 ({} bytes, {} 섹터)",
        new_root_dir.len(), sectors_for_size(new_root_dir.len()));

    // 7. PVD volume_space_size 갱신
    update_pvd_volume_size(data_tracks, main_idx)?;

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
