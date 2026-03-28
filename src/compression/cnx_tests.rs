use super::*;

#[test]
fn test_cnx_roundtrip() {
    let original = b"Hello, World! This is a test of CNX compression. \
                     Repeating patterns help: ABABABABABABABABABABABABABABABABAB";
    let compressed = compress(original, b"bin");
    assert!(is_cnx(&compressed));

    let header = parse_header(&compressed).unwrap();
    assert_eq!(header.decompressed_size, original.len() as u32);
    assert_eq!(header.subtype, *b"bin");

    let decompressed = decompress(&compressed).unwrap();
    assert_eq!(&decompressed, original);
}

#[test]
fn test_is_cnx() {
    assert!(!is_cnx(b""));
    assert!(!is_cnx(b"NOT CNX"));
    let valid = compress(b"test data", b"tst");
    assert!(is_cnx(&valid));
}

// ── 다양한 입력 라운드트립 ──────────────────────────────

/// 공통 라운드트립 검증 헬퍼.
fn assert_cnx_roundtrip(data: &[u8], label: &str) {
    let compressed = compress(data, b"bin");
    assert!(is_cnx(&compressed), "{}: CNX 매직 확인 실패", label);
    let header = parse_header(&compressed).unwrap();
    assert_eq!(
        header.decompressed_size,
        data.len() as u32,
        "{}: 헤더 크기 불일치",
        label
    );
    let decompressed = decompress(&compressed).unwrap();
    assert_eq!(
        decompressed.as_slice(),
        data,
        "{}: 라운드트립 데이터 불일치",
        label
    );
}

#[test]
fn test_cnx_roundtrip_empty() {
    assert_cnx_roundtrip(b"", "empty");
}

#[test]
fn test_cnx_roundtrip_single_byte() {
    assert_cnx_roundtrip(b"\x42", "single byte");
}

#[test]
fn test_cnx_roundtrip_all_zeros() {
    // 고압축률 입력: 4096바이트 전부 0
    let data = vec![0u8; 4096];
    assert_cnx_roundtrip(&data, "all zeros 4K");
}

#[test]
fn test_cnx_roundtrip_pseudo_random() {
    // 비압축성 데이터: 의사 난수 (xorshift32)
    let mut rng: u32 = 0xDEAD_BEEF;
    let mut data = Vec::with_capacity(1024);
    for _ in 0..1024 {
        rng ^= rng << 13;
        rng ^= rng >> 17;
        rng ^= rng << 5;
        data.push(rng as u8);
    }
    assert_cnx_roundtrip(&data, "pseudo random 1K");
}

#[test]
fn test_cnx_roundtrip_below_min_match() {
    // MIN_MATCH_LEN(4) 미만의 짧은 반복 — 매치 불가, 리터럴 전용
    let data = b"ABCABCABC";
    assert_cnx_roundtrip(data, "below min match length");
}

#[test]
fn test_cnx_roundtrip_exactly_min_match() {
    // 정확히 MIN_MATCH_LEN(4) 길이 반복
    let data = b"ABCDABCDABCD";
    assert_cnx_roundtrip(data, "exactly min match");
}

#[test]
fn test_cnx_roundtrip_two_bytes() {
    assert_cnx_roundtrip(b"\xFF\x00", "two bytes");
}

#[test]
fn test_cnx_roundtrip_all_ff() {
    let data = vec![0xFFu8; 2048];
    assert_cnx_roundtrip(&data, "all 0xFF 2K");
}

#[test]
fn test_cnx_roundtrip_ascending() {
    // 0x00..0xFF 반복 — 약간의 패턴
    let data: Vec<u8> = (0..=255u8).cycle().take(1024).collect();
    assert_cnx_roundtrip(&data, "ascending pattern 1K");
}

#[test]
fn test_cnx_roundtrip_long_match() {
    // 매우 긴 반복 패턴 (MAX_MATCH_LEN=35 이상)
    let mut data = Vec::new();
    data.extend_from_slice(b"PATTERN!");
    for _ in 0..100 {
        data.extend_from_slice(b"PATTERN!");
    }
    assert_cnx_roundtrip(&data, "long repeated pattern");
}
