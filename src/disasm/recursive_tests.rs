use super::*;

#[test]
fn test_is_plausible_code_addr() {
    assert!(is_plausible_code_addr(0x0C000000));
    assert!(is_plausible_code_addr(0x0C100000));
    assert!(!is_plausible_code_addr(0x0D000000));
    assert!(!is_plausible_code_addr(0x0C000001)); // 홀수
    // P1 미러 (0x8C000000)
    assert!(is_plausible_code_addr(0x8C000000));
}
