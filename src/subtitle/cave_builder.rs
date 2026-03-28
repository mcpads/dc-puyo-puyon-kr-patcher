//! 순차 배치 코드 케이브 빌더.
//!
//! 오프셋을 수동 계산하지 않고 cursor position + symbol table로 자동 결정.
//! `begin_block("name")` → `emit(data)` → `finalize()` → `CaveOutput`.

use std::collections::HashMap;

use anyhow::{ensure, Result};

/// 코드 케이브 외부 바이너리 패치
pub struct ExternalPatch {
    pub file_offset: usize,
    pub expected: Option<Vec<u8>>,
    pub data: Vec<u8>,
}

/// u32 슬롯 → 심볼 DC 주소 해결
struct Relocation {
    buf_offset: usize,
    symbol: String,
}

/// 순차 배치 코드 케이브 빌더
pub struct CaveBuilder {
    buf: Vec<u8>,
    base_dc: u32,
    file_base: usize,
    cave_size: usize,
    symbols: HashMap<String, usize>,
    relocations: Vec<Relocation>,
    external_patches: Vec<ExternalPatch>,
}

/// 빌드 결과 — `apply(bin)` 한 번으로 모든 패치 적용
pub struct CaveOutput {
    pub cave_data: Vec<u8>,
    pub cave_file_offset: usize,
    pub external_patches: Vec<ExternalPatch>,
}

impl CaveBuilder {
    pub fn new(base_dc: u32, file_base: usize, cave_size: usize) -> Self {
        Self {
            buf: Vec::with_capacity(cave_size),
            base_dc,
            file_base,
            cave_size,
            symbols: HashMap::new(),
            relocations: Vec::new(),
            external_patches: Vec::new(),
        }
    }

    /// 현재 커서 위치 (buf 내 오프셋)
    pub fn cursor(&self) -> usize {
        self.buf.len()
    }

    /// 현재 커서의 DC 주소
    pub fn cursor_dc(&self) -> u32 {
        self.base_dc + self.buf.len() as u32
    }

    /// 심볼 등록 + 현재 오프셋 반환
    pub fn begin_block(&mut self, name: &str) -> usize {
        let off = self.buf.len();
        self.symbols.insert(name.to_string(), off);
        off
    }

    /// 바이트 순차 기록
    pub fn emit(&mut self, data: &[u8]) {
        self.buf.extend_from_slice(data);
    }

    /// u32 LE 기록
    pub fn emit_u32(&mut self, val: u32) {
        self.buf.extend_from_slice(&val.to_le_bytes());
    }

    /// u16 LE 기록
    pub fn emit_u16(&mut self, val: u16) {
        self.buf.extend_from_slice(&val.to_le_bytes());
    }

    /// u32 placeholder + 심볼 참조 등록 (forward reference 가능)
    pub fn emit_reloc(&mut self, symbol: &str) {
        let off = self.buf.len();
        self.buf.extend_from_slice(&[0xDE, 0xAD, 0xBE, 0xEF]); // placeholder
        self.relocations.push(Relocation {
            buf_offset: off,
            symbol: symbol.to_string(),
        });
    }

    /// 이미 emit된 영역 내 특정 위치에 심볼 참조 추가
    pub fn add_reloc(&mut self, buf_offset: usize, symbol: &str) {
        self.relocations.push(Relocation {
            buf_offset,
            symbol: symbol.to_string(),
        });
    }

    /// 4바이트 정렬 패딩
    pub fn align4(&mut self) {
        while !self.buf.len().is_multiple_of(4) {
            self.buf.push(0x00);
        }
    }

    /// 2바이트 정렬 패딩
    pub fn align2(&mut self) {
        if !self.buf.len().is_multiple_of(2) {
            self.buf.push(0x00);
        }
    }

    /// 외부 패치 등록
    pub fn add_external_patch(&mut self, patch: ExternalPatch) {
        self.external_patches.push(patch);
    }

    /// 심볼의 DC 주소 반환 (등록된 심볼만)
    pub fn symbol_dc(&self, name: &str) -> Option<u32> {
        self.symbols.get(name).map(|&off| self.base_dc + off as u32)
    }

    /// 심볼의 buf 오프셋 반환
    #[allow(dead_code)]
    pub fn symbol_offset(&self, name: &str) -> Option<usize> {
        self.symbols.get(name).copied()
    }

    /// 심볼 해결 + 크기 검증 → CaveOutput
    pub fn finalize(mut self) -> Result<CaveOutput> {
        ensure!(
            self.buf.len() <= self.cave_size,
            "코드 케이브 페이로드({})가 크기({})를 초과",
            self.buf.len(),
            self.cave_size
        );

        // 심볼 해결
        for reloc in &self.relocations {
            let target_off = self.symbols.get(&reloc.symbol).ok_or_else(|| {
                anyhow::anyhow!(
                    "미해결 심볼: '{}' (offset 0x{:X})",
                    reloc.symbol,
                    reloc.buf_offset
                )
            })?;
            let dc_addr = self.base_dc + *target_off as u32;
            self.buf[reloc.buf_offset..reloc.buf_offset + 4]
                .copy_from_slice(&dc_addr.to_le_bytes());
        }

        Ok(CaveOutput {
            cave_data: self.buf,
            cave_file_offset: self.file_base,
            external_patches: self.external_patches,
        })
    }
}

impl CaveOutput {
    /// 코드 케이브 + 외부 패치를 바이너리에 1회 적용
    pub fn apply(&self, bin: &mut [u8]) -> Result<()> {
        let cave_end = self.cave_file_offset + self.cave_data.len();
        ensure!(
            cave_end <= bin.len(),
            "바이너리 크기 부족 (need {cave_end}, got {})",
            bin.len()
        );

        // 코드 케이브 영역 0xFF 검증
        let cave = &bin[self.cave_file_offset..cave_end];
        ensure!(
            cave.iter().all(|&b| b == 0xFF),
            "코드 케이브 영역(0x{:06X}~0x{:06X})이 0xFF 패딩이 아님",
            self.cave_file_offset,
            cave_end
        );

        // 코드 케이브 기록
        bin[self.cave_file_offset..cave_end].copy_from_slice(&self.cave_data);

        // 외부 패치 적용
        for patch in &self.external_patches {
            let end = patch.file_offset + patch.data.len();
            ensure!(
                end <= bin.len(),
                "외부 패치 범위 초과: 0x{:06X}+{}",
                patch.file_offset,
                patch.data.len()
            );
            if let Some(ref expected) = patch.expected {
                ensure!(
                    &bin[patch.file_offset..patch.file_offset + expected.len()]
                        == expected.as_slice(),
                    "외부 패치(0x{:06X}) 원본 바이트 불일치: expected {:02X?}, got {:02X?}",
                    patch.file_offset,
                    expected,
                    &bin[patch.file_offset..patch.file_offset + expected.len()]
                );
            }
            bin[patch.file_offset..end].copy_from_slice(&patch.data);
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_basic_emit_finalize() {
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0x0D0000, 100);
        cb.emit(&[0x01, 0x02, 0x03, 0x04]);
        cb.emit_u32(0xDEAD_BEEF);
        cb.emit_u16(0x1234);
        assert_eq!(cb.cursor(), 10); // 4 + 4 + 2

        let output = cb.finalize().unwrap();
        assert_eq!(output.cave_data.len(), 10);
        assert_eq!(output.cave_file_offset, 0x0D0000);
        assert_eq!(&output.cave_data[0..4], &[0x01, 0x02, 0x03, 0x04]);
        assert_eq!(&output.cave_data[4..8], &0xDEAD_BEEFu32.to_le_bytes());
        assert_eq!(&output.cave_data[8..10], &0x1234u16.to_le_bytes());
    }

    #[test]
    fn test_symbol_resolution() {
        let base_dc = 0x8C0D_0000u32;
        let mut cb = CaveBuilder::new(base_dc, 0x0D0000, 100);

        // emit a reloc to a symbol defined later (forward reference)
        cb.emit_reloc("target_block");

        // emit some filler
        cb.emit(&[0xAA, 0xBB]);

        // define the target block here — offset = 4 + 2 = 6
        cb.begin_block("target_block");
        cb.emit(&[0xCC, 0xDD]);

        let output = cb.finalize().unwrap();

        // reloc at offset 0 should resolve to base_dc + 6
        let resolved = u32::from_le_bytes(output.cave_data[0..4].try_into().unwrap());
        assert_eq!(resolved, base_dc + 6);
    }

    #[test]
    fn test_size_overflow() {
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0x0D0000, 8);
        cb.emit(&[0x00; 10]); // 10 bytes > cave_size 8
        let result = cb.finalize();
        match result {
            Ok(_) => panic!("finalize should fail when payload exceeds cave_size"),
            Err(e) => {
                let msg = e.to_string();
                assert!(msg.contains("초과"), "에러 메시지에 '초과' 포함: {msg}");
            }
        }
    }

    #[test]
    fn test_align4() {
        // 이미 정렬된 경우 — 패딩 없음
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0, 64);
        cb.emit(&[0x11; 4]);
        cb.align4();
        assert_eq!(cb.cursor(), 4);

        // 1바이트 → 4바이트 정렬 (3바이트 패딩)
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0, 64);
        cb.emit(&[0x22]);
        cb.align4();
        assert_eq!(cb.cursor(), 4);

        // 2바이트 → 4바이트 정렬 (2바이트 패딩)
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0, 64);
        cb.emit(&[0x33; 2]);
        cb.align4();
        assert_eq!(cb.cursor(), 4);

        // 3바이트 → 4바이트 정렬 (1바이트 패딩)
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0, 64);
        cb.emit(&[0x44; 3]);
        cb.align4();
        assert_eq!(cb.cursor(), 4);

        // 5바이트 → 8바이트 정렬
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0, 64);
        cb.emit(&[0x55; 5]);
        cb.align4();
        assert_eq!(cb.cursor(), 8);

        // 패딩 바이트는 0x00
        let mut cb = CaveBuilder::new(0x8C0D_0000, 0, 64);
        cb.emit(&[0xFF; 3]);
        cb.align4();
        let output = cb.finalize().unwrap();
        assert_eq!(output.cave_data[3], 0x00, "패딩은 0x00이어야 함");
    }
}
