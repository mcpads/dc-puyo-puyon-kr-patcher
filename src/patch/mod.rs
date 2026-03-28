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
//! - P1: KANJI TextureDesc height 256→512 (폰트 로더)
//! - P_DBPTR: 데이터 블록 포인터 재배치 (라우팅 테이블 확장)

pub mod sh4;

use anyhow::Result;

// ---------------------------------------------------------------------------
// 패치 사이트 상수 — 1ST_READ.BIN 파일 오프셋
// ---------------------------------------------------------------------------

/// P1. 폰트 로더 — KANJI height 설정 명령어.
///
/// 원본: `MOV R12,R7` (R12=256 공유값 → height=256)
/// 패치: `MOV.W @(0x27,PC),R7` (리터럴풀 0x0D69E2의 0x0200=512 참조)
/// TextureDesc[3].height를 256→512로 변경하여 KANJI 텍스처 512×512 대응.
pub(crate) const KANJI_HEIGHT_INST: usize = 0x0D6990;

/// P_DBPTR. 데이터 블록 포인터 리터럴풀.
///
/// sub_8C0CA420의 리터럴풀에 있는 데이터 블록 RAM 주소.
/// 라우팅 테이블 확장으로 데이터 블록이 재배치되므로 갱신 필요.
pub(crate) const DATA_BLOCK_PTR_LITERAL: usize = 0x0D6BD4;

/// 원본 데이터 블록 RAM 주소.
const DATA_BLOCK_RAM_OLD: u32 = 0x8C134D28;

/// 재배치된 데이터 블록 RAM 주소 (빈 영역 0x1B4A3C).
const DATA_BLOCK_RAM_NEW: u32 = 0x8C1C4A3C;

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

/// font 레이아웃 상수에서 모든 패치를 파생 생성.
fn build_patch_list() -> Vec<BinPatch> {
    use sh4::*;

    vec![
        // P1: KANJI TextureDesc height 256→512
        // MOV R12,R7 → MOV.W @(0x27,PC),R7
        BinPatch::Bytes {
            offset: KANJI_HEIGHT_INST,
            expected: mov_rr(R12, R7).to_vec(),
            replacement: mov_w_pc(0x27, R7).to_vec(),
            label: "P1: KANJI height MOV R12,R7 → MOV.W @(0x27,PC),R7",
        },
        // P_DBPTR: 데이터 블록 포인터 재배치
        BinPatch::Bytes {
            offset: DATA_BLOCK_PTR_LITERAL,
            expected: DATA_BLOCK_RAM_OLD.to_le_bytes().to_vec(),
            replacement: DATA_BLOCK_RAM_NEW.to_le_bytes().to_vec(),
            label: "P_DBPTR: 데이터 블록 포인터 재배치",
        },
    ]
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
        assert!(patches.len() >= 2, "최소 P1, P_DBPTR 2개 패치 존재");
    }

    #[test]
    fn test_apply_patches_on_matching_buffer() {
        let patches = build_patch_list();
        // 패치 영역을 포함할 수 있는 최소 버퍼 생성
        let max_end = patches.iter().map(|p| match p {
            BinPatch::Bytes { offset, expected, .. } => offset + expected.len(),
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
            BinPatch::U32Multi { offsets, .. } => offsets.iter().map(|o| o + 4).max().unwrap_or(0),
            BinPatch::U16 { offset, .. } => offset + 2,
        }).max().unwrap_or(0);

        // 0으로 채운 버퍼 — expected와 불일치하므로 실패해야 함
        let mut bin = vec![0u8; max_end + 16];
        let result = apply_binary_patches(&mut bin);
        assert!(result.is_err(), "expected 불일치 시 에러가 나야 함");
    }
}
