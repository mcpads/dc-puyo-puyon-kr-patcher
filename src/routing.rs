//! 라우팅 테이블 확장 — 글리프 슬롯 332→508 확장.

use anyhow::Result;
use crate::font;

/// 라우팅 테이블 파일 오프셋 (0x8C134560).
pub(crate) const ROUTING_TABLE_OFFSET: usize = 0x124560;

/// 라우팅 엔트리 크기 (bytes): {u16 bank, u16 X, u16 Y}.
pub(crate) const ROUTING_ENTRY_SIZE: usize = 6;

/// 원본 라우팅 테이블 엔트리 수.
pub(crate) const ROUTING_ORIGINAL_COUNT: usize = 332;

/// 확장 후 라우팅 테이블 엔트리 수 (원본 + KANJI ext + HIRA ext).
pub(crate) const ROUTING_EXTENDED_COUNT: usize =
    ROUTING_ORIGINAL_COUNT + font::KANJI_EXT_SLOTS + font::HIRA_EXT_SLOTS;

/// 데이터 블록 크기 (bytes).
pub(crate) const DATA_BLOCK_SIZE: usize = 24;

/// 원본 데이터 블록 파일 오프셋 (라우팅 테이블 332개 직후).
pub(crate) const OLD_DATA_BLOCK_OFFSET: usize =
    ROUTING_TABLE_OFFSET + ROUTING_ORIGINAL_COUNT * ROUTING_ENTRY_SIZE;

/// 재배치된 라우팅 테이블 파일 오프셋 (바이너리 내 빈 영역).
/// 0x1B3E54..0x1B6260 (9,228 bytes 여유) 에 508×6+24 = 3,072 bytes 배치.
pub(crate) const RELOCATED_ROUTING_OFFSET: usize = 0x1B3E54;

/// 재배치된 데이터 블록 파일 오프셋.
pub(crate) const NEW_DATA_BLOCK_OFFSET: usize =
    RELOCATED_ROUTING_OFFSET + ROUTING_EXTENDED_COUNT * ROUTING_ENTRY_SIZE;

/// 라우팅 테이블 전체(508 엔트리)를 빈 영역으로 이동하고 확장 엔트리를 추가한다.
///
/// 원본 332개를 복사 후, 뒤에 176개 신규 엔트리 추가:
/// - 332-459: KANJI ext (bank=2, KANJI 텍스처 rows 8-15)
/// - 460-507: HIRA ext (bank=0, HIRA 텍스처 rows 5-7)
///
/// 데이터 블록도 새 위치로 이동하고, 내부 라우팅 포인터를 갱신한다.
pub(crate) fn write_routing_table(bin: &mut [u8]) -> Result<()> {
    // 1. 원본 라우팅 테이블 (332 entries) 복사
    let orig_size = ROUTING_ORIGINAL_COUNT * ROUTING_ENTRY_SIZE;
    let orig_data: Vec<u8> = bin[ROUTING_TABLE_OFFSET..ROUTING_TABLE_OFFSET + orig_size].to_vec();
    bin[RELOCATED_ROUTING_OFFSET..RELOCATED_ROUTING_OFFSET + orig_size]
        .copy_from_slice(&orig_data);

    // 2. 확장 라우팅 엔트리 생성 (332-507)
    let cell = 32u16;
    let cols = 16u16;

    for i in ROUTING_ORIGINAL_COUNT..ROUTING_EXTENDED_COUNT {
        let (bank, x, y): (u16, u16, u16) = if i < font::HIRA_EXT_BASE as usize {
            // KANJI ext (332-459): bank=2, rows 8-15
            let local = (i - font::KANJI_EXT_BASE as usize) as u16;
            (2, (local % cols) * cell, (local / cols + 8) * cell)
        } else {
            // HIRA ext (460-507): bank=0, rows 5-7
            let local = (i - font::HIRA_EXT_BASE as usize) as u16;
            (0, (local % cols) * cell, (local / cols + 5) * cell)
        };

        let offset = RELOCATED_ROUTING_OFFSET + i * ROUTING_ENTRY_SIZE;
        bin[offset..offset + 2].copy_from_slice(&bank.to_le_bytes());
        bin[offset + 2..offset + 4].copy_from_slice(&x.to_le_bytes());
        bin[offset + 4..offset + 6].copy_from_slice(&y.to_le_bytes());
    }

    // 3. 원본 데이터 블록 읽기 + 라우팅 포인터 갱신 후 새 위치에 쓰기
    let mut data_block: Vec<u8> =
        bin[OLD_DATA_BLOCK_OFFSET..OLD_DATA_BLOCK_OFFSET + DATA_BLOCK_SIZE].to_vec();

    let routing_ptr = u32::from_le_bytes(data_block[0..4].try_into().unwrap());
    anyhow::ensure!(
        routing_ptr == crate::patch::sh4::file_to_ram(ROUTING_TABLE_OFFSET),
        "데이터 블록의 라우팅 테이블 포인터 불일치: 0x{:08X}", routing_ptr
    );
    // 라우팅 테이블 포인터를 새 위치로 갱신
    let new_routing_ram = crate::patch::sh4::file_to_ram(RELOCATED_ROUTING_OFFSET);
    data_block[0..4].copy_from_slice(&new_routing_ram.to_le_bytes());

    bin[NEW_DATA_BLOCK_OFFSET..NEW_DATA_BLOCK_OFFSET + DATA_BLOCK_SIZE]
        .copy_from_slice(&data_block);

    println!("  라우팅 테이블: {} → {} 엔트리 → 0x{:06X} 이동",
        ROUTING_ORIGINAL_COUNT, ROUTING_EXTENDED_COUNT, RELOCATED_ROUTING_OFFSET);
    println!("  데이터 블록: 0x{:06X} → 0x{:06X}",
        OLD_DATA_BLOCK_OFFSET, NEW_DATA_BLOCK_OFFSET);
    println!("  스토리 영역: 0x{:06X}..0x{:06X} ({} bytes)",
        crate::story::STORY_START,
        crate::story::STORY_START + crate::story::STORY_REGION_SIZE,
        crate::story::STORY_REGION_SIZE);

    Ok(())
}
