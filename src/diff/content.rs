//! 개별 파일 바이트 비교 + 유사도 계산.

use super::ContentDiff;

/// 두 파일의 바이트 내용을 비교하여 유사도를 계산한다.
pub fn compare_file_content(a: &[u8], b: &[u8]) -> ContentDiff {
    if a.len() != b.len() {
        let common = a.len().min(b.len());
        let diff = count_diff_bytes(&a[..common], &b[..common]);
        let pct = if common == 0 { 0.0 } else { diff as f64 / common as f64 * 100.0 };
        return ContentDiff::SizeDifferent {
            size_a: a.len() as u32,
            size_b: b.len() as u32,
            common_diff_bytes: diff,
            common_diff_pct: pct,
        };
    }
    let diff = count_diff_bytes(a, b);
    if diff == 0 {
        ContentDiff::Identical
    } else {
        let pct = diff as f64 / a.len() as f64 * 100.0;
        ContentDiff::Modified { diff_bytes: diff, diff_pct: pct }
    }
}

fn count_diff_bytes(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b.iter()).filter(|(x, y)| x != y).count()
}

#[cfg(test)]
#[path = "content_tests.rs"]
mod tests;
