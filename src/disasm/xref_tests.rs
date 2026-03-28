use super::*;

#[test]
fn test_sjis_detection() {
    assert!(is_sjis_lead_byte(0x82)); // 히라가나 블록
    assert!(is_sjis_lead_byte(0xE0)); // 한자 블록
    assert!(!is_sjis_lead_byte(0x41)); // ASCII 'A'
    assert!(is_sjis_trail_byte(0x40));
    assert!(!is_sjis_trail_byte(0x3F));
}
