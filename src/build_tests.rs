use super::*;
use crate::disc_util::sectors_for_size;
use crate::routing::{
    ROUTING_TABLE_OFFSET, ROUTING_ORIGINAL_COUNT,
    OLD_DATA_BLOCK_OFFSET, NEW_DATA_BLOCK_OFFSET,
};

#[test]
fn test_sectors_for_size() {
    assert_eq!(sectors_for_size(0), 0);
    assert_eq!(sectors_for_size(1), 1);
    assert_eq!(sectors_for_size(2048), 1);
    assert_eq!(sectors_for_size(2049), 2);
}

// ── write_routing_table 테스트 ──────────────────────────

#[test]
fn test_write_routing_table() {
    // RELOCATED_ROUTING_OFFSET + 확장 테이블 + 데이터 블록보다 여유 있게 버퍼 생성
    let buf_size = NEW_DATA_BLOCK_OFFSET + DATA_BLOCK_SIZE + 0x1000;
    let mut bin = vec![0u8; buf_size];

    // 원본 데이터 블록 생성 (24 bytes at OLD_DATA_BLOCK_OFFSET)
    let routing_ram = crate::patch::sh4::file_to_ram(ROUTING_TABLE_OFFSET);
    bin[OLD_DATA_BLOCK_OFFSET..OLD_DATA_BLOCK_OFFSET + 4]
        .copy_from_slice(&routing_ram.to_le_bytes());
    // bank_base = 27
    bin[OLD_DATA_BLOCK_OFFSET + 4..OLD_DATA_BLOCK_OFFSET + 8]
        .copy_from_slice(&27u32.to_le_bytes());
    // cell = 32×32
    bin[OLD_DATA_BLOCK_OFFSET + 8..OLD_DATA_BLOCK_OFFSET + 12]
        .copy_from_slice(&32u32.to_le_bytes());
    bin[OLD_DATA_BLOCK_OFFSET + 12..OLD_DATA_BLOCK_OFFSET + 16]
        .copy_from_slice(&32u32.to_le_bytes());
    // 나머지 8 bytes: sentinel
    for i in 16..DATA_BLOCK_SIZE {
        bin[OLD_DATA_BLOCK_OFFSET + i] = 0xAB;
    }

    // 원본 라우팅 엔트리 일부 설정 (검증용)
    let original_marker = [0xDE, 0xAD, 0xBE, 0xEF, 0xCA, 0xFE];
    bin[ROUTING_TABLE_OFFSET..ROUTING_TABLE_OFFSET + 6].copy_from_slice(&original_marker);

    write_routing_table(&mut bin).unwrap();

    // 1. 원본 엔트리가 재배치 위치에 복사되었는지 확인
    assert_eq!(&bin[RELOCATED_ROUTING_OFFSET..RELOCATED_ROUTING_OFFSET + 6], &original_marker);

    // 2. HIRA ext 첫 엔트리 (index 332): bank=0, X=0, Y=160 (row 5)
    let off332 = RELOCATED_ROUTING_OFFSET + 332 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off332], bin[off332 + 1]]), 0); // bank
    assert_eq!(u16::from_le_bytes([bin[off332 + 2], bin[off332 + 3]]), 0); // X
    assert_eq!(u16::from_le_bytes([bin[off332 + 4], bin[off332 + 5]]), 160); // Y

    // 3. HIRA ext 마지막 엔트리 (index 379): bank=0, X=480, Y=224
    let off379 = RELOCATED_ROUTING_OFFSET + 379 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off379], bin[off379 + 1]]), 0);
    assert_eq!(u16::from_le_bytes([bin[off379 + 2], bin[off379 + 3]]), 15 * 32);
    assert_eq!(u16::from_le_bytes([bin[off379 + 4], bin[off379 + 5]]), 7 * 32);

    // 4. KATA ext 첫 엔트리 (index 380): bank=1, X=0, Y=160 (row 5)
    let off380 = RELOCATED_ROUTING_OFFSET + 380 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off380], bin[off380 + 1]]), 1); // bank
    assert_eq!(u16::from_le_bytes([bin[off380 + 2], bin[off380 + 3]]), 0); // X
    assert_eq!(u16::from_le_bytes([bin[off380 + 4], bin[off380 + 5]]), 160); // Y

    // 5. NUMBER ext 첫 엔트리 (index 428): bank=3, physical slot 44
    let off428 = RELOCATED_ROUTING_OFFSET + 428 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off428], bin[off428 + 1]]), 3);
    assert_eq!(u16::from_le_bytes([bin[off428 + 2], bin[off428 + 3]]), 4 * 32);
    assert_eq!(u16::from_le_bytes([bin[off428 + 4], bin[off428 + 5]]), 5 * 32);

    // 6. 데이터 블록이 새 위치에 복사되고, 라우팅 포인터가 재배치 주소로 갱신됨
    let new_routing_ram = crate::patch::sh4::file_to_ram(RELOCATED_ROUTING_OFFSET);
    assert_eq!(
        u32::from_le_bytes(bin[NEW_DATA_BLOCK_OFFSET..NEW_DATA_BLOCK_OFFSET + 4].try_into().unwrap()),
        new_routing_ram
    );
    assert_eq!(
        u32::from_le_bytes(bin[NEW_DATA_BLOCK_OFFSET + 4..NEW_DATA_BLOCK_OFFSET + 8].try_into().unwrap()),
        27
    );
    for i in 16..DATA_BLOCK_SIZE {
        assert_eq!(bin[NEW_DATA_BLOCK_OFFSET + i], 0xAB,
            "데이터 블록 복사 오류 at byte {}", i);
    }
}

#[test]
fn test_routing_constants_consistency() {
    assert_eq!(ROUTING_EXTENDED_COUNT,
        crate::font::ROUTED_GLYPH_COUNT);
    // 원본 데이터 블록 = 원본 라우팅 테이블(332개) 직후
    assert_eq!(OLD_DATA_BLOCK_OFFSET,
        ROUTING_TABLE_OFFSET + ROUTING_ORIGINAL_COUNT * ROUTING_ENTRY_SIZE);
    // 재배치된 데이터 블록 = 재배치된 라우팅 테이블(508개) 직후
    assert_eq!(NEW_DATA_BLOCK_OFFSET,
        RELOCATED_ROUTING_OFFSET + ROUTING_EXTENDED_COUNT * ROUTING_ENTRY_SIZE);
    // 스토리 시작 = 원본 데이터 블록 직후 (원래 위치 재사용)
    assert_eq!(STORY_START, OLD_DATA_BLOCK_OFFSET + DATA_BLOCK_SIZE);
    // STORY_REGION_SIZE > 0 ↔ STORY_START < MASTER_TABLE_OFFSET
    const { assert!(STORY_REGION_SIZE > 0) };
}
