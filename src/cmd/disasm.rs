use anyhow::{Context, Result};
use std::path::Path;

use crate::disc;
use crate::disasm;

/// 디스어셈블리 설정.
pub struct DisasmConfig {
    pub gdi_path: String,
    pub output_dir: String,
    pub recursive: bool,
    pub listing: bool,
    pub report: bool,
    pub callgraph: bool,
    pub loops: bool,
    pub constants: Option<String>,
    pub range: Option<String>,
    pub func_addr: Option<String>,
}

pub fn cmd_disasm(config: &DisasmConfig) -> Result<()> {
    println!("=== SH-4 디스어셈블리 ===\n");

    // 1. 1ST_READ.BIN 로드
    let first_read = load_first_read_bin(&config.gdi_path)?;
    println!("1ST_READ.BIN: {} bytes", first_read.len());

    // DC 메모리 매핑: 1ST_READ.BIN → 0x8C010000
    const BIN_BASE: u32 = crate::addr::RAM_BASE;
    let mut space = disasm::AddressSpace::new();
    space.add_region(disasm::MemoryRegion::new("1ST_READ.BIN", BIN_BASE, first_read));
    let bin_end = space.regions()[0].end_addr();

    // 2. 주소 범위 파싱
    let (analysis_start, analysis_end) = parse_disasm_range(
        config.range.as_deref(), config.func_addr.as_deref(), BIN_BASE, bin_end,
    )?;
    println!("분석 범위: 0x{:08X}..0x{:08X} ({} bytes)\n",
        analysis_start, analysis_end, analysis_end - analysis_start);

    // 3. 분석 수행
    let db = if config.recursive {
        println!("재귀 분석 수행...");
        let mut dis = disasm::RecursiveDisassembler::new(&space);
        dis.add_entry_point(analysis_start, None);
        let mut db = dis.run_deep();
        disasm::functions::detect_functions(&space, &mut db, analysis_start, analysis_end);
        disasm::functions::register_call_targets(&mut db);
        println!("  명령어: {}, 함수: {}", db.instructions.len(), db.functions.len());
        db
    } else {
        println!("선형 분석 수행...");
        let lines = disasm::disassemble_linear(&space, analysis_start, analysis_end);
        let mut db = disasm::AnalysisDb::new();
        for line in lines {
            db.mark_code(line.addr);
            if let Some(pool_addr) = line.literal_pool_addr
                && let Some(value) = line.literal_pool_value {
                    db.mark_literal_pool(pool_addr, value);
                    db.add_xref(disasm::XRef {
                        from: line.addr, to: pool_addr,
                        kind: disasm::XRefKind::LiteralPoolRef,
                    });
                }
            db.instructions.insert(line.addr, line);
        }
        disasm::functions::detect_functions(&space, &mut db, analysis_start, analysis_end);
        println!("  명령어: {}, 함수: {}", db.instructions.len(), db.functions.len());
        db
    };

    // 4. 출력
    std::fs::create_dir_all(&config.output_dir)?;
    let default_mode = !config.listing && !config.report && !config.callgraph
        && !config.loops && config.constants.is_none();

    if config.listing || default_mode {
        let path = std::path::Path::new(&config.output_dir).join("listing.txt");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        disasm::output::listing::write_listing(
            &db, &mut f, Some(analysis_start), Some(analysis_end),
        )?;
        println!("리스팅 → {}", path.display());
    }

    if config.report || default_mode {
        let path = std::path::Path::new(&config.output_dir).join("report.txt");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        disasm::output::report::write_report(&db, &mut f)?;
        println!("리포트 → {}", path.display());
    }

    if config.callgraph {
        let graph = disasm::callgraph::build_callgraph(&db);
        let path = std::path::Path::new(&config.output_dir).join("callgraph.txt");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        let focus = config.func_addr.as_deref().and_then(|s| parse_disasm_hex(s).ok());
        disasm::callgraph::write_callgraph(&graph, &db, &mut f, focus, 5)?;
        println!("콜그래프 → {}", path.display());
    }

    if config.loops {
        let detected = disasm::loops::detect_loops(&db);
        let path = std::path::Path::new(&config.output_dir).join("loops.txt");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        use std::io::Write;
        writeln!(f, "=== 루프 감지 결과 ({} 개) ===\n", detected.len())?;
        for lp in &detected {
            let func_str = db.containing_function(lp.header)
                .and_then(|a| db.labels.get(&a).cloned())
                .unwrap_or_else(|| format!("0x{:08X}", lp.header));
            let bound_str = match (lp.estimated_bound, lp.bound_constant) {
                (Some(b), Some(c)) => format!("반복 ~{} (상수 {})", b, c),
                _ => "반복 횟수 불명".to_string(),
            };
            writeln!(f, "  루프 0x{:08X}..0x{:08X}  함수: {}  {}",
                lp.header, lp.backedge_from, func_str, bound_str)?;
        }
        println!("루프 감지 → {} ({} 개)", path.display(), detected.len());
    }

    if let Some(const_str) = config.constants.as_deref() {
        let values: Vec<u32> = const_str.split(',')
            .filter_map(|s| {
                let s = s.trim();
                if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
                    u32::from_str_radix(hex, 16).ok()
                } else {
                    s.parse().ok()
                }
            })
            .collect();
        let results = disasm::constants::find_multiple_constants(&db, &space, &values);
        let path = std::path::Path::new(&config.output_dir).join("constants.txt");
        let mut f = std::io::BufWriter::new(std::fs::File::create(&path)?);
        use std::io::Write;
        for (value, refs) in &results {
            writeln!(f, "\n=== 상수 {} (0x{:X}) — {}개소 ===", value, value, refs.len())?;
            for r in refs {
                let func_str = r.function
                    .map_or("(없음)".to_string(), |a| {
                        db.labels.get(&a).cloned().unwrap_or_else(|| format!("0x{:08X}", a))
                    });
                writeln!(f, "  0x{:08X}  {:?}  함수: {}", r.addr, r.source, func_str)?;
            }
        }
        println!("상수 검색 → {}", path.display());
    }

    println!("\n분석 완료 → {}", config.output_dir);
    Ok(())
}

/// GDI에서 1ST_READ.BIN 추출.
pub fn load_first_read_bin(gdi_path: &str) -> Result<Vec<u8>> {
    let gdi = disc::parse_gdi(gdi_path)?;
    let mut data_tracks: Vec<(u32, disc::DiscImage)> = Vec::new();
    for track in &gdi.tracks {
        if track.track_type == 4 {
            let mut d = disc::DiscImage::from_bin_file(Path::new(&track.filename))?;
            d.set_lba_offset(track.lba_start as usize);
            data_tracks.push((track.lba_start, d));
        }
    }
    let main_track = gdi.main_data_track().context("메인 데이터 트랙 없음")?;
    let main_idx = data_tracks.iter()
        .position(|(lba, _)| *lba == main_track.lba_start)
        .context("메인 트랙 인덱스 없음")?;
    let iso = disc::Iso9660::parse(&data_tracks[main_idx].1)?;
    let entry = iso.find_file(&data_tracks[main_idx].1, "1ST_READ.BIN")?
        .context("1ST_READ.BIN 없음")?;
    let file_track_idx = data_tracks.iter()
        .position(|(lba, d)| entry.lba >= *lba && entry.lba < *lba + d.sector_count() as u32)
        .context("1ST_READ.BIN 트랙 없음")?;
    Ok(data_tracks[file_track_idx].1.extract_file(entry.lba, entry.size)?)
}

/// disasm 주소 범위 파싱.
fn parse_disasm_range(
    range: Option<&str>, func_addr: Option<&str>,
    default_start: u32, default_end: u32,
) -> Result<(u32, u32)> {
    if let Some(range_str) = range {
        let parts: Vec<&str> = range_str.split("..").collect();
        anyhow::ensure!(parts.len() == 2, "범위 형식: 0xSTART..0xEND");
        let start = parse_disasm_hex(parts[0])?;
        let end = parse_disasm_hex(parts[1])?;
        Ok((start, end))
    } else if let Some(addr_str) = func_addr {
        let addr = parse_disasm_hex(addr_str)?;
        Ok((addr, (addr + 0x1000).min(default_end)))
    } else {
        Ok((default_start, default_end))
    }
}

fn parse_disasm_hex(s: &str) -> Result<u32> {
    let s = s.trim();
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        u32::from_str_radix(hex, 16).context("16진수 파싱 실패")
    } else {
        s.parse::<u32>().context("주소 파싱 실패")
    }
}
