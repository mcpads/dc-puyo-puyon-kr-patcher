use super::*;

/// NOP 명령어가 올바르게 포맷되는지 확인.
#[test]
fn test_format_line_basic() {
    let db = AnalysisDb::new();
    let line = DisasmLine {
        addr: 0x0C000000,
        opcode: 0x0009,
        instruction: crate::sh4::classify_game_word(0x0009), // NOP
        branch_target: None,
        literal_pool_addr: None,
        literal_pool_value: None,
    };

    let result = format_listing_line(&line, &db);
    assert!(result.starts_with("0C000000  0009"));
    assert!(result.contains("NOP"));
}

/// 라벨이 있는 함수 헤더가 이름을 표시하는지 확인.
#[test]
fn test_format_function_header() {
    let mut db = AnalysisDb::new();
    db.mark_function(0x0C001000, Some("main".into()));

    let header = format_function_header(0x0C001000, &db);
    assert!(header.contains("main"), "헤더에 함수 이름이 포함되어야 함");
    assert!(header.contains("==="), "헤더에 구분선이 있어야 함");
}

/// 라벨이 없는 함수는 자동 생성 이름을 사용.
#[test]
fn test_format_function_header_auto_label() {
    let mut db = AnalysisDb::new();
    db.mark_function(0x0C002000, None);

    let header = format_function_header(0x0C002000, &db);
    assert!(header.contains("sub_0C002000"));
}

/// 분기 대상에 라벨이 있으면 라벨을 표시.
#[test]
fn test_format_line_branch_with_label() {
    let mut db = AnalysisDb::new();
    db.labels.insert(0x0C001000, "target_func".into());

    let line = DisasmLine {
        addr: 0x0C000000,
        opcode: 0x0009,
        instruction: crate::sh4::classify_game_word(0x0009),
        branch_target: Some(0x0C001000),
        literal_pool_addr: None,
        literal_pool_value: None,
    };

    let result = format_listing_line(&line, &db);
    assert!(result.contains("target_func"));
}

/// 리터럴풀 값이 상수로 해석되면 10진수도 표시.
#[test]
fn test_format_line_literal_pool_constant() {
    let db = AnalysisDb::new();

    let line = DisasmLine {
        addr: 0x0C000000,
        opcode: 0x0009,
        instruction: crate::sh4::classify_game_word(0x0009),
        branch_target: None,
        literal_pool_addr: Some(0x0C000100),
        literal_pool_value: Some(42),
    };

    let result = format_listing_line(&line, &db);
    assert!(result.contains("0x0000002A"), "16진수 값 표시");
    assert!(result.contains("42"), "10진수 값 표시");
}

/// write_listing이 함수 헤더를 삽입하는지 확인.
#[test]
fn test_write_listing_with_function() {
    let mut db = AnalysisDb::new();
    db.mark_function(0x0C000000, Some("entry".into()));

    let line = DisasmLine {
        addr: 0x0C000000,
        opcode: 0x0009,
        instruction: crate::sh4::classify_game_word(0x0009),
        branch_target: None,
        literal_pool_addr: None,
        literal_pool_value: None,
    };
    db.instructions.insert(0x0C000000, line);

    let mut buf = Vec::new();
    write_listing(&db, &mut buf, None, None).unwrap();
    let output = String::from_utf8(buf).unwrap();

    assert!(output.contains("=== entry ==="), "함수 헤더가 출력되어야 함");
    assert!(output.contains("0C000000"), "명령어 주소가 출력되어야 함");
}
