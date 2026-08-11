use super::*;

/// 유효한 Mode 1 섹터를 생성하고 EDC/ECC를 계산하는 헬퍼.
fn create_valid_mode1_sector() -> Vec<u8> {
    let tables = EdcEccTables::new();
    let mut sector = vec![0u8; 2352];
    sector[..12].copy_from_slice(&crate::disc::sector::SYNC_PATTERN);
    sector[0x0C..0x0F].copy_from_slice(&[0x00, 0x02, 0x00]); // FAD 150
    sector[0x0F] = 0x01; // Mode 1
    // user data에 테스트 패턴 쓰기
    for i in 0..2048 {
        sector[16 + i] = (i & 0xFF) as u8;
    }
    tables.regenerate_sector(&mut sector).unwrap();
    sector
}

#[test]
fn test_mode1_ecc_rejects_header_zeroed_convention() {
    let tables = EdcEccTables::new();
    let mut sector = create_valid_mode1_sector();
    let address_and_mode = sector[0x0C..0x10].to_vec();

    // Reproduce the old, non-standard convention: calculate P/Q after
    // zeroing the Mode 1 address and mode bytes, then restore the header.
    sector[0x0C..0x10].fill(0);
    let mut p_parity = [0u8; 172];
    tables.ecc_compute_block(
        &sector[0x0C..0x0C + 86 * 24],
        86,
        24,
        2,
        86,
        &mut p_parity,
    );
    sector[0x81C..0x81C + 172].copy_from_slice(&p_parity);

    let mut q_parity = [0u8; 104];
    tables.ecc_compute_block(
        &sector[0x0C..0x0C + 52 * 43],
        52,
        43,
        86,
        88,
        &mut q_parity,
    );
    sector[0x8C8..0x8C8 + 104].copy_from_slice(&q_parity);
    sector[0x0C..0x10].copy_from_slice(&address_and_mode);

    assert!(
        !tables.verify_sector_ecc(&sector),
        "Mode 1 헤더를 제외해 계산한 ECC를 거부해야 함"
    );
}

#[test]
fn test_edc_roundtrip() {
    let sector = create_valid_mode1_sector();
    let tables = EdcEccTables::new();
    assert!(tables.verify_sector_edc(&sector));
    assert!(tables.verify_sector_ecc(&sector));
}

#[test]
fn test_edc_ecc_modified_user_data() {
    // 유저 데이터 변경 후 재생성 → 유효한 섹터
    let tables = EdcEccTables::new();
    let mut sector = create_valid_mode1_sector();
    // user data 수정
    sector[16] = 0xFF;
    sector[17] = 0xAB;
    sector[2063] = 0x42; // 마지막 user data 바이트
    // EDC/ECC 재생성
    tables.regenerate_sector(&mut sector).unwrap();
    // 검증
    assert!(tables.verify_sector_edc(&sector), "수정 후 EDC 검증 실패");
    assert!(tables.verify_sector_ecc(&sector), "수정 후 ECC 검증 실패");
}

#[test]
fn test_edc_ecc_rejects_non_mode1() {
    // Mode 2 섹터 → 에러 반환
    let mut sector = vec![0u8; 2352];
    sector[..12].copy_from_slice(&crate::disc::sector::SYNC_PATTERN);
    sector[0x0F] = 0x02; // Mode 2
    let tables = EdcEccTables::new();
    assert!(tables.regenerate_sector(&mut sector).is_err());
}

#[test]
fn test_edc_ecc_rejects_short_sector() {
    // 2352 미만 섹터 → 에러 반환
    let tables = EdcEccTables::new();
    let mut short = vec![0u8; 2000];
    short[..12].copy_from_slice(&crate::disc::sector::SYNC_PATTERN);
    short[0x0F] = 0x01;
    assert!(tables.regenerate_sector(&mut short).is_err());
}

#[test]
fn test_edc_ecc_verify_detects_corruption() {
    // 유효 섹터 → 1바이트 변경 → EDC 검증 실패
    let tables = EdcEccTables::new();
    let mut sector = create_valid_mode1_sector();
    assert!(tables.verify_sector_edc(&sector));
    // user data 1바이트 변경 (재생성 없이)
    sector[100] ^= 0xFF;
    assert!(!tables.verify_sector_edc(&sector), "변조 감지 실패");
}

#[test]
fn test_edc_ecc_regenerate_all_sectors() {
    // 여러 섹터 한 번에 재생성
    let tables = EdcEccTables::new();
    let mut data = vec![0u8; 2352 * 3];
    // 3개 섹터 설정
    for i in 0..3 {
        let base = i * 2352;
        data[base..base + 12].copy_from_slice(&crate::disc::sector::SYNC_PATTERN);
        data[base + 0x0F] = 0x01;
        data[base + 16] = (i + 1) as u8; // 각 섹터 구분 가능하도록
    }
    let count = tables.regenerate_all_sectors(&mut data, 3).unwrap();
    assert_eq!(count, 3, "3개 섹터 모두 재생성되어야 함");
    // 각 섹터 검증
    for i in 0..3 {
        let base = i * 2352;
        assert!(tables.verify_sector_edc(&data[base..base + 2352]),
            "섹터 {} EDC 검증 실패", i);
    }
}
