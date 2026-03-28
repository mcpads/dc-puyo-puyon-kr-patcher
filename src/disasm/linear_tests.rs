use super::*;
use crate::disasm::address::MemoryRegion;

#[test]
fn test_linear_disasm() {
    // NOP (0x0009) in LE = [0x09, 0x00]
    let data = vec![0x09, 0x00, 0x09, 0x00];
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));
    let lines = disassemble_linear(&space, 0x0C000000, 0x0C000004);
    assert_eq!(lines.len(), 2);
    assert_eq!(format!("{}", lines[0].instruction), "NOP");
}
