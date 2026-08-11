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
    assert_eq!(lines[0].instruction_text(), "NOP");
}

#[test]
fn test_hardware_float_name_comes_from_typed_instruction() {
    let data = vec![0x2D, 0xF3]; // FLOAT FPUL,FR3
    let mut space = AddressSpace::new();
    space.add_region(MemoryRegion::new("test", 0x0C000000, data));
    let lines = disassemble_linear(&space, 0x0C000000, 0x0C000002);
    assert_eq!(lines[0].instruction_text(), "FLOAT   FPUL,FR3");
}
