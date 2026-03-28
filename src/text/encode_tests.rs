use super::*;
use std::collections::HashMap;

fn test_mapping() -> GlyphMapping {
    let mut char_to_index = HashMap::new();
    let mut index_to_char = HashMap::new();

    // 테스트용 한글 매핑
    char_to_index.insert('가', 0);
    char_to_index.insert('나', 1);
    char_to_index.insert('다', 2);
    char_to_index.insert(' ', 0x013C);
    char_to_index.insert('…', 0x8000);
    char_to_index.insert('!', 298);

    index_to_char.insert(0, '가');
    index_to_char.insert(1, '나');
    index_to_char.insert(2, '다');

    GlyphMapping { char_to_index, index_to_char }
}

#[test]
fn test_encode_simple() {
    let mapping = test_mapping();
    let result = encode_ko("가나다", &mapping).unwrap();
    assert_eq!(result.len(), 6); // 3 chars × 2 bytes
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 1);
    assert_eq!(u16::from_le_bytes([result[4], result[5]]), 2);
}

#[test]
fn test_encode_space() {
    let mapping = test_mapping();
    let result = encode_ko("가 나", &mapping).unwrap();
    assert_eq!(result.len(), 6);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x013C);
}

#[test]
fn test_encode_ctrl() {
    let mapping = test_mapping();
    let result = encode_ko("{ctrl:F00B:0005}가", &mapping).unwrap();
    assert_eq!(result.len(), 6);
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0xF00B);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x0005);
    assert_eq!(u16::from_le_bytes([result[4], result[5]]), 0);
}

#[test]
fn test_encode_special() {
    let mapping = test_mapping();
    let result = encode_ko("가…", &mapping).unwrap();
    assert_eq!(result.len(), 4);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x8000);
}

#[test]
fn test_encode_unknown_char() {
    let mapping = test_mapping();
    let result = encode_ko("가X", &mapping);
    assert!(result.is_err());
}

#[test]
fn test_encode_padded_shorter() {
    let mapping = test_mapping();
    let result = encode_padded("가", 6, &mapping, "TEST").unwrap();
    assert_eq!(result.len(), 6);
    // 가(2) + space_pad(2) + space_pad(2) = 6
    assert_eq!(u16::from_le_bytes([result[0], result[1]]), 0);
    assert_eq!(u16::from_le_bytes([result[2], result[3]]), 0x013C);
}

#[test]
fn test_encode_padded_too_long() {
    let mapping = test_mapping();
    let result = encode_padded("가나다", 4, &mapping, "TEST");
    assert!(result.is_err());
}
