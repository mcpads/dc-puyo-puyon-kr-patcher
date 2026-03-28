use super::*;
use crate::disasm::address::MemoryRegion;
use crate::disasm::analysis::{XRef, XRefKind};

/// STS.L PR,@-R15 단일 프롤로그 탐지.
#[test]
fn test_detect_prologue() {
    // 0x4F22 LE = [0x22, 0x4F]
    let mut data = vec![0x09, 0x00]; // NOP
    data.extend_from_slice(&[0x22, 0x4F]); // STS.L PR,@-R15
    data.extend_from_slice(&[0x09, 0x00]); // NOP

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));

    let mut db = AnalysisDb::new();
    detect_functions(&space, &mut db, 0x0C000000, 0x0C000006);

    assert_eq!(db.functions.len(), 1);
    assert!(db.functions.contains(&0x0C000002));
}

/// 두 개의 프롤로그가 올바른 주소에서 탐지되는지 확인.
#[test]
fn test_detect_multiple_functions() {
    let mut data = Vec::new();
    // 함수 1: 0x0C000000
    data.extend_from_slice(&[0x22, 0x4F]); // STS.L PR,@-R15
    data.extend_from_slice(&[0x09, 0x00]); // NOP
    data.extend_from_slice(&[0x09, 0x00]); // NOP
    data.extend_from_slice(&[0x09, 0x00]); // NOP
    // 함수 2: 0x0C000008
    data.extend_from_slice(&[0x22, 0x4F]); // STS.L PR,@-R15
    data.extend_from_slice(&[0x09, 0x00]); // NOP

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));

    let mut db = AnalysisDb::new();
    detect_functions(&space, &mut db, 0x0C000000, 0x0C00000C);

    assert_eq!(db.functions.len(), 2);
    assert!(db.functions.contains(&0x0C000000));
    assert!(db.functions.contains(&0x0C000008));
}

/// NOP만 있는 시퀀스에서 false positive가 발생하지 않는지 확인.
#[test]
fn test_no_false_positive() {
    // NOP (0x0009) × 4
    let data = vec![0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00];

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));

    let mut db = AnalysisDb::new();
    detect_functions(&space, &mut db, 0x0C000000, 0x0C000008);

    assert!(db.functions.is_empty());
}

/// 이미 등록된 함수 주소는 중복 등록하지 않는지 확인.
#[test]
fn test_skip_already_registered() {
    let mut data = Vec::new();
    data.extend_from_slice(&[0x22, 0x4F]); // STS.L PR,@-R15

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));

    let mut db = AnalysisDb::new();
    db.mark_function(0x0C000000, Some("existing".into()));

    detect_functions(&space, &mut db, 0x0C000000, 0x0C000002);

    assert_eq!(db.functions.len(), 1);
    // 기존 라벨이 보존되는지 확인
    assert_eq!(db.labels.get(&0x0C000000), Some(&"existing".to_string()));
}

/// register_call_targets: Call xref 대상이 함수로 등록되는지 확인.
#[test]
fn test_register_call_targets() {
    let mut db = AnalysisDb::new();

    // Call xref 추가: 0x0C001000 → 0x0C002000
    db.add_xref(XRef {
        from: 0x0C001000,
        to: 0x0C002000,
        kind: XRefKind::Call,
    });

    // Branch xref 추가 (함수로 등록되면 안 됨)
    db.add_xref(XRef {
        from: 0x0C001004,
        to: 0x0C003000,
        kind: XRefKind::Branch,
    });

    register_call_targets(&mut db);

    assert!(db.functions.contains(&0x0C002000));
    assert!(!db.functions.contains(&0x0C003000));
}
