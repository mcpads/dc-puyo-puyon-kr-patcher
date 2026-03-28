//! diff 커맨드 핸들러 — 두 GDI ROM 비교.

use anyhow::{Context, Result};
use std::path::Path;

use crate::disc;
use crate::diff;
use super::disasm::load_first_read_bin;

/// diff 커맨드 설정.
pub struct DiffConfig {
    pub gdi_path_a: String,
    pub gdi_path_b: String,
    pub output_dir: String,
    pub detail: bool,
    pub filters: Vec<DiffFilter>,
    pub context_bytes: usize,
}

/// 비교 대상 필터.
#[derive(Clone, PartialEq)]
pub enum DiffFilter {
    Bin,
    Files,
    Content,
}

impl DiffConfig {
    fn run_bin(&self) -> bool {
        self.filters.is_empty() || self.filters.contains(&DiffFilter::Bin)
    }
    fn run_files(&self) -> bool {
        self.filters.is_empty() || self.filters.contains(&DiffFilter::Files)
    }
    fn run_content(&self) -> bool {
        self.filters.is_empty() || self.filters.contains(&DiffFilter::Content)
    }
}

pub fn cmd_diff(config: &DiffConfig) -> Result<()> {
    println!("=== ROM Diff ===");
    println!("A: {}", config.gdi_path_a);
    println!("B: {}", config.gdi_path_b);
    println!();

    let mut bin_diff: Option<diff::BinDiff> = None;
    let mut data_a_opt: Option<Vec<u8>> = None;
    let mut data_b_opt: Option<Vec<u8>> = None;

    // ── 바이너리 비교 ──────────────────────────────────────────────────────────
    if config.run_bin() || config.detail {
        println!("1ST_READ.BIN 로드 중...");
        let data_a = load_first_read_bin(&config.gdi_path_a)
            .context("A ROM에서 1ST_READ.BIN 로드 실패")?;
        let data_b = load_first_read_bin(&config.gdi_path_b)
            .context("B ROM에서 1ST_READ.BIN 로드 실패")?;
        println!("  A: {} bytes, B: {} bytes", data_a.len(), data_b.len());

        let mut bdiff = diff::binary::compare_binaries(&data_a, &data_b, 16);

        // SH-4 코드/데이터 판별 (detail 모드 또는 bin 필터)
        if !bdiff.chunks.is_empty() {
            let mut space = crate::disasm::AddressSpace::new();
            space.add_region(crate::disasm::MemoryRegion::new(
                "1ST_READ.BIN", 0x8C010000, data_a.clone(),
            ));
            diff::binary::annotate_chunks(&mut bdiff.chunks, &space);
            diff::binary::annotate_known_regions(&mut bdiff.chunks);
        }

        println!("  변경 영역: {}개, 변경 바이트: {}", bdiff.chunks.len(), bdiff.total_changed_bytes);

        data_a_opt = Some(data_a);
        data_b_opt = Some(data_b);
        bin_diff = Some(bdiff);
    }

    // ── 파일 목록 비교 ────────────────────────────────────────────────────────
    let mut file_list_diff: Option<diff::FileListDiff> = None;

    if config.run_files() || config.run_content() {
        println!("파일 목록 비교 중...");

        let entries_a = load_iso_entries(&config.gdi_path_a)
            .context("A ROM ISO9660 엔트리 로드 실패")?;
        let entries_b = load_iso_entries(&config.gdi_path_b)
            .context("B ROM ISO9660 엔트리 로드 실패")?;

        let mut fldiff = diff::filelist::compare_file_lists(&entries_a, &entries_b);
        println!("  A에만: {}개, B에만: {}개, 양쪽: {}개",
            fldiff.only_a.len(), fldiff.only_b.len(), fldiff.both.len());

        // 파일 내용 비교
        if config.run_content() {
            println!("파일 내용 비교 중...");
            let (data_tracks_a, main_disc_a) = load_disc_tracks(&config.gdi_path_a)
                .context("A ROM 트랙 로드 실패")?;
            let iso_a = disc::Iso9660::parse(&main_disc_a)
                .map_err(|e| anyhow::anyhow!("{}", e))?;

            let (data_tracks_b, main_disc_b) = load_disc_tracks(&config.gdi_path_b)
                .context("B ROM 트랙 로드 실패")?;
            let iso_b = disc::Iso9660::parse(&main_disc_b)
                .map_err(|e| anyhow::anyhow!("{}", e))?;

            let mut compared = 0;
            for pair in fldiff.both.iter_mut() {
                let entry_a = iso_a.find_file(&main_disc_a, &pair.name);
                let entry_b = iso_b.find_file(&main_disc_b, &pair.name);

                let (ea, eb) = match (entry_a, entry_b) {
                    (Ok(Some(a)), Ok(Some(b))) => (a, b),
                    _ => continue,
                };

                // 파일 LBA로 트랙 찾기
                let file_a = extract_file_from_tracks(&data_tracks_a, &ea);
                let file_b = extract_file_from_tracks(&data_tracks_b, &eb);

                if let (Ok(fa), Ok(fb)) = (file_a, file_b) {
                    pair.content = diff::content::compare_file_content(&fa, &fb);
                    compared += 1;
                }
            }
            println!("  내용 비교 완료: {}개 파일", compared);
        }

        file_list_diff = Some(fldiff);
    }

    // ── 리포트 출력 ───────────────────────────────────────────────────────────
    let report = diff::DiffReport {
        path_a: config.gdi_path_a.clone(),
        path_b: config.gdi_path_b.clone(),
        bin_diff,
        file_list: file_list_diff,
    };

    std::fs::create_dir_all(&config.output_dir)?;

    // summary.txt
    let summary_path = Path::new(&config.output_dir).join("summary.txt");
    let mut f = std::io::BufWriter::new(std::fs::File::create(&summary_path)?);
    diff::output::write_summary(&report, &mut f)?;
    println!("summary → {}", summary_path.display());

    // diff.json
    let json_path = Path::new(&config.output_dir).join("diff.json");
    let mut f = std::io::BufWriter::new(std::fs::File::create(&json_path)?);
    diff::output::write_json(&report, &mut f)?;
    println!("json    → {}", json_path.display());

    // bin_diff.txt (detail 모드)
    if config.detail
        && let (Some(bd), Some(da), Some(db)) = (&report.bin_diff, &data_a_opt, &data_b_opt) {
            let detail_path = Path::new(&config.output_dir).join("bin_diff.txt");
            let mut f = std::io::BufWriter::new(std::fs::File::create(&detail_path)?);
            diff::output::write_bin_detail(bd, da, db, config.context_bytes, &mut f)?;
            println!("상세    → {}", detail_path.display());
        }

    println!("\n완료 → {}", config.output_dir);
    Ok(())
}

// ── 헬퍼 함수 ─────────────────────────────────────────────────────────────────

/// GDI에서 ISO9660 루트 엔트리 목록을 반환한다.
fn load_iso_entries(gdi_path: &str) -> Result<Vec<disc::DirectoryEntry>> {
    let gdi = disc::parse_gdi(gdi_path)?;
    let mut data_tracks: Vec<(u32, disc::DiscImage)> = Vec::new();
    for track in &gdi.tracks {
        if track.track_type == 4 {
            let mut d = disc::DiscImage::from_bin_file(Path::new(&track.filename))
                .with_context(|| format!("트랙 {} 로드 실패", track.number))?;
            d.set_lba_offset(track.lba_start as usize);
            data_tracks.push((track.lba_start, d));
        }
    }
    let main_track = gdi.main_data_track().context("메인 데이터 트랙 없음")?;
    let main_disc = data_tracks.iter()
        .find(|(lba, _)| *lba == main_track.lba_start)
        .map(|(_, d)| d)
        .context("메인 데이터 트랙 DiscImage 없음")?;
    let iso = disc::Iso9660::parse(main_disc).map_err(|e| anyhow::anyhow!("{}", e))?;
    iso.list_root(main_disc).map_err(|e| anyhow::anyhow!("{}", e))
}

/// GDI에서 (데이터트랙 벡터, 메인DiscImage) 반환.
/// 메인 DiscImage는 data_tracks에서 복제 없이 반환하기 위해 별도 로드.
fn load_disc_tracks(gdi_path: &str) -> Result<(Vec<(u32, disc::DiscImage)>, disc::DiscImage)> {
    let gdi = disc::parse_gdi(gdi_path)?;
    let mut data_tracks: Vec<(u32, disc::DiscImage)> = Vec::new();
    for track in &gdi.tracks {
        if track.track_type == 4 {
            let mut d = disc::DiscImage::from_bin_file(Path::new(&track.filename))
                .with_context(|| format!("트랙 {} 로드 실패", track.number))?;
            d.set_lba_offset(track.lba_start as usize);
            data_tracks.push((track.lba_start, d));
        }
    }
    let main_track = gdi.main_data_track().context("메인 데이터 트랙 없음")?;
    let main_lba = main_track.lba_start;
    // 메인 디스크 이미지 별도 로드
    let main_track_file = gdi.tracks.iter()
        .find(|t| t.track_type == 4 && t.lba_start == main_lba)
        .context("메인 트랙 파일 없음")?;
    let mut main_disc = disc::DiscImage::from_bin_file(Path::new(&main_track_file.filename))
        .context("메인 트랙 로드 실패")?;
    main_disc.set_lba_offset(main_lba as usize);
    Ok((data_tracks, main_disc))
}

/// 데이터 트랙 목록에서 파일 LBA를 찾아 파일 데이터를 추출한다.
fn extract_file_from_tracks(
    data_tracks: &[(u32, disc::DiscImage)],
    entry: &disc::DirectoryEntry,
) -> Result<Vec<u8>> {
    let disc_ref = data_tracks.iter()
        .find(|(lba_start, d)| {
            let lba_end = *lba_start + d.sector_count() as u32;
            entry.lba >= *lba_start && entry.lba < lba_end
        })
        .map(|(_, d)| d)
        .context("파일 트랙 없음")?;
    disc_ref.extract_file(entry.lba, entry.size)
        .map_err(|e| anyhow::anyhow!("{}", e))
}
