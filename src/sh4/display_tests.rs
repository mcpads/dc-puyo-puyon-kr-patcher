use super::super::decode::decode;

#[test]
fn test_display_nop() {
    assert_eq!(format!("{}", decode(0x0009)), "NOP");
}

#[test]
fn test_display_fadd() {
    assert_eq!(format!("{}", decode(0xF120)), "FADD    FR2,FR1");
}

#[test]
fn test_display_mov_imm() {
    assert_eq!(format!("{}", decode(0xE1FF)), "MOV     #-1,R1");
}
