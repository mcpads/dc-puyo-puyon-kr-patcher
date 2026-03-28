use super::*;
use crate::sh4::decode::decode;
use crate::sh4::instruction::{InstructionKind, Reg};

#[test]
fn known_opcodes() {
    assert_eq!(encode(&InstructionKind::Nop), 0x0009);
    assert_eq!(encode(&InstructionKind::Rts), 0x000B);
    assert_eq!(encode(&InstructionKind::MovReg { rm: Reg(12), rn: Reg(7) }), 0x67C3);
    assert_eq!(encode(&InstructionKind::MovImm { imm: 1, rn: Reg(0) }), 0xE001);
    assert_eq!(encode(&InstructionKind::AddImm { imm: -1, rn: Reg(15) }), 0x7FFF);
    assert_eq!(encode(&InstructionKind::StsLPr { rn: Reg(15) }), 0x4F22);
    assert_eq!(encode(&InstructionKind::LdsLPr { rm: Reg(15) }), 0x4F26);
    assert_eq!(encode(&InstructionKind::Jsr { rm: Reg(0) }), 0x400B);
    assert_eq!(encode(&InstructionKind::Jmp { rm: Reg(0) }), 0x402B);
    assert_eq!(encode(&InstructionKind::Shll { rn: Reg(2) }), 0x4200);
    assert_eq!(encode(&InstructionKind::Shll2 { rn: Reg(0) }), 0x4008);
    assert_eq!(encode(&InstructionKind::ExtuB { rm: Reg(3), rn: Reg(3) }), 0x633C);
    assert_eq!(encode(&InstructionKind::Bf { disp: 0 }), 0x8B00);
    assert_eq!(encode(&InstructionKind::Bt { disp: 5 }), 0x8905);
    assert_eq!(encode(&InstructionKind::Bra { disp: 0 }), 0xA000);
    assert_eq!(encode(&InstructionKind::MovLPcRel { disp: 10, rn: Reg(5) }), 0xD50A);
}

/// 전수 라운드트립: 0x0000~0xFFFF 전체 옵코드 공간.
/// decode 가능한 모든 옵코드에 대해 encode(decode(x).kind) == x 검증.
#[test]
fn roundtrip_all_decodable_opcodes() {
    let mut tested = 0u32;
    let mut failed = Vec::new();
    for opcode in 0u16..=0xFFFF {
        let inst = decode(opcode);
        if matches!(inst.kind, InstructionKind::Unknown { .. }) {
            continue;
        }
        let re_encoded = encode(&inst.kind);
        if re_encoded != opcode {
            failed.push((opcode, re_encoded));
        }
        tested += 1;
    }
    assert!(
        failed.is_empty(),
        "라운드트립 실패 {}개 (테스트 {}개 중): {:?}",
        failed.len(), tested, &failed[..failed.len().min(20)]
    );
    assert!(tested > 1000, "최소 1000개 이상 테스트되어야 함 (실제: {})", tested);
}
