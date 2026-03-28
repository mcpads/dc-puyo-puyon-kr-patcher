use super::*;

#[test]
fn test_parse_dc_header() {
    let mut data = vec![0x20u8; 256]; // space-filled
    data[0x00..0x10].copy_from_slice(b"SEGA SEGAKATANA ");
    data[0x10..0x20].copy_from_slice(b"SEGA ENTERPRISES");
    data[0x40..0x4A].copy_from_slice(b"HDR-0014  ");
    data[0x4A..0x50].copy_from_slice(b"V1.005");
    data[0x60..0x70].copy_from_slice(b"1ST_READ.BIN    ");

    let header = DreamcastHeader::parse(&data).unwrap();
    assert!(header.is_valid());
    assert_eq!(header.product_number, "HDR-0014");
    assert_eq!(header.version, "V1.005");
    assert_eq!(header.boot_filename, "1ST_READ.BIN");
}
