use super::*;

#[test]
fn test_read_le() {
    let data = vec![0x78, 0x56, 0x34, 0x12];
    let region = MemoryRegion::new("test", 0x0C000000, data);
    assert_eq!(region.read_u32_le(0x0C000000), Some(0x12345678));
    assert_eq!(region.read_u16_le(0x0C000000), Some(0x5678));
}

#[test]
fn test_find_u32_le() {
    let mut data = vec![0u8; 16];
    data[4..8].copy_from_slice(&0x12345678u32.to_le_bytes());
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));
    let results = space.find_u32_le(0x12345678);
    assert_eq!(results, vec![0x0C000004]);
}
