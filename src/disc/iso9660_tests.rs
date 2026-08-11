use super::*;

/// 디렉토리 바이트 데이터를 파싱하여 (name, lba, size) 엔트리 목록 반환.
/// `list_directory`와 동일한 로직이지만 DiscImage 없이 동작.
fn parse_dir_entries(dir_data: &[u8]) -> Vec<(String, u32, u32)> {
    let mut entries = Vec::new();
    let mut offset = 0usize;

    while offset < dir_data.len() {
        let record_len = dir_data[offset] as usize;
        if record_len == 0 {
            let next_sector = (offset / USER_DATA_SIZE + 1) * USER_DATA_SIZE;
            if next_sector >= dir_data.len() {
                break;
            }
            offset = next_sector;
            continue;
        }
        if offset + record_len > dir_data.len() {
            break;
        }

        let record = &dir_data[offset..offset + record_len];
        let lba = read_both_u32(&record[2..]);
        let size = read_both_u32(&record[10..]);
        let name_len = record[32] as usize;

        let name = if name_len == 1 && record[33] == 0x00 {
            ".".to_string()
        } else if name_len == 1 && record[33] == 0x01 {
            "..".to_string()
        } else {
            let raw = String::from_utf8_lossy(&record[33..33 + name_len]).to_string();
            raw.split(';').next().unwrap_or(&raw).to_string()
        };

        entries.push((name, lba, size));
        offset += record_len;
    }
    entries
}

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

// ---------------------------------------------------------------------------
// generate_root_directory 테스트
// ---------------------------------------------------------------------------

#[test]
fn test_generate_root_directory_basic() {
    // 파일 3개로 디렉토리 생성
    let files = vec![
        ("ALPHA.BIN".to_string(), 100u32, 2048u32),
        ("BETA.BIN".to_string(), 101, 4096),
        ("GAMMA.BIN".to_string(), 103, 512),
    ];
    let root_dir_lba = 20u32;
    let root_dir_size = 2048u32; // 1섹터

    let dir_data = generate_root_directory(&files, root_dir_lba, root_dir_size).unwrap();

    // 크기가 root_dir_size와 일치
    assert_eq!(dir_data.len(), root_dir_size as usize);

    // 파싱하여 엔트리 검증
    let entries = parse_dir_entries(&dir_data);
    assert!(entries.len() >= 5, "최소 5개 엔트리 (. + .. + 3파일)");

    // 첫 엔트리는 "."
    assert_eq!(entries[0].0, ".");
    assert_eq!(entries[0].1, root_dir_lba, ". LBA = root_dir_lba");
    assert_eq!(entries[0].2, root_dir_size, ". size = root_dir_size");

    // 두번째 엔트리는 ".."
    assert_eq!(entries[1].0, "..");
    assert_eq!(entries[1].1, root_dir_lba, ".. LBA = root_dir_lba (루트의 부모는 자기 자신)");

    // 파일 엔트리 LBA/size 검증
    let file_entries: Vec<_> = entries.iter().filter(|e| e.0 != "." && e.0 != "..").collect();
    assert_eq!(file_entries.len(), 3);

    assert_eq!(file_entries[0].0, "ALPHA.BIN");
    assert_eq!(file_entries[0].1, 100);
    assert_eq!(file_entries[0].2, 2048);

    assert_eq!(file_entries[1].0, "BETA.BIN");
    assert_eq!(file_entries[1].1, 101);
    assert_eq!(file_entries[1].2, 4096);

    assert_eq!(file_entries[2].0, "GAMMA.BIN");
    assert_eq!(file_entries[2].1, 103);
    assert_eq!(file_entries[2].2, 512);
}

#[test]
fn test_generate_root_directory_sector_boundary() {
    // 많은 파일을 넣어 섹터 경계를 넘는 케이스
    let mut files = Vec::new();
    for i in 0..50 {
        files.push((format!("FILE_{:03}.BIN", i), 100 + i as u32, 1024));
    }
    let root_dir_lba = 20;
    let root_dir_size = 4096; // 2섹터

    let dir_data = generate_root_directory(&files, root_dir_lba, root_dir_size).unwrap();
    assert_eq!(dir_data.len(), root_dir_size as usize);

    // 모든 레코드가 섹터 경계를 넘지 않는지 검증
    let mut offset = 0usize;
    while offset < dir_data.len() {
        let record_len = dir_data[offset] as usize;
        if record_len == 0 {
            // 0 패딩 → 다음 섹터로 점프
            let next_sector = (offset / USER_DATA_SIZE + 1) * USER_DATA_SIZE;
            if next_sector >= dir_data.len() {
                break;
            }
            offset = next_sector;
            continue;
        }

        let sector_start = (offset / USER_DATA_SIZE) * USER_DATA_SIZE;
        let sector_end = sector_start + USER_DATA_SIZE;
        assert!(
            offset + record_len <= sector_end,
            "레코드가 섹터 경계를 넘음: offset={}, record_len={}, sector_end={}",
            offset, record_len, sector_end
        );

        offset += record_len;
    }

    // 파싱 후 파일 수 검증
    let entries = parse_dir_entries(&dir_data);
    let file_entries: Vec<_> = entries.iter().filter(|e| e.0 != "." && e.0 != "..").collect();
    assert_eq!(file_entries.len(), 50);

    // 각 파일의 LBA/size 검증
    for i in 0..50 {
        assert_eq!(file_entries[i].0, format!("FILE_{:03}.BIN", i));
        assert_eq!(file_entries[i].1, 100 + i as u32);
        assert_eq!(file_entries[i].2, 1024);
    }
}

#[test]
fn test_generate_root_directory_overflow() {
    // 너무 많은 파일을 1섹터에 넣으면 에러 반환
    let mut files = Vec::new();
    for i in 0..100 {
        files.push((format!("VERY_LONG_FILENAME_{:04}.BIN", i), 100 + i as u32, 1024));
    }
    let root_dir_lba = 20;
    let root_dir_size = 2048; // 1섹터만 — 100개 파일은 넘침

    let result = generate_root_directory(&files, root_dir_lba, root_dir_size);
    assert!(result.is_err(), "크기 초과 시 에러를 반환해야 함");

    let err_msg = format!("{}", result.unwrap_err());
    assert!(
        err_msg.contains("크기 초과"),
        "에러 메시지에 '크기 초과' 포함: {}",
        err_msg
    );
}

#[test]
fn test_generate_root_directory_version_suffix() {
    // 파일명에 ;1 서픽스가 자동 추가되는지 검증
    let files = vec![
        ("TEST.BIN".to_string(), 50u32, 100u32),      // ;1 없음 → 자동 추가
        ("MANUAL.DAT;1".to_string(), 51, 200),          // ;1 있음 → 유지
    ];
    let root_dir_lba = 20;
    let root_dir_size = 2048;

    let dir_data = generate_root_directory(&files, root_dir_lba, root_dir_size).unwrap();

    // 파싱 시 parse_dir_entries가 ;1을 strip하므로 raw 바이트에서 확인
    let entries = parse_dir_entries(&dir_data);
    let file_entries: Vec<_> = entries.iter().filter(|e| e.0 != "." && e.0 != "..").collect();
    assert_eq!(file_entries.len(), 2);
    assert_eq!(file_entries[0].0, "TEST.BIN");
    assert_eq!(file_entries[1].0, "MANUAL.DAT");

    // raw 바이트에서 ;1 포함 확인 — . 과 .. 건너뛴 후 파일 레코드 탐색
    let mut offset = 0usize;
    let mut file_names_raw = Vec::new();
    while offset < dir_data.len() {
        let record_len = dir_data[offset] as usize;
        if record_len == 0 { break; }
        let name_len = dir_data[offset + 32] as usize;
        if name_len > 1 {
            let raw = String::from_utf8_lossy(&dir_data[offset + 33..offset + 33 + name_len]).to_string();
            file_names_raw.push(raw);
        }
        offset += record_len;
    }
    assert!(file_names_raw.iter().all(|n| n.contains(";1")), "모든 파일명에 ;1 포함: {:?}", file_names_raw);
}
