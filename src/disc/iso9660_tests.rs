use super::*;

#[test]
fn test_both_endian_roundtrip() {
    let mut buf = [0u8; 8];
    write_both_u32(&mut buf, 0x12345678);
    assert_eq!(read_both_u32(&buf), 0x12345678);
    assert_eq!(u32::from_be_bytes([buf[4], buf[5], buf[6], buf[7]]), 0x12345678);
}

#[test]
fn test_builder_roundtrip() {
    let mut builder = Iso9660Builder::new();
    builder.set_volume_id("TEST");
    builder.add_file("HELLO.TXT", b"Hello, World!".to_vec());
    builder.add_file("DATA.BIN", vec![0xAA; 4096]);

    let built = builder.build();
    assert!(!built.data.is_empty());
    assert!(built.sector_count >= 21 + 3); // 16 system + PVD + VDST + PT*2 + rootdir + files

    // 빌드 결과를 파싱할 수 있는지 검증
    let disc = DiscImage::from_bytes(built.data).unwrap();
    let iso = Iso9660::parse(&disc).unwrap();
    assert_eq!(iso.pvd.volume_id, "TEST");

    let entries = iso.list_root(&disc).unwrap();
    let file_entries: Vec<_> = entries.iter().filter(|e| e.name != "." && e.name != "..").collect();
    assert_eq!(file_entries.len(), 2);
    assert_eq!(file_entries[0].name, "HELLO.TXT");
    assert_eq!(file_entries[0].size, 13);

    // 파일 내용 추출 검증
    let hello_data = iso.extract_file(&disc, file_entries[0]).unwrap();
    assert_eq!(&hello_data, b"Hello, World!");
}
