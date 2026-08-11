//! 1ST_READ.BIN 바이너리 패치 시스템.
//!
//! 글리프 슬롯 확장에 필요한 모든 SH-4 바이너리 패치를
//! 선언적으로 관리한다.
//!
//! ## 설계 (snes_madou `patch/` 참고)
//!
//! - 모든 오프셋/값은 named constant (raw hex 금지)
//! - 원본 검증 → 패치 적용 (Expect 패턴)
//! - `font` 레이아웃 상수에서 파생되는 값은 동적 계산
//!
//! ## 패치 목록
//!
//! - P_KANJI2: KANJI2.CNX TextureDesc 등록 (폰트 로더)
//! - P_DBPTR: 데이터 블록 포인터 재배치 (라우팅 테이블 확장)

pub mod sh4;

use anyhow::Result;
use crate::sh4::encode_instruction;
use crate::sh4::{Instruction, Register};

// ---------------------------------------------------------------------------
// 패치 사이트 상수 — 1ST_READ.BIN 파일 오프셋
// ---------------------------------------------------------------------------

/// P_KANJI2. 폰트 로더 — NUMBER.CNX 등록 직후 KANJI2 등록 cave로 진입.
pub(crate) const KANJI2_HOOK_OFFSET: usize = 0x0D69AA;
pub(crate) const KANJI2_HOOK_SIZE: usize = 6;

/// P_KANJI2. hook에서 참조하는 cave RAM 주소 리터럴.
pub(crate) const KANJI2_HOOK_LITERAL_OFFSET: usize = 0x0D69CC;

/// P_KANJI2. KANJI2 등록 트램폴린을 배치할 dead-code cave.
pub(crate) const KANJI2_CAVE_OFFSET: usize = 0x0D1C98;
pub(crate) const KANJI2_CAVE_SIZE: usize = 0x80;

/// P_DBPTR. 데이터 블록 포인터 리터럴풀.
///
/// sub_8C0CA420의 리터럴풀에 있는 데이터 블록 RAM 주소.
/// 라우팅 테이블 확장으로 데이터 블록이 재배치되므로 갱신 필요.
pub(crate) const DATA_BLOCK_PTR_LITERAL: usize = 0x0D6BD4;

/// 원본 데이터 블록 RAM 주소.
const DATA_BLOCK_RAM_OLD: u32 = 0x8C134D28;

/// 재배치된 데이터 블록 RAM 주소.
const DATA_BLOCK_RAM_NEW: u32 = sh4::file_to_ram(crate::routing::NEW_DATA_BLOCK_OFFSET);

const FONT_POST_LOAD_RAM: u32 = 0x8C0C9BB0;
const KANJI2_RETURN_FILE: usize = 0x0D69B0;
const KANJI2_TEXTURE_ID: i8 = 5;

// ---------------------------------------------------------------------------
// BinPatch 열거형
// ---------------------------------------------------------------------------

/// 바이너리 패치 종류.
pub enum BinPatch {
    /// 고정 바이트 교체.
    Bytes {
        offset: usize,
        expected: Vec<u8>,
        replacement: Vec<u8>,
        label: &'static str,
    },
    /// 영역 시작부만 검증하고 replacement 전체를 기록.
    BytesWithPrefix {
        offset: usize,
        expected_prefix: Vec<u8>,
        replacement: Vec<u8>,
        label: &'static str,
    },
    /// u32 LE 값 교체 (데이터 테이블용) — 여러 오프셋에 동일 패치.
    #[allow(dead_code)]
    U32Multi {
        offsets: Vec<usize>,
        expected: u32,
        replacement: u32,
        label: &'static str,
    },
    /// u16 LE 리터럴풀 값 교체.
    #[allow(dead_code)]
    U16 {
        offset: usize,
        expected: u16,
        replacement: u16,
        label: &'static str,
    },
}

// ---------------------------------------------------------------------------
// 패치 목록 빌더
// ---------------------------------------------------------------------------

fn push_inst(out: &mut Vec<u8>, kind: Instruction) {
    out.extend_from_slice(&encode_instruction(&kind).to_le_bytes());
}

fn pc_rel_l_disp(inst_file: usize, literal_file: usize) -> u8 {
    let base = (inst_file & !3) + 4;
    let rel = literal_file
        .checked_sub(base)
        .expect("MOV.L PC-relative literal before instruction");
    assert!(rel.is_multiple_of(4), "MOV.L literal must be 4-byte aligned");
    let disp = rel / 4;
    assert!(disp <= u8::MAX as usize, "MOV.L PC-relative literal out of range");
    disp as u8
}

fn pc_rel_w_disp(inst_file: usize, literal_file: usize) -> u8 {
    let base = inst_file + 4;
    let rel = literal_file
        .checked_sub(base)
        .expect("MOV.W PC-relative literal before instruction");
    assert!(rel.is_multiple_of(2), "MOV.W literal must be 2-byte aligned");
    let disp = rel / 2;
    assert!(disp <= u8::MAX as usize, "MOV.W PC-relative literal out of range");
    disp as u8
}

fn build_kanji2_cave() -> Vec<u8> {
    use Instruction::*;

    let r0 = Register::R0;
    let r2 = Register::R2;
    let r3 = Register::R3;
    let r4 = Register::R4;
    let r5 = Register::R5;
    let r6 = Register::R6;
    let r7 = Register::R7;
    let r8 = Register::R8;
    let r12 = Register::R12;
    let sp = Register::SP;

    const NAME_PTR_LITERAL: usize = KANJI2_CAVE_OFFSET + 0x20;
    const POST_LOAD_LITERAL: usize = KANJI2_CAVE_OFFSET + 0x24;
    const RETURN_LITERAL: usize = KANJI2_CAVE_OFFSET + 0x28;
    const WIDTH_LITERAL: usize = KANJI2_CAVE_OFFSET + 0x2C;
    const NAME_BYTES: usize = KANJI2_CAVE_OFFSET + 0x30;

    let mut out = Vec::new();

    push_inst(&mut out, MovImm { imm: 1, rn: r2 });
    push_inst(&mut out, MovImm { imm: 2, rn: r3 });
    push_inst(&mut out, MovLStorePreDec { rm: r2, rn: sp });
    let width_disp = pc_rel_w_disp(KANJI2_CAVE_OFFSET + out.len(), WIDTH_LITERAL);
    push_inst(&mut out, MovWPcRel { disp: width_disp, rn: r6 });
    push_inst(&mut out, MovLStorePreDec { rm: r3, rn: sp });
    push_inst(&mut out, MovReg { rm: r12, rn: r7 });
    let name_disp = pc_rel_l_disp(KANJI2_CAVE_OFFSET + out.len(), NAME_PTR_LITERAL);
    push_inst(&mut out, MovLPcRel { disp: name_disp, rn: r5 });
    push_inst(&mut out, Jsr { rm: r8 });
    push_inst(&mut out, MovImm { imm: KANJI2_TEXTURE_ID, rn: r4 });
    let post_load_disp = pc_rel_l_disp(KANJI2_CAVE_OFFSET + out.len(), POST_LOAD_LITERAL);
    push_inst(&mut out, MovLPcRel { disp: post_load_disp, rn: r2 });
    push_inst(&mut out, Jsr { rm: r2 });
    push_inst(&mut out, AddImm { imm: 40, rn: sp });
    let return_disp = pc_rel_l_disp(KANJI2_CAVE_OFFSET + out.len(), RETURN_LITERAL);
    push_inst(&mut out, MovLPcRel { disp: return_disp, rn: r0 });
    push_inst(&mut out, Jmp { rm: r0 });
    push_inst(&mut out, Nop);
    push_inst(&mut out, Nop);

    debug_assert_eq!(KANJI2_CAVE_OFFSET + out.len(), NAME_PTR_LITERAL);
    out.extend_from_slice(&sh4::file_to_ram(NAME_BYTES).to_le_bytes());
    out.extend_from_slice(&FONT_POST_LOAD_RAM.to_le_bytes());
    out.extend_from_slice(&sh4::file_to_ram(KANJI2_RETURN_FILE).to_le_bytes());
    out.extend_from_slice(&512u16.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    debug_assert_eq!(KANJI2_CAVE_OFFSET + out.len(), NAME_BYTES);
    out.extend_from_slice(b"kanji2.cnx\0");
    assert!(out.len() <= KANJI2_CAVE_SIZE, "KANJI2 cave too large");

    out
}

fn build_kanji2_hook() -> [u8; KANJI2_HOOK_SIZE] {
    let mut out = Vec::new();
    push_inst(&mut out, Instruction::MovLPcRel {
        disp: pc_rel_l_disp(KANJI2_HOOK_OFFSET, KANJI2_HOOK_LITERAL_OFFSET),
        rn: Register::R0,
    });
    push_inst(&mut out, Instruction::Jmp { rm: Register::R0 });
    push_inst(&mut out, Instruction::Nop);
    out.try_into().expect("KANJI2 hook size mismatch")
}

/// font 레이아웃 상수에서 모든 패치를 파생 생성.
fn build_patch_list() -> Vec<BinPatch> {
    let mut patches = vec![];

    if std::env::var_os("ENABLE_KANJI2_REGISTER").is_some() {
        patches.extend(vec![
            // P_KANJI2: NUMBER.CNX 등록 직후 KANJI2 등록 트램폴린으로 분기
            BinPatch::Bytes {
                offset: KANJI2_HOOK_OFFSET,
                expected: vec![0x18, 0xD2, 0x0B, 0x42, 0x20, 0x7F],
                replacement: build_kanji2_hook().to_vec(),
                label: "P_KANJI2: 폰트 로더 hook",
            },
            BinPatch::Bytes {
                offset: KANJI2_HOOK_LITERAL_OFFSET,
                expected: vec![0x00, 0x09, 0x00, 0x09],
                replacement: sh4::file_to_ram(KANJI2_CAVE_OFFSET).to_le_bytes().to_vec(),
                label: "P_KANJI2: hook cave 주소 리터럴",
            },
            BinPatch::BytesWithPrefix {
                offset: KANJI2_CAVE_OFFSET,
                expected_prefix: vec![0x78, 0x37, 0x0E, 0x8C, 0x70, 0x82, 0x00, 0x00],
                replacement: build_kanji2_cave(),
                label: "P_KANJI2: KANJI2.CNX TextureDesc 등록 cave",
            },
        ]);
    } else {
        println!("  ⊘ KANJI2 TextureDesc 등록 hook/cave 미사용");
    }

    patches.extend(vec![
        // P_DBPTR: 데이터 블록 포인터 재배치
        BinPatch::Bytes {
            offset: DATA_BLOCK_PTR_LITERAL,
            expected: DATA_BLOCK_RAM_OLD.to_le_bytes().to_vec(),
            replacement: DATA_BLOCK_RAM_NEW.to_le_bytes().to_vec(),
            label: "P_DBPTR: 데이터 블록 포인터 재배치",
        },
    ]);
    patches
}

// ---------------------------------------------------------------------------
// 적용
// ---------------------------------------------------------------------------

/// 패치 목록을 1ST_READ.BIN에 순차 적용.
///
/// 각 패치는 원본 바이트를 검증한 뒤 교체한다.
pub fn apply_binary_patches(bin: &mut [u8]) -> Result<()> {
    let patches = build_patch_list();
    if patches.is_empty() {
        println!("\n1ST_READ.BIN 바이너리 패치: 없음");
        return Ok(());
    }

    println!("\n1ST_READ.BIN 바이너리 패치 ({})...", patches.len());

    for patch in &patches {
        match patch {
            BinPatch::Bytes { offset, expected, replacement, label } => {
                anyhow::ensure!(expected.len() == replacement.len(),
                    "패치 크기 불일치: expected={}, replacement={} — {}",
                    expected.len(), replacement.len(), label);
                let end = offset + expected.len();
                anyhow::ensure!(end <= bin.len(),
                    "패치 범위 초과: 0x{:06X}+{}", offset, expected.len());
                anyhow::ensure!(bin[*offset..end] == **expected,
                    "패치 불일치 0x{:06X}: {:02X?} (예상: {:02X?}) — {}",
                    offset, &bin[*offset..end], expected, label);
                bin[*offset..end].copy_from_slice(replacement);
                println!("  P 0x{:06X} [{}B] {}", offset, replacement.len(), label);
            }
            BinPatch::BytesWithPrefix { offset, expected_prefix, replacement, label } => {
                let prefix_end = offset + expected_prefix.len();
                let end = offset + replacement.len();
                anyhow::ensure!(end <= bin.len(),
                    "패치 범위 초과: 0x{:06X}+{}", offset, replacement.len());
                anyhow::ensure!(bin[*offset..prefix_end] == **expected_prefix,
                    "패치 불일치 0x{:06X}: {:02X?} (예상 prefix: {:02X?}) — {}",
                    offset, &bin[*offset..prefix_end], expected_prefix, label);
                bin[*offset..end].copy_from_slice(replacement);
                println!("  P 0x{:06X} [{}B] {}", offset, replacement.len(), label);
            }
            BinPatch::U32Multi { offsets, expected, replacement, label } => {
                anyhow::ensure!(!offsets.is_empty(),
                    "U32Multi 패치 오프셋이 비어있음 — {}", label);
                let exp_bytes = expected.to_le_bytes();
                let rep_bytes = replacement.to_le_bytes();
                for &off in offsets {
                    anyhow::ensure!(off + 4 <= bin.len(),
                        "패치 범위 초과: 0x{:06X}", off);
                    anyhow::ensure!(bin[off..off + 4] == exp_bytes,
                        "패치 불일치 0x{:06X}: {:02X?} (예상: {:02X?}) — {}",
                        off, &bin[off..off + 4], exp_bytes, label);
                    bin[off..off + 4].copy_from_slice(&rep_bytes);
                }
                println!("  P 0x{:06X}..×{} {} → {} — {}",
                    offsets[0], offsets.len(), expected, replacement, label);
            }
            BinPatch::U16 { offset, expected, replacement, label } => {
                let exp = expected.to_le_bytes();
                let rep = replacement.to_le_bytes();
                anyhow::ensure!(offset + 2 <= bin.len(),
                    "패치 범위 초과: 0x{:06X}", offset);
                anyhow::ensure!(bin[*offset..*offset + 2] == exp,
                    "패치 불일치 0x{:06X}: {:02X?} (예상: {:02X?}) — {}",
                    offset, &bin[*offset..*offset + 2], exp, label);
                bin[*offset..*offset + 2].copy_from_slice(&rep);
                println!("  P 0x{:06X} {} → {} — {}",
                    offset, expected, replacement, label);
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_build_patch_list_non_empty() {
        let patches = build_patch_list();
        assert!(!patches.is_empty(), "최소 P_DBPTR 1개 패치 존재");
    }

    #[test]
    fn test_kanji2_cave_uses_texture_desc_id_5() {
        let cave = build_kanji2_cave();
        let mov_r4 = encode_instruction(&Instruction::MovImm {
            imm: KANJI2_TEXTURE_ID,
            rn: Register::R4,
        }).to_le_bytes();
        assert_eq!(
            &cave[0x10..0x12],
            &mov_r4,
            "KANJI2 loader R4 must be TextureDesc ID 5, not request slot 31"
        );
    }

    #[test]
    fn test_data_block_pointer_tracks_routing_layout() {
        assert_eq!(
            DATA_BLOCK_RAM_NEW,
            sh4::file_to_ram(crate::routing::NEW_DATA_BLOCK_OFFSET)
        );
    }

    #[test]
    fn test_apply_patches_on_matching_buffer() {
        let patches = build_patch_list();
        // 패치 영역을 포함할 수 있는 최소 버퍼 생성
        let max_end = patches.iter().map(|p| match p {
            BinPatch::Bytes { offset, expected, .. } => offset + expected.len(),
            BinPatch::BytesWithPrefix { offset, replacement, .. } => offset + replacement.len(),
            BinPatch::U32Multi { offsets, .. } => offsets.iter().map(|o| o + 4).max().unwrap_or(0),
            BinPatch::U16 { offset, .. } => offset + 2,
        }).max().unwrap_or(0);

        let mut bin = vec![0u8; max_end + 16];
        // 각 패치 사이트에 expected 바이트를 미리 써둠
        for patch in &patches {
            match patch {
                BinPatch::Bytes { offset, expected, .. } => {
                    bin[*offset..*offset + expected.len()].copy_from_slice(expected);
                }
                BinPatch::BytesWithPrefix { offset, expected_prefix, .. } => {
                    bin[*offset..*offset + expected_prefix.len()].copy_from_slice(expected_prefix);
                }
                BinPatch::U32Multi { offsets, expected, .. } => {
                    for &off in offsets {
                        bin[off..off + 4].copy_from_slice(&expected.to_le_bytes());
                    }
                }
                BinPatch::U16 { offset, expected, .. } => {
                    bin[*offset..*offset + 2].copy_from_slice(&expected.to_le_bytes());
                }
            }
        }

        // 패치 적용이 성공해야 함
        apply_binary_patches(&mut bin).expect("패치 적용 실패");

        // 적용 후 replacement 바이트가 기록되었는지 확인
        let patches = build_patch_list();
        for patch in &patches {
            match patch {
                BinPatch::Bytes { offset, replacement, .. } => {
                    assert_eq!(&bin[*offset..*offset + replacement.len()], &replacement[..]);
                }
                BinPatch::BytesWithPrefix { offset, replacement, .. } => {
                    assert_eq!(&bin[*offset..*offset + replacement.len()], &replacement[..]);
                }
                BinPatch::U32Multi { offsets, replacement, .. } => {
                    for &off in offsets {
                        assert_eq!(
                            &bin[off..off + 4],
                            &replacement.to_le_bytes()
                        );
                    }
                }
                BinPatch::U16 { offset, replacement, .. } => {
                    assert_eq!(
                        &bin[*offset..*offset + 2],
                        &replacement.to_le_bytes()
                    );
                }
            }
        }
    }

    #[test]
    fn test_apply_patches_rejects_mismatch() {
        let patches = build_patch_list();
        let max_end = patches.iter().map(|p| match p {
            BinPatch::Bytes { offset, expected, .. } => offset + expected.len(),
            BinPatch::BytesWithPrefix { offset, replacement, .. } => offset + replacement.len(),
            BinPatch::U32Multi { offsets, .. } => offsets.iter().map(|o| o + 4).max().unwrap_or(0),
            BinPatch::U16 { offset, .. } => offset + 2,
        }).max().unwrap_or(0);

        // 0으로 채운 버퍼 — expected와 불일치하므로 실패해야 함
        let mut bin = vec![0u8; max_end + 16];
        let result = apply_binary_patches(&mut bin);
        assert!(result.is_err(), "expected 불일치 시 에러가 나야 함");
    }
}
