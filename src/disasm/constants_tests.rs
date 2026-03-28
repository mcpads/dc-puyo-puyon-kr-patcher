use super::*;
use crate::disasm::address::MemoryRegion;
use crate::disasm::linear::disassemble_linear;

/// MOV #80,R4가 value=80에 대해 검색되는지 확인
#[test]
fn test_find_mov_imm_constant() {
    // MOV #80,R4: imm=80=0x50, rn=4 → opcode = 0xE450
    let opcode: u16 = 0xE450;
    let base: VAddr = 0x0C000000;
    let mut data = vec![0u8; 16];
    data[0..2].copy_from_slice(&opcode.to_le_bytes());

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", base, data));

    let lines = disassemble_linear(&space, base, base + 2);
    assert_eq!(lines.len(), 1);

    let mut db = AnalysisDb::new();
    for line in &lines {
        db.mark_code(line.addr);
        db.instructions.insert(line.addr, line.clone());
    }

    let refs = find_constant_refs(&db, &space, 80);
    assert!(!refs.is_empty(), "MOV #80,R4가 검색되어야 함");
    assert_eq!(refs[0].addr, base);
    assert_eq!(refs[0].source, ConstSource::MovImm(base));
}

/// 리터럴 풀 엔트리에서 value=160이 검색되는지 확인
#[test]
fn test_find_literal_pool_constant() {
    let _base: VAddr = 0x0C000000;
    let pool_addr: VAddr = 0x0C000100;

    let mut db = AnalysisDb::new();
    db.mark_literal_pool(pool_addr, 160);

    let space = AddressSpace::new();

    let refs = find_constant_refs(&db, &space, 160);
    assert!(!refs.is_empty(), "리터럴 풀 값 160이 검색되어야 함");
    assert_eq!(refs[0].addr, pool_addr);
    assert_eq!(refs[0].source, ConstSource::LiteralPool(pool_addr));
}

/// 데이터 영역에서 u32 LE 값 80이 검색되는지 확인
#[test]
fn test_find_data_table_constant() {
    let base: VAddr = 0x0C010000;
    let mut data = vec![0u8; 16];
    // 오프셋 4에 값 80을 u32 LE로 기록
    data[4..8].copy_from_slice(&80u32.to_le_bytes());

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("data", base, data));

    // DB에 해당 주소를 Data로 분류 (또는 분류하지 않음 — 둘 다 검색 대상)
    let db = AnalysisDb::new();

    let refs = find_constant_refs(&db, &space, 80);
    assert!(!refs.is_empty(), "데이터 영역의 u32 값 80이 검색되어야 함");

    let data_ref = refs.iter().find(|r| r.addr == base + 4).unwrap();
    assert_eq!(data_ref.source, ConstSource::DataWord(base + 4));
}

/// Code로 분류된 주소는 데이터 검색에서 제외되는지 확인
#[test]
fn test_skip_code_addr_in_data_search() {
    let base: VAddr = 0x0C000000;
    let mut data = vec![0u8; 8];
    data[0..4].copy_from_slice(&42u32.to_le_bytes());

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", base, data));

    let mut db = AnalysisDb::new();
    db.addr_types.insert(base, AddrType::Code);

    let refs = find_constant_refs(&db, &space, 42);
    // Code로 분류된 주소는 DataWord로 나타나면 안 됨
    let data_refs: Vec<_> = refs
        .iter()
        .filter(|r| matches!(r.source, ConstSource::DataWord(_)))
        .collect();
    assert!(data_refs.is_empty(), "Code 주소는 DataWord로 검색되면 안 됨");
}

/// find_multiple_constants가 여러 값을 올바르게 검색하는지 확인
#[test]
fn test_find_multiple_constants() {
    let base: VAddr = 0x0C000000;
    let mut data = vec![0u8; 16];
    data[0..4].copy_from_slice(&80u32.to_le_bytes());
    data[4..8].copy_from_slice(&160u32.to_le_bytes());

    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", base, data));

    let db = AnalysisDb::new();

    let results = find_multiple_constants(&db, &space, &[80, 160]);
    assert_eq!(results.len(), 2);
    assert_eq!(results[0].0, 80);
    assert!(!results[0].1.is_empty());
    assert_eq!(results[1].0, 160);
    assert!(!results[1].1.is_empty());
}
