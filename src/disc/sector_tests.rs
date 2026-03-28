use super::*;

#[test]
fn test_auto_detect_raw_sector() {
    // 2352B raw sector with sync pattern
    let mut data = vec![0u8; RAW_SECTOR_SIZE];
    data[..SYNC_SIZE].copy_from_slice(&SYNC_PATTERN);
    data[SYNC_SIZE + 3] = 0x01; // Mode 1
    let disc = DiscImage::from_bytes(data).unwrap();
    assert!(disc.is_raw());
    assert_eq!(disc.sector_count(), 1);
}

#[test]
fn test_auto_detect_cooked_sector() {
    let data = vec![0u8; COOKED_SECTOR_SIZE * 2];
    let disc = DiscImage::from_bytes(data).unwrap();
    assert!(!disc.is_raw());
    assert_eq!(disc.sector_count(), 2);
}

#[test]
fn test_bcd_to_dec() {
    assert_eq!(bcd_to_dec(0x12), 12);
    assert_eq!(bcd_to_dec(0x59), 59);
    assert_eq!(bcd_to_dec(0x00), 0);
}

#[test]
fn test_read_user_data_cooked() {
    let mut data = vec![0u8; COOKED_SECTOR_SIZE * 2];
    data[0] = 0x42;
    data[COOKED_SECTOR_SIZE] = 0x43;
    let disc = DiscImage::from_bytes(data).unwrap();
    let ud0 = disc.read_user_data(0).unwrap();
    assert_eq!(ud0[0], 0x42);
    let ud1 = disc.read_user_data(1).unwrap();
    assert_eq!(ud1[0], 0x43);
}
