//! SH-4 미니 어셈블러 — 라벨, 분기 fixup, 리터럴풀 자동 배치.
//!
//! snes_madou `patch/asm.rs` 패턴 참고.

#![allow(dead_code)]

use std::collections::HashMap;
use anyhow::{Result, ensure};
use super::instruction::*;
use super::encode::encode;

/// 미해결 참조 종류.
enum FixupKind {
    /// BRA/BSR: 12비트 signed disp (×2), ±4KB
    Branch12(String),
    /// BT/BF/BTS/BFS: 8비트 signed disp (×2), -256~+254
    Branch8(String),
    /// MOV.L @(disp,PC),Rn: 리터럴풀 참조
    LiteralPool { pool_id: usize, rn: Reg },
    /// MOV.W @(disp,PC),Rn: 워드 리터럴풀 참조
    WordLiteralPool { pool_id: usize, rn: Reg },
}

struct Fixup {
    /// code[] 내 패치할 오프셋 (u16 명령어 시작)
    offset: usize,
    kind: FixupKind,
}

struct LiteralEntry {
    value: u32,
    /// 배치된 code[] 내 오프셋 (None = 미배치)
    placed_offset: Option<usize>,
}

struct WordLiteralEntry {
    value: u16,
    /// 배치된 code[] 내 오프셋 (None = 미배치)
    placed_offset: Option<usize>,
}

pub struct Assembler {
    code: Vec<u8>,
    base_addr: u32,
    labels: HashMap<String, usize>,
    fixups: Vec<Fixup>,
    literals: Vec<LiteralEntry>,
    word_literals: Vec<WordLiteralEntry>,
}

impl Assembler {
    pub fn new(base_addr: u32) -> Self {
        Self {
            code: Vec::new(),
            base_addr,
            labels: HashMap::new(),
            fixups: Vec::new(),
            literals: Vec::new(),
            word_literals: Vec::new(),
        }
    }

    /// 현재 출력 위치의 DC RAM 주소.
    pub fn current_addr(&self) -> u32 {
        self.base_addr + self.code.len() as u32
    }

    /// 명령어 인코딩 + 방출.
    pub fn emit(&mut self, kind: InstructionKind) {
        let opcode = encode(&kind);
        self.code.extend_from_slice(&opcode.to_le_bytes());
    }

    /// NOP 방출.
    pub fn nop(&mut self) {
        self.emit(InstructionKind::Nop);
    }

    /// 라벨 정의.
    pub fn label(&mut self, name: &str) {
        if self.labels.contains_key(name) {
            panic!("중복 라벨: {}", name);
        }
        self.labels.insert(name.to_string(), self.code.len());
    }

    /// BRA label (12비트 disp).
    pub fn bra(&mut self, label: &str) {
        let offset = self.code.len();
        self.code.extend_from_slice(&0xA000u16.to_le_bytes()); // placeholder
        self.fixups.push(Fixup { offset, kind: FixupKind::Branch12(label.to_string()) });
    }

    /// BSR label (12비트 disp).
    pub fn bsr(&mut self, label: &str) {
        let offset = self.code.len();
        self.code.extend_from_slice(&0xB000u16.to_le_bytes());
        self.fixups.push(Fixup { offset, kind: FixupKind::Branch12(label.to_string()) });
    }

    /// BF label (8비트 disp).
    pub fn bf(&mut self, label: &str) {
        let offset = self.code.len();
        self.code.extend_from_slice(&0x8B00u16.to_le_bytes());
        self.fixups.push(Fixup { offset, kind: FixupKind::Branch8(label.to_string()) });
    }

    /// BT label (8비트 disp).
    pub fn bt(&mut self, label: &str) {
        let offset = self.code.len();
        self.code.extend_from_slice(&0x8900u16.to_le_bytes());
        self.fixups.push(Fixup { offset, kind: FixupKind::Branch8(label.to_string()) });
    }

    /// MOV.L @(disp,PC),Rn — 리터럴풀에 u32 값 등록.
    pub fn mov_l_pool(&mut self, value: u32, rn: Reg) {
        let pool_id = self.literals.len();
        self.literals.push(LiteralEntry { value, placed_offset: None });
        let offset = self.code.len();
        self.code.extend_from_slice(&0xD000u16.to_le_bytes()); // placeholder
        self.fixups.push(Fixup {
            offset,
            kind: FixupKind::LiteralPool { pool_id, rn },
        });
    }

    /// MOV.W @(disp,PC),Rn — 워드 리터럴풀에 u16 값 등록.
    pub fn mov_w_pool(&mut self, value: u16, rn: Reg) {
        let pool_id = self.word_literals.len();
        self.word_literals.push(WordLiteralEntry { value, placed_offset: None });
        let offset = self.code.len();
        self.code.extend_from_slice(&0x9000u16.to_le_bytes()); // placeholder
        self.fixups.push(Fixup {
            offset,
            kind: FixupKind::WordLiteralPool { pool_id, rn },
        });
    }

    /// 리터럴풀을 현재 위치에 방출 (u32 리터럴 → u16 워드 리터럴 순).
    pub fn emit_pool(&mut self) {
        // 4바이트 정렬 (u32 리터럴용)
        while !self.code.len().is_multiple_of(4) {
            self.code.push(0);
        }
        for entry in &mut self.literals {
            if entry.placed_offset.is_none() {
                entry.placed_offset = Some(self.code.len());
                self.code.extend_from_slice(&entry.value.to_le_bytes());
            }
        }
        // u16 워드 리터럴 (u32 뒤에 배치, 2바이트 정렬이면 충분)
        for entry in &mut self.word_literals {
            if entry.placed_offset.is_none() {
                entry.placed_offset = Some(self.code.len());
                self.code.extend_from_slice(&entry.value.to_le_bytes());
            }
        }
    }

    /// raw u16 LE 데이터 방출.
    pub fn emit_u16_le(&mut self, val: u16) {
        self.code.extend_from_slice(&val.to_le_bytes());
    }

    /// raw u32 LE 데이터 방출.
    pub fn emit_u32_le(&mut self, val: u32) {
        self.code.extend_from_slice(&val.to_le_bytes());
    }

    /// raw 바이트 방출.
    pub fn emit_bytes(&mut self, data: &[u8]) {
        self.code.extend_from_slice(data);
    }

    /// 미방출 리터럴풀 flush + fixup 해결 → 최종 바이트 반환.
    pub fn finalize(mut self) -> Result<Vec<u8>> {
        // 미방출 리터럴 자동 배치 (u32 + u16 모두)
        let has_unplaced = self.literals.iter().any(|e| e.placed_offset.is_none())
            || self.word_literals.iter().any(|e| e.placed_offset.is_none());
        if has_unplaced {
            self.emit_pool();
        }

        // fixup 해결
        for fixup in &self.fixups {
            match &fixup.kind {
                FixupKind::Branch12(label) => {
                    let target = *self.labels.get(label.as_str())
                        .ok_or_else(|| anyhow::anyhow!("미정의 라벨: {}", label))?;
                    let pc = fixup.offset; // PC = 현재 명령어 주소
                    // disp = (target - (pc + 4)) / 2
                    let rel = target as i64 - (pc as i64 + 4);
                    ensure!(rel % 2 == 0, "분기 대상이 2바이트 정렬 아님: {}", label);
                    let disp = rel / 2;
                    ensure!((-2048..=2047).contains(&disp),
                        "BRA/BSR 범위 초과: {} (disp={})", label, disp);
                    let base = u16::from_le_bytes([self.code[fixup.offset], self.code[fixup.offset + 1]]);
                    let patched = base | ((disp as u16) & 0x0FFF);
                    self.code[fixup.offset..fixup.offset + 2]
                        .copy_from_slice(&patched.to_le_bytes());
                }
                FixupKind::Branch8(label) => {
                    let target = *self.labels.get(label.as_str())
                        .ok_or_else(|| anyhow::anyhow!("미정의 라벨: {}", label))?;
                    let pc = fixup.offset;
                    let rel = target as i64 - (pc as i64 + 4);
                    ensure!(rel % 2 == 0, "분기 대상이 2바이트 정렬 아님: {}", label);
                    let disp = rel / 2;
                    ensure!((-128..=127).contains(&disp),
                        "BT/BF 범위 초과: {} (disp={})", label, disp);
                    let base = u16::from_le_bytes([self.code[fixup.offset], self.code[fixup.offset + 1]]);
                    let patched = base | ((disp as u8) as u16);
                    self.code[fixup.offset..fixup.offset + 2]
                        .copy_from_slice(&patched.to_le_bytes());
                }
                FixupKind::LiteralPool { pool_id, rn } => {
                    let entry = &self.literals[*pool_id];
                    let pool_offset = entry.placed_offset
                        .ok_or_else(|| anyhow::anyhow!("리터럴 #{} 미배치", pool_id))?;
                    let pc = fixup.offset;
                    // MOV.L: disp = (pool_addr - ((pc & ~3) + 4)) / 4
                    let pc_aligned = pc & !3;
                    let rel = pool_offset as i64 - (pc_aligned as i64 + 4);
                    ensure!(rel % 4 == 0, "리터럴풀 오프셋이 4바이트 정렬 아님: pool_id={}, rel={}", pool_id, rel);
                    ensure!(rel >= 0, "리터럴풀이 명령어보다 앞에 있음 (pool_id={})", pool_id);
                    let disp = rel / 4;
                    ensure!(disp <= 255,
                        "리터럴풀 거리 초과: pool_id={}, disp={} (최대 255)", pool_id, disp);
                    let opcode = 0xD000 | ((rn.0 as u16) << 8) | (disp as u16);
                    self.code[fixup.offset..fixup.offset + 2]
                        .copy_from_slice(&opcode.to_le_bytes());
                }
                FixupKind::WordLiteralPool { pool_id, rn } => {
                    let entry = &self.word_literals[*pool_id];
                    let pool_offset = entry.placed_offset
                        .ok_or_else(|| anyhow::anyhow!("워드 리터럴 #{} 미배치", pool_id))?;
                    let pc = fixup.offset;
                    // MOV.W: disp = (pool_addr - (pc + 4)) / 2
                    let rel = pool_offset as i64 - (pc as i64 + 4);
                    ensure!(rel % 2 == 0, "워드 리터럴풀 오프셋이 2바이트 정렬 아님: pool_id={}, rel={}", pool_id, rel);
                    ensure!(rel >= 0, "워드 리터럴풀이 명령어보다 앞에 있음 (pool_id={})", pool_id);
                    let disp = rel / 2;
                    ensure!(disp <= 255,
                        "워드 리터럴풀 거리 초과: pool_id={}, disp={} (최대 255)", pool_id, disp);
                    let opcode = 0x9000 | ((rn.0 as u16) << 8) | (disp as u16);
                    self.code[fixup.offset..fixup.offset + 2]
                        .copy_from_slice(&opcode.to_le_bytes());
                }
            }
        }

        Ok(self.code)
    }
}

#[cfg(test)]
#[path = "asm_tests.rs"]
mod tests;
