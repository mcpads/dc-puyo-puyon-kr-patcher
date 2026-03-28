use super::*;

#[test]
fn test_identical() {
    let data = vec![0xAA; 100];
    let result = compare_file_content(&data, &data);
    assert!(matches!(result, ContentDiff::Identical));
}

#[test]
fn test_single_byte_diff() {
    let a = vec![0x00; 100];
    let mut b = a.clone();
    b[50] = 0xFF;
    match compare_file_content(&a, &b) {
        ContentDiff::Modified { diff_bytes, diff_pct } => {
            assert_eq!(diff_bytes, 1);
            assert!((diff_pct - 1.0).abs() < 0.01);
        }
        _ => panic!("Modified 예상"),
    }
}

#[test]
fn test_all_different() {
    let a = vec![0x00; 50];
    let b = vec![0xFF; 50];
    match compare_file_content(&a, &b) {
        ContentDiff::Modified { diff_bytes, diff_pct } => {
            assert_eq!(diff_bytes, 50);
            assert!((diff_pct - 100.0).abs() < 0.01);
        }
        _ => panic!("Modified 예상"),
    }
}

#[test]
fn test_different_size() {
    let a = vec![0x00; 100];
    let mut b = vec![0x00; 200];
    b[50] = 0xFF;
    match compare_file_content(&a, &b) {
        ContentDiff::SizeDifferent { size_a, size_b, common_diff_bytes, common_diff_pct } => {
            assert_eq!(size_a, 100);
            assert_eq!(size_b, 200);
            assert_eq!(common_diff_bytes, 1);
            assert!((common_diff_pct - 1.0).abs() < 0.01);
        }
        _ => panic!("SizeDifferent 예상"),
    }
}

#[test]
fn test_empty_identical() {
    let result = compare_file_content(&[], &[]);
    assert!(matches!(result, ContentDiff::Identical));
}

#[test]
fn test_one_empty() {
    match compare_file_content(&[], &[0xAA]) {
        ContentDiff::SizeDifferent { size_a, size_b, common_diff_bytes, common_diff_pct } => {
            assert_eq!(size_a, 0);
            assert_eq!(size_b, 1);
            assert_eq!(common_diff_bytes, 0);
            assert!((common_diff_pct - 0.0).abs() < 0.01);
        }
        _ => panic!("SizeDifferent 예상"),
    }
}
