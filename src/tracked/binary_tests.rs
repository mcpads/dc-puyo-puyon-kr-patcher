use super::*;

#[test]
fn test_read_write() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 16]);
    tb.write_u32_le(0, 0x12345678, "header");
    assert_eq!(tb.read_u32_le(0), Some(0x12345678));
    assert_eq!(tb.read_u16_le(0), Some(0x5678));
}

#[test]
fn test_expect_bytes() {
    let tb = TrackedBinary::new("test", vec![0x41, 0x42, 0x43, 0x44]);
    assert!(tb.expect_bytes(0, b"AB").is_ok());
    assert!(tb.expect_bytes(0, b"XX").is_err());
}

#[test]
fn test_collision_check() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 16]);
    tb.write(0, &[1, 2, 3, 4], "first");
    tb.write(2, &[5, 6, 7, 8], "second");
    assert!(tb.check().is_err());
}

#[test]
fn test_no_collision() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 16]);
    tb.write(0, &[1, 2, 3, 4], "first");
    tb.write(4, &[5, 6, 7, 8], "second");
    assert!(tb.check().is_ok());
}

// ── 경계 검사 테스트 ──

#[test]
#[should_panic(expected = "exceeds buffer size")]
fn test_write_out_of_bounds_panics() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 10]);
    tb.write(8, &[1, 2, 3, 4], "overflow"); // 8+4 > 10
}

#[test]
#[should_panic(expected = "exceeds buffer size")]
fn test_write_u16_out_of_bounds_panics() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 5]);
    tb.write_u16_le(4, 0x1234, "overflow"); // 4+2 > 5
}

#[test]
#[should_panic(expected = "exceeds buffer size")]
fn test_write_u32_out_of_bounds_panics() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 6]);
    tb.write_u32_le(4, 0x12345678, "overflow"); // 4+4 > 6
}

#[test]
#[should_panic(expected = "exceeds buffer size")]
fn test_fill_out_of_bounds_panics() {
    let mut tb = TrackedBinary::new("test", vec![0u8; 10]);
    tb.fill(5, 10, 0xFF, "overflow"); // 5+10 > 10
}

#[test]
fn test_write_at_exact_boundary() {
    // 정확히 끝에 맞는 쓰기 → 정상
    let mut tb = TrackedBinary::new("test", vec![0u8; 10]);
    tb.write(8, &[0xAA, 0xBB], "tail"); // 8+2 == 10
    assert_eq!(tb.read(8, 2), Some(&[0xAAu8, 0xBB][..]));
}

#[test]
fn test_read_out_of_bounds_returns_none() {
    let tb = TrackedBinary::new("test", vec![0u8; 4]);
    assert_eq!(tb.read(3, 2), None); // 3+2 > 4
    assert_eq!(tb.read_u16_le(3), None);
    assert_eq!(tb.read_u32_le(1), None);
}

#[test]
fn test_expect_free_detects_nonzero() {
    let tb = TrackedBinary::new("test", vec![0, 0, 1, 0]);
    assert!(tb.expect_free(0, 2).is_ok());
    assert!(tb.expect_free(0, 3).is_err(), "비영 바이트 감지 실패");
}
