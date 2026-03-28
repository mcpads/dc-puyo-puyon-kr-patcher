//! TrackedBinary: 쓰기 추적이 되는 바이너리 버퍼.
//!
//! 모든 쓰기에는 라벨이 필요하며, `check()`로 충돌 여부를 검증한다.
//! `Deref<Target=[u8]>` 미구현 — 읽기는 `read()` 메서드로만.

#![allow(dead_code)]

use super::regions::ByteRegionTracker;

/// 쓰기 추적이 되는 바이너리 버퍼.
pub struct TrackedBinary {
    name: String,
    data: Vec<u8>,
    tracker: ByteRegionTracker,
}

impl TrackedBinary {
    pub fn new(name: impl Into<String>, data: Vec<u8>) -> Self {
        Self {
            name: name.into(),
            data,
            tracker: ByteRegionTracker::new(),
        }
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn len(&self) -> usize {
        self.data.len()
    }

    pub fn is_empty(&self) -> bool {
        self.data.is_empty()
    }

    // --- Read ---

    pub fn read(&self, offset: usize, len: usize) -> Option<&[u8]> {
        let end = offset.checked_add(len)?;
        self.data.get(offset..end)
    }

    pub fn read_u16_le(&self, offset: usize) -> Option<u16> {
        let end = offset.checked_add(2)?;
        let slice = self.data.get(offset..end)?;
        Some(u16::from_le_bytes([slice[0], slice[1]]))
    }

    pub fn read_u32_le(&self, offset: usize) -> Option<u32> {
        let end = offset.checked_add(4)?;
        let slice = self.data.get(offset..end)?;
        Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
    }

    // --- Tracked writes ---

    pub fn write(&mut self, offset: usize, data: &[u8], label: &str) {
        assert!(
            offset + data.len() <= self.data.len(),
            "{}: write at 0x{:06X}+{} exceeds buffer size 0x{:06X} ({})",
            self.name, offset, data.len(), self.data.len(), label
        );
        self.tracker.register(offset, data.len(), label);
        self.data[offset..offset + data.len()].copy_from_slice(data);
    }

    pub fn write_u16_le(&mut self, offset: usize, value: u16, label: &str) {
        assert!(
            offset + 2 <= self.data.len(),
            "{}: write_u16_le at 0x{:06X} exceeds buffer size 0x{:06X} ({})",
            self.name, offset, self.data.len(), label
        );
        self.tracker.register(offset, 2, label);
        self.data[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
    }

    pub fn write_u32_le(&mut self, offset: usize, value: u32, label: &str) {
        assert!(
            offset + 4 <= self.data.len(),
            "{}: write_u32_le at 0x{:06X} exceeds buffer size 0x{:06X} ({})",
            self.name, offset, self.data.len(), label
        );
        self.tracker.register(offset, 4, label);
        self.data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }

    pub fn fill(&mut self, offset: usize, len: usize, value: u8, label: &str) {
        assert!(
            offset + len <= self.data.len(),
            "{}: fill at 0x{:06X}+{} exceeds buffer size 0x{:06X} ({})",
            self.name, offset, len, self.data.len(), label
        );
        self.tracker.register(offset, len, label);
        self.data[offset..offset + len].fill(value);
    }

    // --- Expect ---

    /// 지정 오프셋의 데이터가 예상 값과 일치하는지 확인.
    pub fn expect_bytes(&self, offset: usize, expected: &[u8]) -> Result<(), String> {
        let actual = self.data.get(offset..offset + expected.len()).ok_or_else(|| {
            format!(
                "[{}] 0x{:08X}+{}: 버퍼 범위 초과 (size=0x{:06X})",
                self.name, offset, expected.len(), self.data.len()
            )
        })?;
        if actual != expected {
            Err(format!(
                "[{}] 0x{:08X}: 예상 {:02X?}, 실제 {:02X?}",
                self.name, offset, expected, actual
            ))
        } else {
            Ok(())
        }
    }

    /// 지정 영역이 모두 특정 값(기본 0)으로 채워져 있는지 확인.
    pub fn expect_free(&self, offset: usize, len: usize) -> Result<(), String> {
        if offset + len > self.data.len() {
            return Err(format!(
                "[{}] 0x{:08X}+{}: 버퍼 범위 초과 (size=0x{:06X})",
                self.name, offset, len, self.data.len()
            ));
        }
        for i in 0..len {
            if self.data[offset + i] != 0 {
                return Err(format!(
                    "[{}] 0x{:08X}: 빈 영역이 아닙니다 (byte[{}]=0x{:02X})",
                    self.name,
                    offset + i,
                    i,
                    self.data[offset + i]
                ));
            }
        }
        Ok(())
    }

    /// 예상 값 검증 후 새 데이터로 덮어쓰기.
    pub fn write_expect(
        &mut self,
        offset: usize,
        expected: &[u8],
        new_data: &[u8],
        label: &str,
    ) -> Result<(), String> {
        self.expect_bytes(offset, expected)?;
        self.write(offset, new_data, label);
        Ok(())
    }

    // --- 외부 패치 시스템 연동 ---

    /// 외부 패치 함수에 &mut [u8]을 전달하기 위한 접근자.
    ///
    /// 이 메서드를 통해 수정된 바이트는 개별 추적되지 않으므로,
    /// `register_region()`으로 영역을 사전 등록한 후 사용할 것.
    pub fn as_mut_slice(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// 외부 패치 시스템의 영역을 사전 등록.
    ///
    /// `as_mut_slice()` 사용 전에 호출하여 충돌 감지 범위에 포함시킨다.
    pub fn register_region(&mut self, offset: usize, length: usize, label: &str) {
        self.tracker.register(offset, length, label);
    }

    // --- Validation ---

    /// 모든 등록된 쓰기 영역의 충돌 여부 검사.
    pub fn check(&self) -> Result<(), String> {
        self.tracker.check()
    }

    /// 등록된 영역을 stderr에 출력.
    pub fn dump_regions(&self) {
        eprintln!("=== [{}] ({} bytes) ===", self.name, self.data.len());
        self.tracker.dump();
    }

    /// 내부 데이터를 소유권 이전으로 반환.
    pub fn into_inner(self) -> Vec<u8> {
        self.data
    }
}

#[cfg(test)]
#[path = "binary_tests.rs"]
mod tests;
