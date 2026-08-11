use super::*;
use crate::pvr::argb1555_to_rgba;

/// rgba_to_argb1555 → argb1555_to_rgba 라운드트립.
/// 5비트 양자화로 인해 하위 3비트는 손실되므로, 복원값이
/// 양자화 범위 내에 있는지 확인한다.
fn assert_roundtrip(r: u8, g: u8, b: u8, a: u8) {
    let packed = rgba_to_argb1555(r, g, b, a);
    let (r2, g2, b2, a2) = argb1555_to_rgba(packed);

    // 알파: 1비트 양자화 (>= 128 → 255, < 128 → 0)
    let expected_a = if a >= 128 { 255 } else { 0 };
    assert_eq!(a2, expected_a, "alpha mismatch: input={}, got={}", a, a2);

    // RGB: 5비트 양자화 — 입력의 상위 5비트만 유의미
    // 양자화된 5비트 값에서 8비트로 복원하면 (v5 << 3) | (v5 >> 2)
    // 원본과의 차이가 8 이하 (5비트 양자화 오차)
    let tolerance = 8u8;
    assert!(
        r.abs_diff(r2) <= tolerance,
        "red mismatch: input={}, got={}, diff={}", r, r2, r.abs_diff(r2)
    );
    assert!(
        g.abs_diff(g2) <= tolerance,
        "green mismatch: input={}, got={}, diff={}", g, g2, g.abs_diff(g2)
    );
    assert!(
        b.abs_diff(b2) <= tolerance,
        "blue mismatch: input={}, got={}, diff={}", b, b2, b.abs_diff(b2)
    );
}

/// 정확한 5비트 값 (상위 5비트만 사용) → 완벽 라운드트립 검증.
fn assert_exact_roundtrip(r: u8, g: u8, b: u8, a: u8) {
    let packed = rgba_to_argb1555(r, g, b, a);
    let (r2, g2, b2, a2) = argb1555_to_rgba(packed);

    let expected_a = if a >= 128 { 255 } else { 0 };
    assert_eq!(a2, expected_a);
    assert_eq!(r2, r, "red exact: input={}, got={}", r, r2);
    assert_eq!(g2, g, "green exact: input={}, got={}", g, g2);
    assert_eq!(b2, b, "blue exact: input={}, got={}", b, b2);
}

#[test]
fn test_roundtrip_pure_red() {
    assert_roundtrip(255, 0, 0, 255);
}

#[test]
fn test_roundtrip_pure_green() {
    assert_roundtrip(0, 255, 0, 255);
}

#[test]
fn test_roundtrip_pure_blue() {
    assert_roundtrip(0, 0, 255, 255);
}

#[test]
fn test_roundtrip_white() {
    // 흰색: 255는 5비트로 정확히 표현 가능 (11111 → 255)
    assert_exact_roundtrip(255, 255, 255, 255);
}

#[test]
fn test_roundtrip_black() {
    // 검정 불투명
    assert_exact_roundtrip(0, 0, 0, 255);
}

#[test]
fn test_roundtrip_transparent() {
    // 투명 검정
    assert_exact_roundtrip(0, 0, 0, 0);
}

#[test]
fn test_roundtrip_semi_transparent() {
    // a=127 → 투명, a=128 → 불투명 (1비트 알파 경계)
    let packed_below = rgba_to_argb1555(128, 64, 32, 127);
    let (_, _, _, a_below) = argb1555_to_rgba(packed_below);
    assert_eq!(a_below, 0, "a=127 should map to transparent");

    let packed_above = rgba_to_argb1555(128, 64, 32, 128);
    let (_, _, _, a_above) = argb1555_to_rgba(packed_above);
    assert_eq!(a_above, 255, "a=128 should map to opaque");
}

#[test]
fn test_roundtrip_quantized_values() {
    // 5비트 경계값: 8비트에서 정확히 표현되는 5비트 값
    // 0 → 0, 8 → 8, 255 → 255
    // (v5 << 3) | (v5 >> 2) 형태의 값만 정확히 복원됨
    for v5 in 0..32u8 {
        let v8 = (v5 << 3) | (v5 >> 2);
        assert_exact_roundtrip(v8, v8, v8, 255);
    }
}

#[test]
fn test_roundtrip_mid_grey() {
    assert_roundtrip(128, 128, 128, 200);
}

#[test]
fn test_number_ext_slots_are_unique_and_in_range() {
    let mut seen = std::collections::HashSet::new();
    for &slot in NUMBER_EXT_PHYSICAL_SLOTS.iter() {
        assert!(slot < 64, "NUMBER ext slot out of range: {}", slot);
        assert!(seen.insert(slot), "duplicate NUMBER ext slot: {}", slot);
    }
}

#[test]
fn test_number_ext_preserves_story_space_slot() {
    assert_eq!(NUMBER_BASE + NUMBER_SPACE_SLOT as u16, 0x013C);
    assert!(
        !NUMBER_EXT_PHYSICAL_SLOTS.contains(&NUMBER_SPACE_SLOT),
        "NUMBER slot 28 is the story space glyph and must stay blank"
    );
    assert!(
        NUMBER_SLOTS.iter().any(|&(slot, ch)| slot == NUMBER_SPACE_SLOT && ch == ' '),
        "NUMBER slot 28 must be tracked as the space glyph"
    );
}

#[test]
fn test_number_ext_preserves_current_story_number_slots() {
    for slot in 0..44 {
        assert!(
            !NUMBER_EXT_PHYSICAL_SLOTS.contains(&slot),
            "NUMBER slot {} is part of the original symbol/special range and must not be reused",
            slot
        );
    }
}

#[test]
fn test_number_ext_uses_only_known_blank_tail() {
    assert_eq!(NUMBER_EXT_PHYSICAL_SLOTS[0], 44);
    assert_eq!(*NUMBER_EXT_PHYSICAL_SLOTS.last().unwrap(), 63);
    for window in NUMBER_EXT_PHYSICAL_SLOTS.windows(2) {
        assert_eq!(window[1], window[0] + 1);
    }
}
