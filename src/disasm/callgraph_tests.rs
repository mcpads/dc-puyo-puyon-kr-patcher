use super::*;
use super::super::analysis::{AnalysisDb, XRef, XRefKind};

/// 3개 함수의 호출 관계를 검증한다.
///
/// main(0x1000) → helper(0x2000) → leaf(0x3000)
///              → leaf(0x3000)
#[test]
fn test_build_callgraph() {
    let mut db = AnalysisDb::new();

    // 함수 등록
    db.mark_function(0x1000, Some("main".into()));
    db.mark_function(0x2000, Some("helper".into()));
    db.mark_function(0x3000, Some("leaf".into()));

    // main → helper (0x1010에서 호출)
    db.add_xref(XRef {
        from: 0x1010,
        to: 0x2000,
        kind: XRefKind::Call,
    });

    // main → leaf (0x1020에서 호출)
    db.add_xref(XRef {
        from: 0x1020,
        to: 0x3000,
        kind: XRefKind::Call,
    });

    // helper → leaf (0x2010에서 호출)
    db.add_xref(XRef {
        from: 0x2010,
        to: 0x3000,
        kind: XRefKind::Call,
    });

    // Branch는 무시되어야 함
    db.add_xref(XRef {
        from: 0x1030,
        to: 0x1040,
        kind: XRefKind::Branch,
    });

    let graph = build_callgraph(&db);

    // main의 callee: helper, leaf
    let main_callees = graph.callees(0x1000);
    assert_eq!(main_callees, &[0x2000, 0x3000]);

    // helper의 callee: leaf
    let helper_callees = graph.callees(0x2000);
    assert_eq!(helper_callees, &[0x3000]);

    // leaf는 아무것도 호출하지 않음
    let leaf_callees = graph.callees(0x3000);
    assert!(leaf_callees.is_empty());

    // leaf의 caller: helper, main
    let leaf_callers = graph.callers(0x3000);
    assert_eq!(leaf_callers, &[0x1000, 0x2000]);

    // main은 아무도 호출하지 않음 (루트)
    let main_callers = graph.callers(0x1000);
    assert!(main_callers.is_empty());
}

/// 트리 출력에 함수 이름이 포함되는지 확인한다.
#[test]
fn test_format_tree() {
    let mut db = AnalysisDb::new();

    db.mark_function(0x1000, Some("main".into()));
    db.mark_function(0x2000, Some("helper".into()));
    db.mark_function(0x3000, Some("leaf".into()));

    db.add_xref(XRef {
        from: 0x1010,
        to: 0x2000,
        kind: XRefKind::Call,
    });

    db.add_xref(XRef {
        from: 0x2010,
        to: 0x3000,
        kind: XRefKind::Call,
    });

    let graph = build_callgraph(&db);
    let tree = format_callee_tree(&graph, &db, 0x1000, 3);

    // 모든 함수 이름이 트리에 포함되어야 함
    assert!(tree.contains("main"), "트리에 main이 없음: {tree}");
    assert!(tree.contains("helper"), "트리에 helper가 없음: {tree}");
    assert!(tree.contains("leaf"), "트리에 leaf가 없음: {tree}");
}

/// 재귀 호출 사이클이 감지되는지 확인한다.
#[test]
fn test_cycle_detection() {
    let mut db = AnalysisDb::new();

    db.mark_function(0x1000, Some("func_a".into()));
    db.mark_function(0x2000, Some("func_b".into()));

    // func_a → func_b
    db.add_xref(XRef {
        from: 0x1010,
        to: 0x2000,
        kind: XRefKind::Call,
    });

    // func_b → func_a (사이클)
    db.add_xref(XRef {
        from: 0x2010,
        to: 0x1000,
        kind: XRefKind::Call,
    });

    let graph = build_callgraph(&db);
    let tree = format_callee_tree(&graph, &db, 0x1000, 10);

    // 재귀 표시가 포함되어야 함
    assert!(tree.contains("(재귀)"), "사이클 감지 실패: {tree}");
}

/// write_callgraph의 focus 모드를 검증한다.
#[test]
fn test_write_callgraph_focus() {
    let mut db = AnalysisDb::new();

    db.mark_function(0x1000, Some("main".into()));
    db.mark_function(0x2000, Some("target".into()));

    db.add_xref(XRef {
        from: 0x1010,
        to: 0x2000,
        kind: XRefKind::Call,
    });

    let graph = build_callgraph(&db);

    let mut buf = Vec::new();
    write_callgraph(&graph, &db, &mut buf, Some(0x2000), 3).unwrap();
    let output = String::from_utf8(buf).unwrap();

    // focus 함수 이름, 호출하는 쪽 정보 포함 확인
    assert!(output.contains("target"), "출력에 target이 없음: {output}");
    assert!(output.contains("main"), "출력에 caller main이 없음: {output}");
    assert!(output.contains("호출하는 쪽"), "호출하는 쪽 섹션이 없음: {output}");
}

/// write_callgraph의 루트 함수 모드를 검증한다.
#[test]
fn test_write_callgraph_roots() {
    let mut db = AnalysisDb::new();

    db.mark_function(0x1000, Some("root_func".into()));
    db.mark_function(0x2000, Some("child_func".into()));

    db.add_xref(XRef {
        from: 0x1010,
        to: 0x2000,
        kind: XRefKind::Call,
    });

    let graph = build_callgraph(&db);

    let mut buf = Vec::new();
    write_callgraph(&graph, &db, &mut buf, None, 3).unwrap();
    let output = String::from_utf8(buf).unwrap();

    // 루트 함수 섹션 포함 확인
    assert!(output.contains("루트 함수"), "루트 함수 섹션이 없음: {output}");
    assert!(output.contains("root_func"), "출력에 root_func가 없음: {output}");
}

/// 중복 호출이 deduplicate 되는지 확인한다.
#[test]
fn test_dedup_edges() {
    let mut db = AnalysisDb::new();

    db.mark_function(0x1000, Some("caller".into()));
    db.mark_function(0x2000, Some("callee".into()));

    // 같은 함수를 여러 곳에서 호출
    db.add_xref(XRef {
        from: 0x1010,
        to: 0x2000,
        kind: XRefKind::Call,
    });
    db.add_xref(XRef {
        from: 0x1020,
        to: 0x2000,
        kind: XRefKind::Call,
    });
    db.add_xref(XRef {
        from: 0x1030,
        to: 0x2000,
        kind: XRefKind::Call,
    });

    let graph = build_callgraph(&db);

    // 중복 제거 후 callee는 1개만 있어야 함
    assert_eq!(graph.callees(0x1000).len(), 1);
    assert_eq!(graph.callees(0x1000), &[0x2000]);

    // caller도 1개만 있어야 함
    assert_eq!(graph.callers(0x2000).len(), 1);
    assert_eq!(graph.callers(0x2000), &[0x1000]);
}
