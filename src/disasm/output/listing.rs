//! 디스어셈블리 리스팅 출력.
//!
//! 명령어 한 줄 포맷팅, 함수 헤더, 전체 리스팅 출력.

use std::io::Write;

use super::super::address::VAddr;
use super::super::analysis::AnalysisDb;
use super::super::linear::DisasmLine;
use super::super::literal_pool::{LiteralPoolAnalyzer, LiteralPoolInterpretation};
use super::super::xref::XRefReport;

/// 디스어셈블 라인 하나를 포맷.
///
/// 형식: `{addr:08X}  {opcode:04X}  {instruction:<30}`
/// 뒤에 분기 대상 및 리터럴풀 값 주석 추가.
pub fn format_listing_line(line: &DisasmLine, db: &AnalysisDb) -> String {
    let inst_str = format!("{}", line.instruction);
    let mut result = format!("{:08X}  {:04X}  {:<30}", line.addr, line.opcode, inst_str);

    // 분기 대상 주석
    if let Some(target) = line.branch_target {
        if let Some(label) = db.labels.get(&target) {
            result.push_str(&format!("  ; -> {} (0x{:08X})", label, target));
        } else {
            result.push_str(&format!("  ; -> 0x{:08X}", target));
        }
    }

    // 리터럴풀 값 주석 (해석 포함)
    if let Some(value) = line.literal_pool_value {
        let interp = LiteralPoolAnalyzer::interpret(value, db);
        match interp {
            LiteralPoolInterpretation::HardwareRegister(addr, name) => {
                result.push_str(&format!("  ; =0x{:08X} ({})", addr, name));
            }
            LiteralPoolInterpretation::CodePointer(addr) => {
                if let Some(label) = db.labels.get(&addr) {
                    result.push_str(&format!("  ; =0x{:08X} (code: {})", addr, label));
                } else {
                    result.push_str(&format!("  ; =0x{:08X} (code)", addr));
                }
            }
            LiteralPoolInterpretation::DataPointer(addr) => {
                result.push_str(&format!("  ; =0x{:08X} (data)", addr));
            }
            LiteralPoolInterpretation::Constant(val) => {
                result.push_str(&format!("  ; =0x{:08X} ({})", val, val));
            }
        }
    }

    result
}

/// 함수 헤더 포맷.
///
/// 형식: `\n; === {label} ({xrefs}) ===`
pub fn format_function_header(addr: VAddr, db: &AnalysisDb) -> String {
    let label = db.labels.get(&addr)
        .cloned()
        .unwrap_or_else(|| format!("sub_{:08X}", addr));

    let xrefs_str = XRefReport::format_xrefs_to(db, addr);

    if xrefs_str.is_empty() {
        format!("\n; === {} ===", label)
    } else {
        format!("\n; === {} ({}) ===", label, xrefs_str)
    }
}

/// 전체 리스팅을 writer에 출력.
///
/// `start`/`end` 범위가 지정되면 해당 범위만 출력.
/// 함수 진입점에는 헤더를 삽입.
pub fn write_listing<W: Write>(
    db: &AnalysisDb,
    writer: &mut W,
    start: Option<VAddr>,
    end: Option<VAddr>,
) -> std::io::Result<()> {
    // 범위에 맞는 명령어 이터레이터
    let iter: Box<dyn Iterator<Item = (&VAddr, &DisasmLine)>> = match (start, end) {
        (Some(s), Some(e)) => Box::new(db.instructions.range(s..e)),
        (Some(s), None) => Box::new(db.instructions.range(s..)),
        (None, Some(e)) => Box::new(db.instructions.range(..e)),
        (None, None) => Box::new(db.instructions.iter()),
    };

    for (&addr, line) in iter {
        // 함수 진입점이면 헤더 출력
        if db.functions.contains(&addr) {
            let header = format_function_header(addr, db);
            writeln!(writer, "{}", header)?;
        }

        let formatted = format_listing_line(line, db);
        writeln!(writer, "{}", formatted)?;
    }

    Ok(())
}

#[cfg(test)]
#[path = "listing_tests.rs"]
mod tests;
