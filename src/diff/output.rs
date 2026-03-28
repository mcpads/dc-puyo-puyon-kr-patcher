//! summary.txt + diff.json 출력 생성.

use std::io::Write;

use anyhow::Result;
use serde::Serialize;

use super::{BinDiff, ContentDiff, DiffReport, RegionType};

// ── JSON 직렬화용 중간 구조체 ─────────────────────────────────────────────────

#[derive(Serialize)]
struct JsonReport<'a> {
    path_a: &'a str,
    path_b: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    bin_diff: Option<JsonBinDiff<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_list: Option<JsonFileList<'a>>,
}

#[derive(Serialize)]
struct JsonBinDiff<'a> {
    size_a: usize,
    size_b: usize,
    total_changed_bytes: usize,
    chunks: Vec<JsonChunk<'a>>,
}

#[derive(Serialize)]
struct JsonChunk<'a> {
    file_offset: usize,
    dc_addr: String,
    size: usize,
    region_type: &'a RegionType,
    #[serde(skip_serializing_if = "Option::is_none")]
    region_label: Option<&'a str>,
    bytes_a: String,
    bytes_b: String,
}

#[derive(Serialize)]
struct JsonFileList<'a> {
    only_a: Vec<JsonFileEntry<'a>>,
    only_b: Vec<JsonFileEntry<'a>>,
    both_modified: Vec<JsonFilePairDiff<'a>>,
}

#[derive(Serialize)]
struct JsonFileEntry<'a> {
    name: &'a str,
    size: u32,
}

#[derive(Serialize)]
struct JsonFilePairDiff<'a> {
    name: &'a str,
    size_a: u32,
    size_b: u32,
    diff_bytes: usize,
    diff_pct: f64,
    size_changed: bool,
}

// ── 공개 함수 ─────────────────────────────────────────────────────────────────

/// 사람이 읽기 쉬운 summary.txt 출력.
pub fn write_summary<W: Write>(report: &DiffReport, w: &mut W) -> Result<()> {
    writeln!(w, "=== ROM Diff 리포트 ===")?;
    writeln!(w, "A: {}", report.path_a)?;
    writeln!(w, "B: {}", report.path_b)?;
    writeln!(w)?;

    // 바이너리 diff 섹션
    if let Some(bin) = &report.bin_diff {
        writeln!(w, "── 바이너리 비교 (1ST_READ.BIN) ──")?;
        writeln!(w, "크기 A: {} bytes", bin.size_a)?;
        writeln!(w, "크기 B: {} bytes", bin.size_b)?;
        if bin.chunks.is_empty() {
            writeln!(w, "결과: 동일")?;
        } else {
            // 영역별 통계
            let mut region_stats: std::collections::BTreeMap<&str, (usize, usize)> =
                std::collections::BTreeMap::new();
            let mut unknown_chunks: Vec<&super::DiffChunk> = Vec::new();
            let mut unknown_bytes = 0usize;

            for chunk in &bin.chunks {
                if let Some(label) = chunk.region_label {
                    let entry = region_stats.entry(label).or_insert((0, 0));
                    entry.0 += 1;
                    entry.1 += chunk.size;
                } else {
                    unknown_chunks.push(chunk);
                    unknown_bytes += chunk.size;
                }
            }

            let known_chunks = bin.chunks.len() - unknown_chunks.len();
            let known_bytes: usize = bin.total_changed_bytes - unknown_bytes;

            writeln!(w, "변경 영역: {}개 (분류됨 {}, 미분류 {})",
                bin.chunks.len(), known_chunks, unknown_chunks.len())?;
            writeln!(w, "변경 바이트: {} bytes ({:.2}%) — 분류됨 {}, 미분류 {}",
                bin.total_changed_bytes,
                bin.total_changed_bytes as f64 / bin.size_a.max(1) as f64 * 100.0,
                known_bytes, unknown_bytes)?;

            // 영역별 요약
            writeln!(w)?;
            writeln!(w, "── 영역별 요약 ──")?;
            for (label, (count, bytes)) in &region_stats {
                writeln!(w, "  {:40} {:3}개  {:6} bytes", label, count, bytes)?;
            }
            if !unknown_chunks.is_empty() {
                writeln!(w, "  {:40} {:3}개  {:6} bytes", "*** 미분류 ***", unknown_chunks.len(), unknown_bytes)?;
            }

            // 미분류 영역 상세 (핵심 — 분석 대상)
            if !unknown_chunks.is_empty() {
                writeln!(w)?;
                writeln!(w, "── 미분류 영역 상세 (분석 대상) ──")?;
                writeln!(w, "{:<12} {:<14} {:>6}  타입", "파일오프셋", "DC주소", "크기")?;
                for chunk in &unknown_chunks {
                    writeln!(w, "0x{:08X}   0x{:08X}   {:6}  {}",
                        chunk.file_offset, chunk.dc_addr, chunk.size,
                        match chunk.region_type { RegionType::Code => "코드", RegionType::Data => "데이터" })?;
                }
            }

            // 전체 목록 (참고용)
            writeln!(w)?;
            writeln!(w, "── 전체 변경 목록 ──")?;
            writeln!(w, "{:<12} {:<14} {:>6}  {:<6}  영역", "파일오프셋", "DC주소", "크기", "타입")?;
            for chunk in &bin.chunks {
                let label = chunk.region_label.unwrap_or("???");
                writeln!(w, "0x{:08X}   0x{:08X}   {:6}  {:<6}  {}",
                    chunk.file_offset, chunk.dc_addr, chunk.size,
                    match chunk.region_type { RegionType::Code => "코드", RegionType::Data => "데이터" },
                    label)?;
            }
        }
        writeln!(w)?;
    }

    // 파일 목록 섹션
    if let Some(fl) = &report.file_list {
        writeln!(w, "── 파일 목록 비교 ──")?;
        writeln!(w, "A에만 있음: {}개", fl.only_a.len())?;
        for e in &fl.only_a {
            writeln!(w, "  [-] {} ({} bytes)", e.name, e.size)?;
        }
        writeln!(w, "B에만 있음: {}개", fl.only_b.len())?;
        for e in &fl.only_b {
            writeln!(w, "  [+] {} ({} bytes)", e.name, e.size)?;
        }

        // all NotCompared 여부 판별
        let all_not_compared = fl.both.iter().all(|p| matches!(p.content, ContentDiff::NotCompared));
        if all_not_compared {
            writeln!(w, "양쪽 존재: {}개 (내용 비교 안 함 — --filter content 추가)", fl.both.len())?;
        } else {
            let identical = fl.both.iter().filter(|p| matches!(p.content, ContentDiff::Identical)).count();
            let modified: Vec<_> = fl.both.iter()
                .filter(|p| !matches!(p.content, ContentDiff::Identical | ContentDiff::NotCompared))
                .collect();
            writeln!(w, "양쪽 존재: {}개 (동일 {}개, 변경 {}개)", fl.both.len(), identical, modified.len())?;
            for p in modified {
                match &p.content {
                    ContentDiff::Modified { diff_bytes, diff_pct } => {
                        writeln!(w, "  [~] {} ({} -> {} bytes, {} 바이트 변경, {:.2}%)",
                            p.name, p.size_a, p.size_b, diff_bytes, diff_pct)?;
                    }
                    ContentDiff::SizeDifferent { size_a, size_b, common_diff_bytes, common_diff_pct } => {
                        writeln!(w, "  [~] {} ({} -> {} bytes, 공통영역 {} 바이트 변경, {:.2}%)",
                            p.name, size_a, size_b, common_diff_bytes, common_diff_pct)?;
                    }
                    _ => {}
                }
            }
        }
        writeln!(w)?;
    }

    Ok(())
}

/// JSON 구조체 출력 (diff.json).
pub fn write_json<W: Write>(report: &DiffReport, w: &mut W) -> Result<()> {
    let bin_diff = report.bin_diff.as_ref().map(|bin| {
        let chunks = bin.chunks.iter().map(|c| JsonChunk {
            file_offset: c.file_offset,
            dc_addr: format!("0x{:08X}", c.dc_addr),
            size: c.size,
            region_type: &c.region_type,
            region_label: c.region_label,
            bytes_a: hex_string(&c.bytes_a),
            bytes_b: hex_string(&c.bytes_b),
        }).collect();
        JsonBinDiff {
            size_a: bin.size_a,
            size_b: bin.size_b,
            total_changed_bytes: bin.total_changed_bytes,
            chunks,
        }
    });

    let file_list = report.file_list.as_ref().map(|fl| {
        let only_a = fl.only_a.iter()
            .map(|e| JsonFileEntry { name: &e.name, size: e.size })
            .collect();
        let only_b = fl.only_b.iter()
            .map(|e| JsonFileEntry { name: &e.name, size: e.size })
            .collect();
        let both_modified = fl.both.iter()
            .filter_map(|p| match &p.content {
                ContentDiff::NotCompared | ContentDiff::Identical => None,
                ContentDiff::Modified { diff_bytes, diff_pct } => Some(JsonFilePairDiff {
                    name: &p.name,
                    size_a: p.size_a,
                    size_b: p.size_b,
                    diff_bytes: *diff_bytes,
                    diff_pct: *diff_pct,
                    size_changed: false,
                }),
                ContentDiff::SizeDifferent { size_a, size_b, common_diff_bytes, common_diff_pct } => {
                    Some(JsonFilePairDiff {
                        name: &p.name,
                        size_a: *size_a,
                        size_b: *size_b,
                        diff_bytes: *common_diff_bytes,
                        diff_pct: *common_diff_pct,
                        size_changed: true,
                    })
                }
            })
            .collect();
        JsonFileList { only_a, only_b, both_modified }
    });

    let json_report = JsonReport {
        path_a: &report.path_a,
        path_b: &report.path_b,
        bin_diff,
        file_list,
    };

    let json = serde_json::to_string_pretty(&json_report)?;
    w.write_all(json.as_bytes())?;
    writeln!(w)?;
    Ok(())
}

/// 상세 바이너리 hex dump 출력 (bin_diff.txt).
/// context_bytes 만큼의 주변 바이트를 포함하여 A/B 사이드바이사이드 출력.
pub fn write_bin_detail<W: Write>(
    bin_diff: &BinDiff,
    data_a: &[u8],
    data_b: &[u8],
    context_bytes: usize,
    w: &mut W,
) -> Result<()> {
    writeln!(w, "=== 바이너리 상세 Diff ===")?;
    writeln!(w, "A: {} bytes, B: {} bytes", bin_diff.size_a, bin_diff.size_b)?;
    writeln!(w, "변경 영역: {}개, 변경 바이트: {}", bin_diff.chunks.len(), bin_diff.total_changed_bytes)?;
    writeln!(w)?;

    for (i, chunk) in bin_diff.chunks.iter().enumerate() {
        let region_str = match chunk.region_type {
            RegionType::Code => "코드",
            RegionType::Data => "데이터",
        };
        let label = chunk.region_label.unwrap_or("???");
        writeln!(w, "──── 영역 #{} | 0x{:08X} | DC 0x{:08X} | {} bytes | {} | {} ────",
            i + 1, chunk.file_offset, chunk.dc_addr, chunk.size, region_str, label)?;

        // context 범위 계산 (16바이트 정렬)
        let ctx_start_raw = chunk.file_offset.saturating_sub(context_bytes);
        let ctx_start = ctx_start_raw & !0xF; // 16바이트 하한 정렬
        let ctx_end_a = (chunk.file_offset + chunk.size + context_bytes).min(data_a.len());
        let ctx_end_b = (chunk.file_offset + chunk.size + context_bytes).min(data_b.len());
        let ctx_end = ctx_end_a.max(ctx_end_b);
        // 16바이트 상한 정렬
        let ctx_end = (ctx_end + 15) & !0xF;
        let ctx_end = ctx_end.min(data_a.len().max(data_b.len()));

        // 헤더
        writeln!(w, "{:<12}  {:<47}  {:<47}  변경", "오프셋", "A (원본)", "B (패치)")?;

        let mut row_start = ctx_start;
        while row_start < ctx_end {
            let row_end = (row_start + 16).min(ctx_end);
            let offset = row_start;

            // A 바이트들 수집
            let bytes_a: Vec<Option<u8>> = (row_start..row_end).map(|idx| {
                if idx < data_a.len() { Some(data_a[idx]) } else { None }
            }).collect();
            let bytes_b: Vec<Option<u8>> = (row_start..row_end).map(|idx| {
                if idx < data_b.len() { Some(data_b[idx]) } else { None }
            }).collect();

            // 헥스 문자열 생성
            let hex_a = format_hex_row(&bytes_a);
            let hex_b = format_hex_row(&bytes_b);

            // 변경 마커 생성
            let diff_marker: String = (row_start..row_end).map(|idx| {
                let in_chunk = idx >= chunk.file_offset && idx < chunk.file_offset + chunk.size;
                if in_chunk {
                    let ba = if idx < data_a.len() { Some(data_a[idx]) } else { None };
                    let bb = if idx < data_b.len() { Some(data_b[idx]) } else { None };
                    if ba != bb { "^^" } else { "  " }
                } else {
                    "  "
                }
            }).collect::<Vec<_>>().join(" ");

            writeln!(w, "0x{:08X}  {:<47}  {:<47}  {}",
                offset, hex_a, hex_b, diff_marker)?;

            row_start += 16;
        }
        writeln!(w)?;
    }

    Ok(())
}

// ── 헬퍼 함수 ─────────────────────────────────────────────────────────────────

fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>().join("")
}

fn format_hex_row(bytes: &[Option<u8>]) -> String {
    bytes.iter().map(|b| match b {
        Some(v) => format!("{:02X}", v),
        None => "--".to_string(),
    }).collect::<Vec<_>>().join(" ")
}
