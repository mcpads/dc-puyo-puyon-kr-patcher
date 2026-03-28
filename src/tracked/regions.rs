//! 바이트 오프셋 기반 영역 추적과 충돌 감지.

#![allow(dead_code)]

use std::fmt;

/// 이름이 붙은 바이트 영역.
#[derive(Debug, Clone)]
pub struct ByteRegion {
    pub offset: usize,
    pub length: usize,
    pub label: String,
}

impl fmt::Display for ByteRegion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let end = self.offset + self.length;
        write!(
            f,
            "0x{:08X}..0x{:08X} ({} bytes) [{}]",
            self.offset, end, self.length, self.label
        )
    }
}

/// 바이트 오프셋 영역 추적기.
///
/// 모든 쓰기를 등록하고, `check()`로 겹치는 영역이 없는지 검증한다.
/// 동일 label의 겹침은 허용한다.
#[derive(Default)]
pub struct ByteRegionTracker {
    regions: Vec<ByteRegion>,
}

impl ByteRegionTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// 쓰기 영역 등록. 길이가 0이면 무시.
    pub fn register(&mut self, offset: usize, length: usize, label: &str) {
        if length == 0 {
            return;
        }
        self.regions.push(ByteRegion {
            offset,
            length,
            label: label.to_string(),
        });
    }

    pub fn len(&self) -> usize {
        self.regions.len()
    }

    pub fn is_empty(&self) -> bool {
        self.regions.is_empty()
    }

    /// 겹치는 영역 검사. 동일 label 겹침은 허용.
    pub fn check(&self) -> Result<(), String> {
        if self.regions.len() < 2 {
            return Ok(());
        }

        let mut sorted: Vec<_> = self.regions.iter().collect();
        sorted.sort_by_key(|r| (r.offset, r.offset + r.length));

        let mut collisions = Vec::new();
        let mut max_end = sorted[0].offset + sorted[0].length;
        let mut max_region = sorted[0];

        for curr in sorted.iter().skip(1) {
            if max_end > curr.offset && max_region.label != curr.label {
                collisions.push(format!(
                    "  충돌: [{}] 0x{:08X}..0x{:08X} vs [{}] 0x{:08X}..0x{:08X}",
                    max_region.label,
                    max_region.offset,
                    max_end,
                    curr.label,
                    curr.offset,
                    curr.offset + curr.length,
                ));
            }
            let curr_end = curr.offset + curr.length;
            if curr_end > max_end {
                max_end = curr_end;
                max_region = curr;
            }
        }

        if collisions.is_empty() {
            Ok(())
        } else {
            Err(format!(
                "영역 충돌 감지 ({}):\n{}",
                collisions.len(),
                collisions.join("\n")
            ))
        }
    }

    /// 등록된 영역을 stderr에 출력 (디버그용).
    pub fn dump(&self) {
        eprintln!("=== 영역 맵 ({} 영역) ===", self.regions.len());
        let mut sorted: Vec<_> = self.regions.iter().collect();
        sorted.sort_by_key(|r| r.offset);
        for r in &sorted {
            eprintln!("  {}", r);
        }
        eprintln!("===");
    }

    pub fn regions(&self) -> &[ByteRegion] {
        &self.regions
    }
}

#[cfg(test)]
#[path = "regions_tests.rs"]
mod tests;
