//! 디스어셈블리 분석 요약 리포트.
//!
//! 함수 목록, 명령어 수, XRef 통계, 리터럴풀 통계.

use std::io::Write;

use super::super::address::VAddr;
use super::super::analysis::AnalysisDb;
use super::super::literal_pool::LiteralPoolAnalyzer;
use super::super::xref::XRefReport;

/// 분석 DB에서 요약 리포트 문자열 생성.
pub fn generate_summary(db: &AnalysisDb) -> String {
    let mut lines = Vec::new();

    // 헤더
    lines.push("=== 디스어셈블리 분석 리포트 ===".to_string());
    lines.push(String::new());

    // 명령어 수
    let instruction_count = db.instructions.len();
    let code_count = db.code_count();
    lines.push(format!("명령어 수: {} (코드: {})", instruction_count, code_count));
    lines.push(String::new());

    // 함수 목록
    let function_count = db.functions.len();
    lines.push(format!("함수 수: {}", function_count));
    lines.push(String::new());

    if function_count > 0 {
        lines.push("함수 목록:".to_string());
        lines.push(format!("  {:>10}  {:>8}  {}", "주소", "호출 수", "이름"));
        lines.push(format!("  {:>10}  {:>8}  {}", "----------", "--------", "----"));

        let mut func_list: Vec<(VAddr, &str, usize)> = db.functions.iter().map(|&addr| {
            let label = db.labels.get(&addr).map(|s| s.as_str()).unwrap_or("???");
            let caller_count = db.find_callers(addr).len();
            (addr, label, caller_count)
        }).collect();
        func_list.sort_by_key(|(addr, _, _)| *addr);

        for (addr, label, callers) in &func_list {
            lines.push(format!("  0x{:08X}  {:>8}  {}", addr, callers, label));
        }
        lines.push(String::new());
    }

    // XRef 통계
    let xref_summary = XRefReport::summary(db);
    lines.push(format!("{}", xref_summary));
    lines.push(String::new());

    // 리터럴풀 통계
    let pool_stats = LiteralPoolAnalyzer::classify_all(db);
    lines.push(format!("{}", pool_stats));

    lines.join("\n")
}

/// 분석 리포트를 writer에 출력.
pub fn write_report<W: Write>(db: &AnalysisDb, writer: &mut W) -> std::io::Result<()> {
    let summary = generate_summary(db);
    writeln!(writer, "{}", summary)
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
