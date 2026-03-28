use super::*;
use crate::disc_util::{sectors_for_size, patch_directory_entry};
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

// ── patch_directory_entry 테스트 ─────────────────────────

/// 미니 ISO 디렉토리 레코드를 생성하는 헬퍼.
/// ISO 9660 디렉토리 레코드 구조:
///   [0]     record_len (u8)
///   [1]     extended_attr_len (u8)
///   [2..10] LBA (both-endian u32: LE + BE)
///   [10..18] size (both-endian u32: LE + BE)
///   [18..25] recording date (7 bytes)
///   [25]    file flags
///   [26]    file unit size
///   [27]    interleave gap
///   [28..32] volume sequence (both-endian u16: LE + BE)
///   [32]    name_len (u8)
///   [33..]  name bytes
fn make_dir_record(filename: &str, lba: u32, size: u32) -> Vec<u8> {
    let name_bytes = filename.as_bytes();
    let name_len = name_bytes.len();
    // 레코드 길이: 고정 33바이트 + 파일명 (홀수면 패딩 1바이트)
    let record_len = 33 + name_len + (if name_len.is_multiple_of(2) { 1 } else { 0 });
    let mut rec = vec![0u8; record_len];

    rec[0] = record_len as u8;
    // LBA (both-endian)
    rec[2..6].copy_from_slice(&lba.to_le_bytes());
    rec[6..10].copy_from_slice(&lba.to_be_bytes());
    // size (both-endian)
    rec[10..14].copy_from_slice(&size.to_le_bytes());
    rec[14..18].copy_from_slice(&size.to_be_bytes());
    // name_len
    rec[32] = name_len as u8;
    // name
    rec[33..33 + name_len].copy_from_slice(name_bytes);

    rec
}

#[test]
fn test_patch_directory_entry_size_updates_both_endian() {
    let mut dir = make_dir_record("HIRA.CNX;1", 100, 5000);
    let new_size = 6789u32;

    patch_directory_entry(&mut dir, "HIRA.CNX", new_size, None).unwrap();

    // LE size
    let le_size = u32::from_le_bytes(dir[10..14].try_into().unwrap());
    assert_eq!(le_size, new_size);
    // BE size
    let be_size = u32::from_be_bytes(dir[14..18].try_into().unwrap());
    assert_eq!(be_size, new_size);
    // LBA 는 변경되지 않아야 함
    let le_lba = u32::from_le_bytes(dir[2..6].try_into().unwrap());
    assert_eq!(le_lba, 100);
}

#[test]
fn test_patch_directory_entry_not_found() {
    let mut dir = make_dir_record("OTHER.CNX;1", 100, 5000);
    let result = patch_directory_entry(&mut dir, "HIRA.CNX", 6789, None);
    assert!(result.is_err());
}

#[test]
fn test_patch_directory_entry_lba_and_size() {
    let mut dir = make_dir_record("KATA.CNX;1", 200, 3000);
    let new_lba = 500u32;
    let new_size = 4000u32;

    patch_directory_entry(&mut dir, "KATA.CNX", new_size, Some(new_lba)).unwrap();

    // LBA (both-endian)
    let le_lba = u32::from_le_bytes(dir[2..6].try_into().unwrap());
    let be_lba = u32::from_be_bytes(dir[6..10].try_into().unwrap());
    assert_eq!(le_lba, new_lba);
    assert_eq!(be_lba, new_lba);
    // size (both-endian)
    let le_size = u32::from_le_bytes(dir[10..14].try_into().unwrap());
    let be_size = u32::from_be_bytes(dir[14..18].try_into().unwrap());
    assert_eq!(le_size, new_size);
    assert_eq!(be_size, new_size);
}

#[test]
fn test_patch_directory_entry_lba_and_size_not_found() {
    let mut dir = make_dir_record("HIRA.CNX;1", 100, 5000);
    let result = patch_directory_entry(&mut dir, "MISSING.CNX", 4000, Some(500));
    assert!(result.is_err());
}

#[test]
fn test_patch_directory_entry_case_insensitive() {
    // 파일명 소문자로 넘겨도 매치되어야 함 (내부에서 to_uppercase)
    let mut dir = make_dir_record("KANJI.CNX;1", 300, 7000);
    patch_directory_entry(&mut dir, "kanji.cnx", 8000, None).unwrap();
    let le_size = u32::from_le_bytes(dir[10..14].try_into().unwrap());
    assert_eq!(le_size, 8000);
}

#[test]
fn test_patch_directory_multi_records() {
    // 여러 레코드가 연결된 디렉토리 데이터
    let rec1 = make_dir_record("HIRA.CNX;1", 100, 5000);
    let rec2 = make_dir_record("KATA.CNX;1", 200, 6000);
    let rec3 = make_dir_record("KANJI.CNX;1", 300, 7000);
    let mut dir: Vec<u8> = Vec::new();
    dir.extend_from_slice(&rec1);
    dir.extend_from_slice(&rec2);
    dir.extend_from_slice(&rec3);

    // 두 번째 레코드만 패치
    patch_directory_entry(&mut dir, "KATA.CNX", 9999, None).unwrap();

    // rec1 (HIRA) 사이즈 불변
    let hira_size = u32::from_le_bytes(dir[10..14].try_into().unwrap());
    assert_eq!(hira_size, 5000);

    // rec2 (KATA) 사이즈 갱신
    let kata_off = rec1.len();
    let kata_size = u32::from_le_bytes(dir[kata_off + 10..kata_off + 14].try_into().unwrap());
    assert_eq!(kata_size, 9999);

    // rec3 (KANJI) 사이즈 불변
    let kanji_off = rec1.len() + rec2.len();
    let kanji_size = u32::from_le_bytes(dir[kanji_off + 10..kanji_off + 14].try_into().unwrap());
    assert_eq!(kanji_size, 7000);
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

    // 2. KANJI ext 첫 엔트리 (index 332): bank=2, X=0, Y=256 (row 8)
    let off332 = RELOCATED_ROUTING_OFFSET + 332 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off332], bin[off332 + 1]]), 2); // bank
    assert_eq!(u16::from_le_bytes([bin[off332 + 2], bin[off332 + 3]]), 0); // X
    assert_eq!(u16::from_le_bytes([bin[off332 + 4], bin[off332 + 5]]), 256); // Y

    // 3. KANJI ext 마지막 엔트리 (index 459): bank=2, X=480, Y=480
    let off459 = RELOCATED_ROUTING_OFFSET + 459 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off459], bin[off459 + 1]]), 2);
    assert_eq!(u16::from_le_bytes([bin[off459 + 2], bin[off459 + 3]]), 15 * 32);
    assert_eq!(u16::from_le_bytes([bin[off459 + 4], bin[off459 + 5]]), 15 * 32);

    // 4. HIRA ext 첫 엔트리 (index 460): bank=0, X=0, Y=160 (row 5)
    let off460 = RELOCATED_ROUTING_OFFSET + 460 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off460], bin[off460 + 1]]), 0); // bank
    assert_eq!(u16::from_le_bytes([bin[off460 + 2], bin[off460 + 3]]), 0); // X
    assert_eq!(u16::from_le_bytes([bin[off460 + 4], bin[off460 + 5]]), 160); // Y

    // 5. HIRA ext 마지막 엔트리 (index 507): bank=0, X=480, Y=224
    let off507 = RELOCATED_ROUTING_OFFSET + 507 * ROUTING_ENTRY_SIZE;
    assert_eq!(u16::from_le_bytes([bin[off507], bin[off507 + 1]]), 0);
    assert_eq!(u16::from_le_bytes([bin[off507 + 2], bin[off507 + 3]]), 15 * 32);
    assert_eq!(u16::from_le_bytes([bin[off507 + 4], bin[off507 + 5]]), 7 * 32);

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
        ROUTING_ORIGINAL_COUNT + crate::font::KANJI_EXT_SLOTS + crate::font::HIRA_EXT_SLOTS);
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
