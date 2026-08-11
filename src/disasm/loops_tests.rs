use super::*;
use crate::disasm::analysis::{AnalysisDb, XRef, XRefKind};
use crate::disasm::linear::DisasmLine;
use crate::sh4;

/// 테스트 헬퍼: 주소에 디코딩된 명령어를 AnalysisDb에 삽입한다.
fn insert_instruction(db: &mut AnalysisDb, addr: VAddr, opcode: u16) {
    let inst = sh4::classify_game_word(opcode);
    let analysis = match inst {
        sh4::DecodedWord::Instruction(instruction) => {
            sh4::analyze_game_instruction(&instruction, addr).unwrap()
        }
        sh4::DecodedWord::Unknown { word } => panic!("unexpected reserved word 0x{word:04X}"),
    };
    let line = DisasmLine {
        addr,
        opcode,
        instruction: inst,
        branch_target: analysis.branch_target,
        literal_pool_addr: analysis.literal_pool_address,
        literal_pool_value: None,
    };
    db.instructions.insert(addr, line);
}

/// 테스트 헬퍼: 리터럴풀 값이 포함된 명령어를 삽입한다.
fn insert_instruction_with_pool(
    db: &mut AnalysisDb,
    addr: VAddr,
    opcode: u16,
    pool_value: u32,
) {
    let inst = sh4::classify_game_word(opcode);
    let analysis = match inst {
        sh4::DecodedWord::Instruction(instruction) => {
            sh4::analyze_game_instruction(&instruction, addr).unwrap()
        }
        sh4::DecodedWord::Unknown { word } => panic!("unexpected reserved word 0x{word:04X}"),
    };
    let line = DisasmLine {
        addr,
        opcode,
        instruction: inst,
        branch_target: analysis.branch_target,
        literal_pool_addr: analysis.literal_pool_address,
        literal_pool_value: Some(pool_value),
    };
    db.instructions.insert(addr, line);
}

/// 조건 분기(BF)로 백엣지 — 0x1004에서 0x1000으로 분기하면 루프로 감지.
#[test]
fn test_detect_backedge() {
    let mut db = AnalysisDb::new();

    // 0x1000: NOP (0x0009)
    insert_instruction(&mut db, 0x1000, 0x0009);
    // 0x1002: NOP
    insert_instruction(&mut db, 0x1002, 0x0009);
    // 0x1004: BF 0x1000 (disp = (0x1000 - 0x1004 - 4) / 2 = -4, 0xFC)
    // 옵코드: 0x8BFC
    insert_instruction(&mut db, 0x1004, 0x8BFC);

    // 백엣지 xref 추가: 0x1004 → 0x1000
    db.add_xref(XRef {
        from: 0x1004,
        to: 0x1000,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1, "백엣지 1개 감지");
    assert_eq!(loops[0].header, 0x1000);
    assert_eq!(loops[0].backedge_from, 0x1004);
}

/// 전방 분기는 루프가 아니다.
#[test]
fn test_no_loop_forward_branch() {
    let mut db = AnalysisDb::new();

    // 0x1000: BT 0x100A (disp = (0x100A - 0x1000 - 4) / 2 = 3)
    // 옵코드: 0x8903
    insert_instruction(&mut db, 0x1000, 0x8903);

    // 전방 xref: 0x1000 → 0x100A (from < to)
    db.add_xref(XRef {
        from: 0x1000,
        to: 0x100A,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert!(loops.is_empty(), "전방 분기는 루프가 아님");
}

/// 중첩 루프: 두 개의 독립적인 백엣지가 각각 감지된다.
#[test]
fn test_nested_loops() {
    let mut db = AnalysisDb::new();

    // 외부 루프: 0x2000 ~ 0x2020, 백엣지 0x2020 → 0x2000
    insert_instruction(&mut db, 0x2000, 0x0009); // NOP
    insert_instruction(&mut db, 0x2020, 0x8BEE); // BF (어떤 옵코드 — 실제 타겟은 xref로 제어)

    // 내부 루프: 0x2008 ~ 0x2010, 백엣지 0x2010 → 0x2008
    insert_instruction(&mut db, 0x2008, 0x0009); // NOP
    insert_instruction(&mut db, 0x2010, 0x8BFA); // BF

    // 백엣지 xref 추가
    db.add_xref(XRef {
        from: 0x2020,
        to: 0x2000,
        kind: XRefKind::ConditionalBranch,
    });
    db.add_xref(XRef {
        from: 0x2010,
        to: 0x2008,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 2, "중첩 루프 2개 감지");

    // header 주소로 정렬됨
    assert_eq!(loops[0].header, 0x2000);
    assert_eq!(loops[0].backedge_from, 0x2020);
    assert_eq!(loops[1].header, 0x2008);
    assert_eq!(loops[1].backedge_from, 0x2010);
}

/// DT 루프: MOV #10, R5 → DT R5 → BF → 루프 반복 횟수 10 추정.
#[test]
fn test_dt_loop_bound() {
    let mut db = AnalysisDb::new();

    // 0x3000: MOV #10, R5 → 0xE50A
    insert_instruction(&mut db, 0x3000, 0xE50A);
    // 0x3002: NOP (루프 본문)
    insert_instruction(&mut db, 0x3002, 0x0009);
    // 0x3004: DT R5 → 0x4510
    insert_instruction(&mut db, 0x3004, 0x4510);
    // 0x3006: BF 0x3002 (disp = (0x3002 - 0x3006 - 4) / 2 = -4, 0xFC)
    // 옵코드: 0x8BFC
    insert_instruction(&mut db, 0x3006, 0x8BFC);

    db.add_xref(XRef {
        from: 0x3006,
        to: 0x3002,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].header, 0x3002);
    assert_eq!(loops[0].estimated_bound, Some(10));
    assert_eq!(loops[0].bound_constant, Some(10));
}

/// CMP/EQ #imm 루프 — CmpEqImm으로 반복 횟수 추정.
#[test]
fn test_cmpeqimm_loop_bound() {
    let mut db = AnalysisDb::new();

    // 0x4000: NOP (루프 시작)
    insert_instruction(&mut db, 0x4000, 0x0009);
    // 0x4002: CMP/EQ #5, R0 → 0x8805
    insert_instruction(&mut db, 0x4002, 0x8805);
    // 0x4004: BF 0x4000 (disp = (0x4000 - 0x4004 - 4) / 2 = -4, 0xFC)
    insert_instruction(&mut db, 0x4004, 0x8BFC);

    db.add_xref(XRef {
        from: 0x4004,
        to: 0x4000,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].estimated_bound, Some(5));
    assert_eq!(loops[0].bound_constant, Some(5));
}

/// CMP/GE 루프 — 레지스터 역추적으로 비교 상수 추정.
#[test]
fn test_cmpge_with_backtrack() {
    let mut db = AnalysisDb::new();

    // 0x5000: MOV #20, R3 → 0xE314
    insert_instruction(&mut db, 0x5000, 0xE314);
    // 0x5002: NOP (루프 시작)
    insert_instruction(&mut db, 0x5002, 0x0009);
    // 0x5004: CMP/GE R3, R4 → 0x3437 (CMP/GE Rm,Rn: 0x3nm3 where n=4, m=3)
    // 실제: 0x3000 | (n << 8) | (m << 4) | 3 = 0x3000 | 0x400 | 0x30 | 3 = 0x3433
    insert_instruction(&mut db, 0x5004, 0x3433);
    // 0x5006: BF 0x5002
    insert_instruction(&mut db, 0x5006, 0x8BFC);

    db.add_xref(XRef {
        from: 0x5006,
        to: 0x5002,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    // CMP/GE R3, R4: rm = R3, 역추적으로 R3 = 20
    assert_eq!(loops[0].estimated_bound, Some(20));
    assert_eq!(loops[0].bound_constant, Some(20));
}

/// 리터럴풀 로드로 비교 상수가 설정된 루프.
#[test]
fn test_literal_pool_bound() {
    let mut db = AnalysisDb::new();

    // 0x6000: MOV.L @(0,PC), R3 → 0xD300
    // 리터럴풀 값 = 256
    insert_instruction_with_pool(&mut db, 0x6000, 0xD300, 256);
    // 0x6002: NOP (루프 시작)
    insert_instruction(&mut db, 0x6002, 0x0009);
    // 0x6004: CMP/HI R3, R4 → 0x3nm6 where n=4, m=3 → 0x3436
    insert_instruction(&mut db, 0x6004, 0x3436);
    // 0x6006: BF 0x6002
    insert_instruction(&mut db, 0x6006, 0x8BFC);

    db.add_xref(XRef {
        from: 0x6006,
        to: 0x6002,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].estimated_bound, Some(256));
    assert_eq!(loops[0].bound_constant, Some(256));
}

/// 바운드를 추정할 수 없는 루프 — estimated_bound가 None.
#[test]
fn test_no_bound_estimation() {
    let mut db = AnalysisDb::new();

    // 루프 본문에 CMP/DT 없이 백엣지만 존재
    // 0x7000: ADD R1, R2 → 0x321C (ADD Rm,Rn: 0x3nmC where n=2, m=1)
    insert_instruction(&mut db, 0x7000, 0x321C);
    // 0x7002: BF 0x7000
    insert_instruction(&mut db, 0x7002, 0x8BFD);

    db.add_xref(XRef {
        from: 0x7002,
        to: 0x7000,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].estimated_bound, None);
    assert_eq!(loops[0].bound_constant, None);
}

/// 무조건 분기(BRA)로도 백엣지가 감지된다.
#[test]
fn test_unconditional_backedge() {
    let mut db = AnalysisDb::new();

    // 0x8000: NOP
    insert_instruction(&mut db, 0x8000, 0x0009);
    // 0x8004: BRA (무조건 분기로 0x8000으로 되돌아감)
    insert_instruction(&mut db, 0x8004, 0xAFFD);

    db.add_xref(XRef {
        from: 0x8004,
        to: 0x8000,
        kind: XRefKind::Branch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].header, 0x8000);
    assert_eq!(loops[0].backedge_from, 0x8004);
}

/// Call xref는 루프로 감지하지 않는다.
#[test]
fn test_call_not_detected_as_loop() {
    let mut db = AnalysisDb::new();

    insert_instruction(&mut db, 0x9000, 0x0009);
    insert_instruction(&mut db, 0x9004, 0x0009);

    // 재귀 호출처럼 from >= to인 Call xref
    db.add_xref(XRef {
        from: 0x9004,
        to: 0x9000,
        kind: XRefKind::Call,
    });

    let loops = detect_loops(&db);
    assert!(loops.is_empty(), "Call xref는 루프로 감지하지 않음");
}

/// 중복 (header, backedge_from) 쌍은 하나만 남긴다.
#[test]
fn test_dedup_same_backedge() {
    let mut db = AnalysisDb::new();

    insert_instruction(&mut db, 0xA000, 0x0009);
    insert_instruction(&mut db, 0xA004, 0x8BFC);

    // 동일한 백엣지를 2번 추가
    db.add_xref(XRef {
        from: 0xA004,
        to: 0xA000,
        kind: XRefKind::ConditionalBranch,
    });
    db.add_xref(XRef {
        from: 0xA004,
        to: 0xA000,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1, "동일 (header, backedge_from)은 중복 제거");
}

/// self-loop (from == to) 도 백엣지로 감지한다.
#[test]
fn test_self_loop() {
    let mut db = AnalysisDb::new();

    // 0xB000: 자기 자신으로 분기
    insert_instruction(&mut db, 0xB000, 0x8BFD);

    db.add_xref(XRef {
        from: 0xB000,
        to: 0xB000,
        kind: XRefKind::ConditionalBranch,
    });

    let loops = detect_loops(&db);
    assert_eq!(loops.len(), 1);
    assert_eq!(loops[0].header, 0xB000);
    assert_eq!(loops[0].backedge_from, 0xB000);
}
