use super::*;

#[test]
fn test_is_control_code() {
    assert!(is_control_code(0xF000));
    assert!(is_control_code(0xF00B));
    assert!(is_control_code(0xFFFF));
    assert!(!is_control_code(0x0000));
    assert!(!is_control_code(0x013C));
    assert!(!is_control_code(0xEFFF));
}

#[test]
fn test_known_param_counts() {
    assert_eq!(param_count(0xF000), 0);
    assert_eq!(param_count(0xF002), 0);
    assert_eq!(param_count(0xF00A), 1);
    assert_eq!(param_count(0xF00B), 1);
    assert_eq!(param_count(0xF352), 1); // 716회=1p (STORY_0301만 예외)
    assert_eq!(param_count(0xF0CB), 2);
    assert_eq!(param_count(0xF340), 3);
}

#[test]
fn test_ff_series_defaults_to_one() {
    // FF** 계열 미등록 코드는 1 param
    assert_eq!(param_count(0xFF38), 1);
    assert_eq!(param_count(0xFFD3), 1);
}

#[test]
fn test_unknown_f0_defaults_to_zero() {
    assert_eq!(param_count(0xF999), 0);
}
