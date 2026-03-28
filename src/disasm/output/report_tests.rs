use super::*;

/// 리포트에 올바른 함수 수가 표시되는지 확인.
#[test]
fn test_report_function_count() {
    let mut db = AnalysisDb::new();
    db.mark_function(0x0C000000, Some("main".into()));
    db.mark_function(0x0C001000, Some("update".into()));
    db.mark_function(0x0C002000, None);

    let report = generate_summary(&db);
    assert!(report.contains("함수 수: 3"), "함수 수가 3이어야 함: {}", report);
    assert!(report.contains("main"), "main 함수가 목록에 있어야 함");
    assert!(report.contains("update"), "update 함수가 목록에 있어야 함");
    assert!(report.contains("sub_0C002000"), "자동 생성 이름이 있어야 함");
}

/// 빈 DB에서도 리포트가 정상 생성되는지 확인.
#[test]
fn test_report_empty_db() {
    let db = AnalysisDb::new();
    let report = generate_summary(&db);
    assert!(report.contains("함수 수: 0"));
    assert!(report.contains("명령어 수: 0"));
}

/// write_report가 정상적으로 출력하는지 확인.
#[test]
fn test_write_report() {
    let mut db = AnalysisDb::new();
    db.mark_function(0x0C000000, Some("entry".into()));

    let mut buf = Vec::new();
    write_report(&db, &mut buf).unwrap();
    let output = String::from_utf8(buf).unwrap();
    assert!(output.contains("entry"));
    assert!(output.contains("함수 수: 1"));
}
