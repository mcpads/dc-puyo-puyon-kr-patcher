//! patch: DCP 패치 생성 (Universal Dreamcast Patcher 호환)
//!
//! 원본과 패치된 GDI에서 파일을 추출하여 비교,
//! 변경된 파일만 DCP(ZIP) 패치로 묶는다.

use anyhow::{Context, Result};
use std::io::Write;
use std::path::Path;

/// DCP 패치 생성 (원본 GDI 추출 디렉토리 vs 패치 GDI 추출 디렉토리)
pub fn cmd_patch(original_dir: &str, patched_dir: &str, output_dir: &str) -> Result<()> {
    println!("=== DCP 패치 생성 ===\n");

    let orig = Path::new(original_dir);
    let patched = Path::new(patched_dir);
    let out = Path::new(output_dir);
    std::fs::create_dir_all(out)?;

    // 파일 해시 수집
    let orig_files = collect_files(orig)?;
    let patched_files = collect_files(patched)?;

    println!("원본: {}개, 패치: {}개", orig_files.len(), patched_files.len());

    // diff 계산
    let mut changed: Vec<String> = Vec::new();
    let mut new_files: Vec<String> = Vec::new();
    let mut unchanged = 0usize;

    for (name, patched_hash) in &patched_files {
        match orig_files.get(name) {
            Some(orig_hash) if orig_hash == patched_hash => {
                unchanged += 1;
            }
            Some(_) => {
                changed.push(name.clone());
            }
            None => {
                new_files.push(name.clone());
            }
        }
    }

    println!("변경 없음: {}개", unchanged);
    println!("변경됨: {}개", changed.len());
    println!("새 파일: {}개\n", new_files.len());

    let total = changed.len() + new_files.len();
    if total == 0 {
        println!("변경 사항 없음 — DCP 생성 스킵");
        return Ok(());
    }

    // DCP(ZIP) 생성
    let dcp_path = out.join("puyo4_kr.dcp");
    let file = std::fs::File::create(&dcp_path)?;
    let mut zip = zip::ZipWriter::new(file);
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated);

    // 변경된 파일 추가
    for name in &changed {
        let data = std::fs::read(patched.join(name))
            .with_context(|| format!("{} 읽기 실패", name))?;
        let orig_size = orig_files.get(name).map(|_| {
            std::fs::metadata(orig.join(name)).map(|m| m.len()).unwrap_or(0)
        }).unwrap_or(0);
        let diff = data.len() as i64 - orig_size as i64;
        let diff_str = if diff > 0 { format!("+{diff}") } else { format!("{diff}") };
        println!("  [변경] {} ({} → {} bytes, {})", name, orig_size, data.len(), diff_str);

        zip.start_file(name, options)?;
        zip.write_all(&data)?;
    }

    // 새 파일 추가
    for name in &new_files {
        let data = std::fs::read(patched.join(name))
            .with_context(|| format!("{} 읽기 실패", name))?;
        println!("  [신규] {} ({} bytes)", name, data.len());

        zip.start_file(name, options)?;
        zip.write_all(&data)?;
    }

    // 1ST_READ.BIN은 bootsector/IP.BIN과 별도 — DCP에서는 일반 파일로 포함됨
    // (UniversalDreamcastPatcher가 ISO9660 파일시스템에 자동 삽입)

    zip.finish()?;

    let dcp_size = std::fs::metadata(&dcp_path)?.len();
    println!(
        "\nDCP 생성 완료: {} ({} 파일, {:.1}MB)",
        dcp_path.display(),
        total,
        dcp_size as f64 / 1024.0 / 1024.0
    );

    Ok(())
}

/// 디렉토리 내 파일별 MD5 해시 수집
fn collect_files(dir: &Path) -> Result<std::collections::HashMap<String, String>> {
    use std::collections::HashMap;

    let mut result = HashMap::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().to_string();
        let data = std::fs::read(entry.path())?;
        let hash = format!("{:x}", md5::compute(&data));
        result.insert(name, hash);
    }
    Ok(result)
}
