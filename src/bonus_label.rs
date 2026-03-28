//! FONT_1P2P_B 보너스 라벨 렌더링 패치.
//!
//! ## 패치 구조
//! - P1/P2: CALEE label_index + S4 redirect (기존)
//! - P3: UV 아틀라스 slot 61(합), 62(계)
//! - P4: 슬롯 시퀀스 즉시값 패치 (0x8C02C280 초기화 코드)
//!
//! ## P4 근거
//! GDB HITL 트레이스 → sub_8C02D540 draw_sprite 루프 → 0x8C312A00 게임 데이터 →
//! 0x8C02C280 초기화 함수에서 MOV #slot,R3 즉시값으로 하드코딩.
//! 각 2바이트 패치로 슬롯 번호 직접 변경. UV 리매퍼 불필요.

use anyhow::{ensure, Result};

// ── P1/P2 ──
const BLOCK3_OFFSET: usize = 0x068326;
const BLOCK3_SIZE: usize = 26;
const S4_OFFSET: usize = 0x06845C;
const UV_ATLAS: usize = 0x124920;

// ── P4: 슬롯 시퀀스 즉시값 패치 ──
// sub_8C02C280 (file 0x01C280) 내부의 MOV #slot,R3 명령어들.
// opcode: E3xx (MOV #imm,R3), 하위 바이트가 슬롯 번호.
// file offset = DC - 0x8C010000.

struct SlotPatch {
    file_offset: usize,
    jp_slot: u8,   // JP 원본 슬롯
    ko_slot: u8,   // KO 패치 슬롯
    desc: &'static str,
}

const SLOT_PATCHES: &[SlotPatch] = &[
    // スロット: [59,60,46,3,42,43,44,45] → [59,60,45,42,43,44,45,45] (シフト, 1공백)
    SlotPatch { file_offset: 0x01C33E, jp_slot: 46, ko_slot: 45, desc: "スロット ッ→blank" },
    SlotPatch { file_offset: 0x01C344, jp_slot: 3,  ko_slot: 42, desc: "スロット ト→보" },
    SlotPatch { file_offset: 0x01C34C, jp_slot: 42, ko_slot: 43, desc: "スロット ボ→너" },
    SlotPatch { file_offset: 0x01C350, jp_slot: 43, ko_slot: 44, desc: "スロット ー→스" },
    SlotPatch { file_offset: 0x01C356, jp_slot: 44, ko_slot: 45, desc: "スロット ナ→blank" },
    // 連鎖: [48,49,42,43,44,45] → [48,49,45,42,43,44] (シフト, "연쇄 보너스")
    SlotPatch { file_offset: 0x01C36E, jp_slot: 42, ko_slot: 45, desc: "連鎖 ボ→blank" },
    SlotPatch { file_offset: 0x01C374, jp_slot: 43, ko_slot: 42, desc: "連鎖 ー→보" },
    SlotPatch { file_offset: 0x01C37A, jp_slot: 44, ko_slot: 43, desc: "連鎖 ナ→너" },
    SlotPatch { file_offset: 0x01C380, jp_slot: 45, ko_slot: 44, desc: "連鎖 ス→스" },
    // トータル: [3,2,56,47] → [61,62,45,45] (합계+blank)
    SlotPatch { file_offset: 0x01C386, jp_slot: 3,  ko_slot: 61, desc: "トータル ト→합" },
    SlotPatch { file_offset: 0x01C38C, jp_slot: 2,  ko_slot: 62, desc: "トータル ー→계" },
    SlotPatch { file_offset: 0x01C392, jp_slot: 56, ko_slot: 45, desc: "トータル タ→blank" },
    SlotPatch { file_offset: 0x01C398, jp_slot: 47, ko_slot: 45, desc: "トータル ル→blank" },
];

// ── JP/KO 바이트 ──
const B3_JP: [u8; 26] = [
    0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,
    0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,0x00,0x09,
];
const B3_KO: [u8; 26] = [
    0xC3,0x65,0xCC,0x35,0xCC,0x35,0xF1,0x50,0x0C,0x35,0xFF,0x75,0x02,0xD0,
    0x50,0x20,0x93,0xA0,0x01,0x73,0x00,0x00,0x3A,0x83,0x07,0x8C,
];
const S4_JP: [u8; 4] = [0xB3,0x63,0x01,0x73];
const S4_KO: [u8; 4] = [0x63,0xAF,0xB3,0x63];

pub fn apply_bonus_label_patches(bin: &mut [u8]) -> Result<()> {
    println!("\n보너스 라벨 패치...");

    // P1: Block 3 CALEE label_index
    ensure!(bin[BLOCK3_OFFSET..BLOCK3_OFFSET+BLOCK3_SIZE] == B3_JP, "P1 원본 불일치");
    bin[BLOCK3_OFFSET..BLOCK3_OFFSET+BLOCK3_SIZE].copy_from_slice(&B3_KO);
    println!("  P1: Block 3 label_index");

    // P2: S4 redirect
    ensure!(bin[S4_OFFSET..S4_OFFSET+4] == S4_JP, "P2 원본 불일치");
    bin[S4_OFFSET..S4_OFFSET+4].copy_from_slice(&S4_KO);
    println!("  P2: S4 redirect");

    // P3: UV 아틀라스 slot 61, 62
    for &(slot, x, y) in &[(61u16,160u16,224u16),(62,192,224)] {
        let idx = (slot/8) as usize * 16 + (slot%8) as usize;
        let o = UV_ATLAS + idx * 6;
        bin[o..o+2].copy_from_slice(&2u16.to_le_bytes());
        bin[o+2..o+4].copy_from_slice(&x.to_le_bytes());
        bin[o+4..o+6].copy_from_slice(&y.to_le_bytes());
    }
    println!("  P3: UV 아틀라스 slot 61,62");

    // P4: 슬롯 시퀀스 즉시값 패치
    for p in SLOT_PATCHES {
        // MOV #imm,R3 = 0xE3xx (LE: [xx, E3])
        let expected = [p.jp_slot, 0xE3];
        let replacement = [p.ko_slot, 0xE3];
        let actual = &bin[p.file_offset..p.file_offset+2];
        ensure!(
            actual == expected,
            "P4 원본 불일치 at 0x{:06X}: {:02X?} (expected {:02X?}) — {}",
            p.file_offset, actual, expected, p.desc
        );
        bin[p.file_offset..p.file_offset+2].copy_from_slice(&replacement);
        println!("  P4: {} (slot {}→{} at 0x{:06X})", p.desc, p.jp_slot, p.ko_slot, p.file_offset);
    }

    println!("  보너스 라벨 패치 완료 (13×2B 즉시값 패치)");
    Ok(())
}

pub fn verify_bonus_label_patches(bin: &[u8]) -> Result<()> {
    ensure!(bin[BLOCK3_OFFSET..BLOCK3_OFFSET+BLOCK3_SIZE] == B3_KO, "P1 검증 실패");
    ensure!(bin[S4_OFFSET..S4_OFFSET+4] == S4_KO, "P2 검증 실패");
    for p in SLOT_PATCHES {
        let expected = [p.ko_slot, 0xE3];
        ensure!(bin[p.file_offset..p.file_offset+2] == expected,
            "P4 검증 실패: {} at 0x{:06X}", p.desc, p.file_offset);
    }
    println!("  보너스 라벨 패치 검증 통과");
    Ok(())
}
