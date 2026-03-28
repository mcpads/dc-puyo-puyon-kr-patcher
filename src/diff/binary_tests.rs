use super::*;
use crate::disasm::{AddressSpace, MemoryRegion};

#[test]
fn test_identical_bytes_no_chunks() {
    let a = vec![0x00, 0x11, 0x22, 0x33];
    let b = vec![0x00, 0x11, 0x22, 0x33];
    let result = compare_binaries(&a, &b, 8);
    assert_eq!(result.chunks.len(), 0);
    assert_eq!(result.total_changed_bytes, 0);
    assert_eq!(result.size_a, 4);
    assert_eq!(result.size_b, 4);
}

#[test]
fn test_single_byte_change() {
    let a = vec![0x00, 0x11, 0x22, 0x33];
    let b = vec![0x00, 0xFF, 0x22, 0x33];
    let result = compare_binaries(&a, &b, 8);
    assert_eq!(result.chunks.len(), 1);
    assert_eq!(result.chunks[0].file_offset, 1);
    assert_eq!(result.chunks[0].size, 1);
    assert_eq!(result.chunks[0].bytes_a, vec![0x11]);
    assert_eq!(result.chunks[0].bytes_b, vec![0xFF]);
    assert_eq!(result.chunks[0].dc_addr, 0x8C010001);
    assert_eq!(result.total_changed_bytes, 1);
}

#[test]
fn test_adjacent_changes_merge() {
    let a = vec![0x00u8; 20];
    let mut b = a.clone();
    b[2] = 0xFF;
    b[7] = 0xEE;
    let result = compare_binaries(&a, &b, 8);
    assert_eq!(result.chunks.len(), 1, "gap ≤ 8이면 병합");
    assert_eq!(result.chunks[0].file_offset, 2);
    assert_eq!(result.chunks[0].size, 6);
}

#[test]
fn test_distant_changes_separate() {
    let a = vec![0x00u8; 30];
    let mut b = a.clone();
    b[2] = 0xFF;
    b[13] = 0xEE;
    let result = compare_binaries(&a, &b, 8);
    assert_eq!(result.chunks.len(), 2, "gap > 8이면 별도 chunk");
    assert_eq!(result.chunks[0].file_offset, 2);
    assert_eq!(result.chunks[1].file_offset, 13);
}

#[test]
fn test_different_size_trailing_chunk() {
    let a = vec![0x00, 0x11, 0x22];
    let b = vec![0x00, 0x11, 0x22, 0xAA, 0xBB];
    let result = compare_binaries(&a, &b, 8);
    assert_eq!(result.size_a, 3);
    assert_eq!(result.size_b, 5);
    assert_eq!(result.chunks.len(), 1);
    assert_eq!(result.chunks[0].file_offset, 3);
    assert_eq!(result.chunks[0].size, 2);
    assert!(result.chunks[0].bytes_a.is_empty());
    assert_eq!(result.chunks[0].bytes_b, vec![0xAA, 0xBB]);
    assert_eq!(result.chunks[0].region_type, RegionType::Data);
}

#[test]
fn test_contiguous_changes() {
    let a = vec![0x00, 0x00, 0x00, 0x00];
    let b = vec![0xFF, 0xFF, 0xFF, 0xFF];
    let result = compare_binaries(&a, &b, 8);
    assert_eq!(result.chunks.len(), 1);
    assert_eq!(result.chunks[0].file_offset, 0);
    assert_eq!(result.chunks[0].size, 4);
    assert_eq!(result.total_changed_bytes, 4);
}

#[test]
fn test_empty_inputs() {
    let result = compare_binaries(&[], &[], 8);
    assert_eq!(result.chunks.len(), 0);
    assert_eq!(result.total_changed_bytes, 0);
}

#[test]
fn test_annotate_code_region() {
    // NOP(0x0009) 4개 = 8바이트 = 유효한 SH-4 코드
    let code: Vec<u8> = vec![0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00];
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x8C010000, code));

    let mut chunks = vec![DiffChunk {
        file_offset: 0,
        dc_addr: 0x8C010000,
        size: 8,
        region_type: RegionType::Data,
        region_label: None,
        bytes_a: vec![0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00],
        bytes_b: vec![0x0B, 0x00, 0x0B, 0x00, 0x0B, 0x00, 0x0B, 0x00],
    }];
    annotate_chunks(&mut chunks, &space);
    assert_eq!(chunks[0].region_type, RegionType::Code);
}

#[test]
fn test_annotate_data_region() {
    // 0xFFFF = Unknown 옵코드
    let data: Vec<u8> = vec![0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF];
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x8C010000, data));

    let mut chunks = vec![DiffChunk {
        file_offset: 0,
        dc_addr: 0x8C010000,
        size: 8,
        region_type: RegionType::Data,
        region_label: None,
        bytes_a: vec![0xFF; 8],
        bytes_b: vec![0x00; 8],
    }];
    annotate_chunks(&mut chunks, &space);
    assert_eq!(chunks[0].region_type, RegionType::Data);
}
