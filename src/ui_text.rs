//! UI 텍스트 한글화 — 2바이트 JP 호환 모드.
//!
//! ## 전략: JP 렌더러 무수정 + 컨버터만 교체 + 1바이트 공백
//!
//! JP 렌더러(sub_8C0E3E00)는 2바이트 Shift-JIS 텍스트를 처리:
//! 1. text[R12], text[R12+1] 두 바이트를 읽어 스택에 저장
//! 2. text[R12] == 0x5C(\) 이면 이스케이프 처리 (\n, \0~\4)
//! 3. MOV.W로 16비트 값 → 컨버터(sub_8C0E3D80) 호출
//! 4. 컨버터 결과(슬롯) → UV 계산 → 쿼드 렌더링 (32×32px)
//! 5. R12 += 2, R9 += 1
//!
//! ## KO 변경: 2곳만
//!
//! 1. 컨버터(0x0D3D80): 22바이트 교체
//!    - EXTU.W R4,R0; 0x2020 체크(공백→-1); EXTU.B+DT(슬롯=low_byte-1)
//! 2. 이스케이프 체크(0x0D3E60): 4바이트 변경 → 코드 케이브(0x0D3EA8, 22바이트)
//!    - text[R12]==0x20이면 1바이트 공백 (X+=32, R12+=1)
//!    - text[R12]==0x5C이면 이스케이프 (JP 원본 그대로)
//!    - 그 외이면 2바이트 문자 렌더 (JP 원본 그대로)
//!
//! ## 인코딩
//!
//! - 한글/기호: [0x82, slot+1] (2바이트)
//! - 공백: [0x20] (1바이트 — 코드 케이브에서 처리)
//! - 이스케이프: [0x5C, code] (2바이트, JP 동일)
//! - null: 0x00 (1바이트)

use anyhow::{ensure, Result};

use crate::fontdraw::FontDrawEncoding;
use crate::sh4::encode_instruction;
use crate::sh4::Instruction::*;
use crate::sh4::{FloatRegister, Register};

// ============================================================
// 상수
// ============================================================

/// 기호 문자 → FONTDRAW 슬롯 매핑 (assets/ocr/FONTDRAW.txt 기준).
/// ★ FONTDRAW와 FONTNAZO의 보존행 내용이 다름! 반드시 FONTDRAW OCR 사용.
const SYMBOL_MAP: &[(char, u8)] = &[
    // row 10 (slots 160-175): 1234567890!"#$%&
    // 숫자 160-169는 encode_ko_string에서 별도 처리
    ('!', 170), ('！', 170),
    ('"', 171),
    ('#', 172),
    ('$', 173),
    ('%', 174),  // 주의: %s의 '%'(0x25)와 다름 — 여기는 전각/반각 기호
    ('&', 175),
    // row 11 (slots 176-191): ()?★☆♪○●×△□「」~。…
    ('(', 176), ('（', 176),
    (')', 177), ('）', 177),
    ('?', 178), ('？', 178),
    ('★', 179),
    ('☆', 180),
    ('♪', 181),
    ('○', 182), ('◯', 182),
    ('●', 183),
    ('×', 184),
    ('△', 185),
    ('□', 186),
    ('「', 187),
    ('」', 188),
    ('~', 189), ('～', 189),
    ('。', 190),
    ('…', 191), ('⋯', 191),
    // row 12+는 한글 (PINNED_SLOTS) — 기호 매핑 금지
];

/// MODE_KAN 보존 셀의 전각 영문/기호 → MODE_KAN cell 매핑.
/// slot = 256 + cell. [0x83, cell+1] 인코딩.
/// assets/ocr/MODE_KAN.txt 기반.
const MODE_KAN_SYMBOL_MAP: &[(char, u8)] = &[
    // A-B (row 7 col 0-1)
    ('Ａ', 112), ('Ｂ', 113),
    // C, X, Y (row 11 col 7-9)
    ('Ｃ', 183), ('Ｘ', 184), ('Ｙ', 185),
    // D-R (row 12 col 1-15)
    ('Ｄ', 193), ('Ｅ', 194), ('Ｆ', 195), ('Ｇ', 196), ('Ｈ', 197),
    ('Ｉ', 198), ('Ｊ', 199), ('Ｋ', 200), ('Ｌ', 201), ('Ｍ', 202),
    ('Ｎ', 203), ('Ｏ', 204), ('Ｐ', 205), ('Ｑ', 206), ('Ｒ', 207),
    // S-Z (row 13 col 0-5)
    ('Ｓ', 208), ('S', 208), ('Ｔ', 209), ('T', 209),
    ('Ｕ', 210), ('Ｖ', 211), ('Ｗ', 212), ('Ｚ', 213),
    // ◀▶ 화살표 (row 13 col 7-8)
    ('◀', 215), ('▶', 216),
    ('＜', 215), ('＞', 216),
];

/// JP UI 텍스트 영역 시작 (파일 오프셋)
pub(crate) const UI_TEXT_FILE: usize = 0x0F_6BE8;
/// JP UI 텍스트 영역 끝
pub(crate) const UI_TEXT_END: usize = 0x0F_7F84;

/// 컨버터 함수 위치 (파일 오프셋)
pub(crate) const CONVERTER_FUNC_FILE: usize = 0x0D_3D80;
pub(crate) const CONVERTER_FUNC_SIZE: usize = 0x3DE0 - 0x3D80; // 96바이트 (컨버터 44 + R5 cave 52)

/// 공백 핸들러 위치 (dead code pool, 0x0D3D70)
pub(crate) const SPACE_HANDLER_FILE: usize = 0x0D_3D70;
/// 공백 핸들러 크기 (바이트)
pub(crate) const SPACE_HANDLER_SIZE: usize = 10;

/// 이스케이프 체크 패치 위치 (렌더러 내부)
pub(crate) const ESCAPE_CHECK_FILE: usize = 0x0D_3E60;
/// 코드 케이브 위치 (렌더러 내 NOP 패딩 영역)
pub(crate) const CODE_CAVE_FILE: usize = 0x0D_3EA8;

/// 숫자 회전 루틴 위치 (dead code pool, FONTDRAW "1234567890" 순서 대응)
/// ASCII '0'-'9' → FONTDRAW slot 160-169 (1=160, 2=161, ..., 9=168, 0=169)
pub(crate) const DIGIT_ROTATE_FILE: usize = 0x0D_3D50;
pub(crate) const DIGIT_ROTATE_SIZE: usize = 16; // 8 instructions (BRA + delay slot NOP)

/// JP 폴백 라우터 위치 (dead code NOP 영역, 32B)
/// 렌더러 BSR → 이 라우터 → prefix 0x82/0x83이면 BRA KO, 아니면 BRA JP
/// tail call 방식: BRA로 진입 → sub-converter RTS → PR이 렌더러를 가리킴 → 직접 복귀
pub(crate) const JP_FALLBACK_FILE: usize = 0x0D_3C80;
pub(crate) const JP_FALLBACK_SIZE: usize = 32; // 16 instructions

/// 렌더러 내부 BSR 위치 — 원래 BSR sub_8C0E3D80(KO 컨버터) → JP 폴백 라우터로 변경
pub(crate) const RENDERER_BSR_FILE: usize = 0x0D_3EF0;

/// 원본 JP 한자 컨버터 (dead code에 무사)
/// R4 = 16-bit SJIS value, returns R0 = slot (< 256 → FONTDRAW, ≥ 256 → MODE_KAN)
#[allow(dead_code)] // 참조용 — JP 컨버터 주소 문서화
pub(crate) const JP_KANJI_CONVERTER: usize = 0x0D_3920;

// ============================================================
// 컨버터 패치 — 2바이트 JP 호환
// ============================================================

/// sub_8C0E3D80 — 2바이트 KO 문자→슬롯 변환기.
///
/// JP 렌더러(sub_8C0E3E00)가 스택 버퍼에 바이트를 스왑 저장:
///   첫째 텍스트 바이트 → SP+33(상위), 둘째 → SP+32(하위)
///   MOV.W @R10,R4 (LE) → R4 = 둘째바이트(low) | (첫째바이트(high) << 8)
///
/// 따라서 [0x82, X] → R4 = X | (0x82 << 8):
///   EXTU.B R4 = X (slot+1), SHLR8+EXTU.B = 0x82 (프리픽스)
///
/// fan-in: 1 (렌더러 내부 BSR 0x8C0E3EF0만)
/// 렌더러 slot 사용: row=slot/16, col=slot%16, UV=index×32
///   slot < 256 → tex 68 (FONTDRAW), slot >= 256 → tex 67 (MODE_KAN)
pub fn apply_converter_patch(bin: &mut [u8]) -> Result<()> {
    let r0 = Register::R0;
    let r3 = Register::R3;
    let r4 = Register::R4;

    ensure!(
        bin[CONVERTER_FUNC_FILE] == 0x18 && bin[CONVERTER_FUNC_FILE + 1] == 0xD3,
        "변환기 함수(0x{:06X}) JP 원본 바이트 불일치: {:02X}{:02X}",
        CONVERTER_FUNC_FILE, bin[CONVERTER_FUNC_FILE], bin[CONVERTER_FUNC_FILE + 1]
    );

    let mut code = Vec::with_capacity(CONVERTER_FUNC_SIZE);

    // 렌더러 스택 버퍼 바이트 스왑:
    //   텍스트 [0x82, X] → 스택 SP+33=0x82(첫째), SP+32=X(둘째)
    //   MOV.W @R10,R4 (LE) → R4 = X | (0x82 << 8)
    //   즉 low_byte = X (둘째 텍스트 바이트 = slot+1)
    //       high_byte = 0x82 (첫째 텍스트 바이트 = 프리픽스)
    //
    // [0x82, X] → slot = X-1        (FONTDRAW, 0-254)
    // [0x83, X] → slot = X-1 + 256  (MODE_KAN, 256-510)
    // [0x20, 0x20] → slot = -1      (공백)
    //
    // 알고리즘:
    //   1. u16 == 0x2020 → return -1
    //   2. R3 = low_byte(slot+1), R0 = high_byte(프리픽스)
    //   3. R0 == 0x83? (프리픽스 비교)
    //   4. R0 = R3 - 1 (base slot)
    //   5. 0x83이면 R0 += 256
    //   6. return R0

    // 0: EXTU.W R4,R0
    code.extend_from_slice(&encode_instruction(&ExtuW { rm: r4, rn: r0 }).to_le_bytes());
    // 2: MOV.W @(18,PC),R3 → 0x2020 리터럴 (offset 42)
    code.extend_from_slice(&encode_instruction(&MovWPcRel { disp: 18, rn: r3 }).to_le_bytes());
    // 4: CMP/EQ R3,R0
    code.extend_from_slice(&encode_instruction(&CmpEq { rm: r3, rn: r0 }).to_le_bytes());
    // 6: BT space(38)  disp=(38-6-4)/2=14
    code.extend_from_slice(&encode_instruction(&Bt { disp: 14 }).to_le_bytes());
    // 8: EXTU.B R4,R3 — R3 = low_byte = slot+1 (둘째 텍스트 바이트)
    code.extend_from_slice(&encode_instruction(&ExtuB { rm: r4, rn: r3 }).to_le_bytes());
    // 10: SHLR8 R4
    code.extend_from_slice(&encode_instruction(&Shlr8 { rn: r4 }).to_le_bytes());
    // 12: EXTU.B R4,R0 — R0 = high_byte = 프리픽스 (0x82 or 0x83, 첫째 텍스트 바이트)
    code.extend_from_slice(&encode_instruction(&ExtuB { rm: r4, rn: r0 }).to_le_bytes());
    // 14: MOV #-125,R4 — R4 = sign-ext 0x83
    code.extend_from_slice(&encode_instruction(&MovImm { imm: -125, rn: r4 }).to_le_bytes());
    // 16: EXTU.B R4,R4 — R4 = 0x83
    code.extend_from_slice(&encode_instruction(&ExtuB { rm: r4, rn: r4 }).to_le_bytes());
    // 18: CMP/EQ R4,R0 — T = (프리픽스 == 0x83)? R0=프리픽스, R4=0x83
    code.extend_from_slice(&encode_instruction(&CmpEq { rm: r4, rn: r0 }).to_le_bytes());
    // 20: MOV R3,R0 — R0 = slot+1 (R3에서 복사, T 보존)
    code.extend_from_slice(&encode_instruction(&MovReg { rm: r3, rn: r0 }).to_le_bytes());
    // 22: ADD #-1,R0 — R0 = slot (DT는 T를 덮어쓰므로 사용 불가)
    code.extend_from_slice(&encode_instruction(&AddImm { imm: -1, rn: r0 }).to_le_bytes());
    // 24: BF rts_normal(34)  disp=(34-24-4)/2=3
    code.extend_from_slice(&encode_instruction(&Bf { disp: 3 }).to_le_bytes());
    // — 0x83 경로: slot + 256 —
    // 26: MOV #1,R3
    code.extend_from_slice(&encode_instruction(&MovImm { imm: 1, rn: r3 }).to_le_bytes());
    // 28: SHLL8 R3 — R3 = 256
    code.extend_from_slice(&encode_instruction(&Shll8 { rn: r3 }).to_le_bytes());
    // 30: RTS
    code.extend_from_slice(&encode_instruction(&Rts).to_le_bytes());
    // 32: ADD R3,R0 — delay: R0 = slot + 256
    code.extend_from_slice(&encode_instruction(&Add { rm: r3, rn: r0 }).to_le_bytes());
    // — 0x82 경로 —
    // 34: RTS (rts_normal)
    code.extend_from_slice(&encode_instruction(&Rts).to_le_bytes());
    // 36: NOP (delay)
    code.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());
    // — 공백 —
    // 38: RTS (space)
    code.extend_from_slice(&encode_instruction(&Rts).to_le_bytes());
    // 40: MOV #-1,R0 (delay)
    code.extend_from_slice(&encode_instruction(&MovImm { imm: -1, rn: r0 }).to_le_bytes());
    // 42: .word 0x2020 (리터럴)
    code.extend_from_slice(&0x2020u16.to_le_bytes());

    // NOP 패딩
    while code.len() < CONVERTER_FUNC_SIZE {
        code.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());
    }

    bin[CONVERTER_FUNC_FILE..CONVERTER_FUNC_FILE + code.len()]
        .copy_from_slice(&code);

    Ok(())
}

// ============================================================
// 1바이트 공백 코드 케이브 + R5 정확 계산
// ============================================================

/// R5 계산 케이브 위치 (컨버터 뒤 dead code 영역, 0x0D3DAC부터)
pub(crate) const R5_CAVE_FILE: usize = 0x0D_3DAC;
/// R5 저장 위치 (렌더러 셋업)
pub(crate) const R5_STORE_FILE: usize = 0x0D_3E28;
/// 이스케이프 체크 패치 크기 (바이트)
pub(crate) const ESCAPE_CHECK_SIZE: usize = 6;
/// 코드 케이브 크기 (바이트)
pub(crate) const CODE_CAVE_SIZE: usize = 24; // 0x3EA8~0x3EC0 (리터럴풀 0x3EC0 직전까지)

/// 렌더러에 1바이트 공백(0x20) 처리 + 정확한 R5 계산을 추가.
///
/// 변경 사이트 3곳:
/// 1. 0x0D3E28 → 0x0D3D96: R5를 텍스트 직접 순회로 정확 계산 (42바이트 케이브)
/// 2. 0x0D3E60 → 0x0D3EA8: 이스케이프 체크 + 공백 분기
/// 3. 0x0D3EA8: NOP 영역 → 공백+이스케이프 분기 (22바이트 케이브)
pub fn apply_space_patch(bin: &mut [u8]) -> Result<()> {
    let r0 = Register::R0;
    let r1 = Register::R1;
    let r3 = Register::R3;
    let r12 = Register::R12;
    let r13 = Register::R13;

    // ── 0. R5 정확 계산 (0x0D3E28 → 0x0D3D96) ──
    //
    // 호출자가 R5 = ceil(strlen/2)로 설정 — 1바이트 공백 때문에 부정확.
    // 텍스트를 직접 순회하여 실제 iteration 수를 계산.
    //   0x00 → 종료, 0x20 → 1바이트(공백), 그 외 → 2바이트(문자/이스케이프)
    //
    // 레지스터: R0(오프셋), R1(백업), R3(카운트), R4(텍스트 포인터)
    // R0 보존 필요: MOVA 결과(0x3E20)가 R0에 있음 → push/pop.
    {
        let jp_store = 0x1F52u16.to_le_bytes(); // MOV.L R5,@(8,R15)
        ensure!(
            bin[R5_STORE_FILE] == jp_store[0] && bin[R5_STORE_FILE + 1] == jp_store[1],
            "R5 저장(0x{:06X}) JP 바이트 불일치: {:02X}{:02X}",
            R5_STORE_FILE, bin[R5_STORE_FILE], bin[R5_STORE_FILE + 1]
        );
        ensure!(
            bin[R5_CAVE_FILE] == 0x09 && bin[R5_CAVE_FILE + 1] == 0x00,
            "R5 케이브(0x{:06X}) NOP 영역이 아님: {:02X}{:02X}",
            R5_CAVE_FILE, bin[R5_CAVE_FILE], bin[R5_CAVE_FILE + 1]
        );

        // 0x3E28: BRA → 0x3DAC (R5 cave)
        bin[R5_STORE_FILE..R5_STORE_FILE + 2]
            .copy_from_slice(&encode_instruction(&Bra { disp: -64 }).to_le_bytes());
        // delay slot: 0x3E2A의 MOV #0,R14 (JP 원본 유지)

        let mut cave = Vec::new();
        // offset 0: MOV.L R0,@-R15 (R0 save)
        cave.extend_from_slice(&encode_instruction(&MovLStorePreDec { rm: r0, rn: Register::R15 }).to_le_bytes());
        // offset 2: MOV #0,R0 (offset = 0)
        cave.extend_from_slice(&encode_instruction(&MovImm { imm: 0, rn: r0 }).to_le_bytes());
        // offset 4: MOV #0,R3 (count = 0)
        cave.extend_from_slice(&encode_instruction(&MovImm { imm: 0, rn: r3 }).to_le_bytes());
        // loop: (offset 6)
        // 분기: 0x00→done, 0x5C→2byte, >=0x80→2byte, <0x80→1byte
        cave.extend_from_slice(&encode_instruction(&MovReg { rm: r0, rn: r1 }).to_le_bytes());        // 6: MOV R0,R1 (save offset)
        cave.extend_from_slice(&encode_instruction(&MovBR0LoadIndexed { rm: Register::R4, rn: r0 }).to_le_bytes()); // 8: MOV.B @(R0,R4),R0
        cave.extend_from_slice(&encode_instruction(&ExtuB { rm: r0, rn: r0 }).to_le_bytes());         // 10: EXTU.B R0,R0
        cave.extend_from_slice(&encode_instruction(&Tst { rm: r0, rn: r0 }).to_le_bytes());           // 12: TST R0,R0
        cave.extend_from_slice(&encode_instruction(&Bt { disp: 13 }).to_le_bytes());                  // 14: BT → done(44) disp=13
        cave.extend_from_slice(&encode_instruction(&CmpEqImm { imm: 0x5C }).to_le_bytes());           // 16: CMP/EQ #0x5C
        cave.extend_from_slice(&encode_instruction(&Bt { disp: 6 }).to_le_bytes());                   // 18: BT → escape(34) disp=6
        // byte >= 0x80 판별: ADD #-128 → CMP/PZ (byte-128 >= 0 ↔ byte >= 128)
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: -128, rn: r0 }).to_le_bytes()); // 20: ADD #-128,R0
        cave.extend_from_slice(&encode_instruction(&CmpPz { rn: r0 }).to_le_bytes());                 // 22: CMP/PZ R0 (T = byte>=128)
        cave.extend_from_slice(&encode_instruction(&MovReg { rm: r1, rn: r0 }).to_le_bytes());        // 24: MOV R1,R0 (restore offset)
        cave.extend_from_slice(&encode_instruction(&Bt { disp: 3 }).to_le_bytes());                   // 26: BT → two_byte(36) disp=3
        // 1-byte (space/ASCII): offset += 1
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: 1, rn: r0 }).to_le_bytes());        // 28: ADD #1,R0
        cave.extend_from_slice(&encode_instruction(&Bra { disp: -14 }).to_le_bytes());                // 30: BRA → loop(6) disp=-14
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: 1, rn: r3 }).to_le_bytes());        // 32: ADD #1,R3 (delay)
        // escape: restore offset then fall through to two_byte
        cave.extend_from_slice(&encode_instruction(&MovReg { rm: r1, rn: r0 }).to_le_bytes());        // 34: MOV R1,R0
        // two_byte: offset += 2
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: 2, rn: r0 }).to_le_bytes());        // 36: ADD #2,R0
        cave.extend_from_slice(&encode_instruction(&Bra { disp: -18 }).to_le_bytes());                // 38: BRA → loop(6) disp=-18
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: 1, rn: r3 }).to_le_bytes());        // 40: ADD #1,R3 (delay)
        cave.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());                              // 42: NOP
        // done: (offset 44)
        cave.extend_from_slice(&encode_instruction(&MovLDispStore { disp: 3, rm: r3, rn: Register::R15 }).to_le_bytes()); // 44: MOV.L R3,@(12,R15)
        cave.extend_from_slice(&encode_instruction(&MovLLoadPostInc { rm: Register::R15, rn: r0 }).to_le_bytes()); // 46: MOV.L @R15+,R0
        // BRA → 0x3E2C. PC=0x3DAC+48=0x3DDC. disp=(0x3E2C-0x3DE0)/2=38
        cave.extend_from_slice(&encode_instruction(&Bra { disp: 38 }).to_le_bytes());                 // 48: BRA → 0x3E2C disp=38
        cave.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());                              // 50: NOP

        assert_eq!(cave.len(), 52, "R5 케이브 크기 불일치: {}", cave.len());
        bin[R5_CAVE_FILE..R5_CAVE_FILE + cave.len()].copy_from_slice(&cave);
    }

    // ── 1. 이스케이프 체크 리다이렉트 (0x0D3E60, 6바이트) ──
    {
        let jp_extu = encode_instruction(&ExtuB { rm: r0, rn: r0 }).to_le_bytes();
        ensure!(
            bin[ESCAPE_CHECK_FILE] == jp_extu[0] && bin[ESCAPE_CHECK_FILE + 1] == jp_extu[1],
            "이스케이프 체크(0x{:06X}) JP 바이트 불일치: {:02X}{:02X}",
            ESCAPE_CHECK_FILE, bin[ESCAPE_CHECK_FILE], bin[ESCAPE_CHECK_FILE + 1]
        );
        let bra_instr = encode_instruction(&Bra { disp: 34 }).to_le_bytes();  // → 0x3EA8
        let extu_instr = encode_instruction(&ExtuB { rm: r0, rn: r0 }).to_le_bytes();
        let nop_instr = encode_instruction(&Nop).to_le_bytes();
        bin[ESCAPE_CHECK_FILE..ESCAPE_CHECK_FILE + 2].copy_from_slice(&bra_instr);
        bin[ESCAPE_CHECK_FILE + 2..ESCAPE_CHECK_FILE + 4].copy_from_slice(&extu_instr);
        bin[ESCAPE_CHECK_FILE + 4..ESCAPE_CHECK_FILE + 6].copy_from_slice(&nop_instr);
    }

    // ── 2. 공백+이스케이프+ASCII 분기 코드 케이브 (0x0D3EA8, 30바이트) ──
    //
    // R0 = text[R12] (현재 바이트)
    // 분기:
    //   0x5C → 이스케이프 (2바이트, JP 경로)
    //   0x80+ → 2바이트 KO 문자 (0x3EE2)
    //   0x20 → 1바이트 공백
    //   그 외 (0x21-0x7F) → 1바이트 ASCII (sprintf %s 결과)
    //     ASCII '0'-'9' → FONTNAZO 슬롯 160-169
    {
        ensure!(
            bin[CODE_CAVE_FILE] == 0x00 || bin[CODE_CAVE_FILE] == 0x09,
            "코드 케이브(0x{:06X}) NOP 영역이 아님: {:02X}",
            CODE_CAVE_FILE, bin[CODE_CAVE_FILE]
        );
        // Space handler를 dead code pool(0x0D3D70)에 배치
        {
            let mut sp = Vec::new();
            sp.extend_from_slice(&encode_instruction(&Fadd { frm: FloatRegister::new(15).expect("valid SH-4 float register"), frn: FloatRegister::new(14).expect("valid SH-4 float register") }).to_le_bytes()); // 0: FADD FR15,FR14
            sp.extend_from_slice(&encode_instruction(&AddImm { imm: 1, rn: r13 }).to_le_bytes());            // 2: ADD #1,R13
            sp.extend_from_slice(&encode_instruction(&AddImm { imm: 1, rn: r12 }).to_le_bytes());            // 4: ADD #1,R12
            // 6: BRA → 0x3F5E  PC=0x3D76, disp=(0x3F5E-0x3D7A)/2=484/2=242
            sp.extend_from_slice(&encode_instruction(&Bra { disp: 242 }).to_le_bytes());
            sp.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());                                    // 8: NOP (delay)
            bin[SPACE_HANDLER_FILE..SPACE_HANDLER_FILE + sp.len()].copy_from_slice(&sp);
        }

        // Code cave: 24바이트 (0x3EA8~0x3EC0, 리터럴풀 직전)
        // 0x5C→JP escape(BT 0x3E66), ≥0x80→2byte(BT 0x3EE2),
        // 0x20→space(BRA 0x3D70), fall-through→ASCII
        let mut cave = Vec::new();
        // 0: CMP/EQ #0x5C
        cave.extend_from_slice(&encode_instruction(&CmpEqImm { imm: 0x5C }).to_le_bytes());
        // 2: BT → 0x3E66  PC=0x3EAA, disp=(0x3E66-0x3EAE)/2=-36
        cave.extend_from_slice(&encode_instruction(&Bt { disp: -36 }).to_le_bytes());
        // 4: MOV #-128,R1
        cave.extend_from_slice(&encode_instruction(&MovImm { imm: -128, rn: r1 }).to_le_bytes());
        // 6: EXTU.B R1,R1
        cave.extend_from_slice(&encode_instruction(&ExtuB { rm: r1, rn: r1 }).to_le_bytes());
        // 8: CMP/HS R1,R0
        cave.extend_from_slice(&encode_instruction(&CmpHs { rm: r1, rn: r0 }).to_le_bytes());
        // 10: BT → 0x3EE2 (2-byte handler)  disp=(0x3EE2-0x3EB6)/2=22
        //     2-byte handler 내부 BSR이 JP 폴백 라우터를 경유하여 0x82/0x83 분기
        cave.extend_from_slice(&encode_instruction(&Bt { disp: 22 }).to_le_bytes());
        // 12: CMP/EQ #0x20
        cave.extend_from_slice(&encode_instruction(&CmpEqImm { imm: 0x20 }).to_le_bytes());
        // 14: BF → ASCII(18)  disp=(18-14-4)/2=0
        cave.extend_from_slice(&encode_instruction(&Bf { disp: 0 }).to_le_bytes());
        // 16: BRA → space(0x3D70)  PC=0x3EB8, disp=(0x3D70-0x3EBC)/2=-166
        cave.extend_from_slice(&encode_instruction(&Bra { disp: -166 }).to_le_bytes());
        // — ASCII 1-byte handler —
        // instruction 16(BRA→space)의 delay slot = instruction 18.
        // space 경로는 R0을 사용하지 않으므로 ADD 변경은 space에 무해.
        // ASCII BRA의 delay slot에 ADD #-1,R12를 배치하여 리터럴풀 실행 방지.
        //
        // FONTDRAW row 11 = "1234567890" → slot 160='1', 169='0'
        // ASCII '0'-'9' 회전 매핑: digit_routine(dead code)에서 처리.
        // 18: ADD #-48,R0  (R0 = ascii - 0x30 = digit 0-9; space delay slot에 무해)
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: -48, rn: r0 }).to_le_bytes());
        // 20: BRA → digit_rotate(0x3D50)  PC=0x3EBC, disp=(0x3D50-0x3EC0)/2=-184
        cave.extend_from_slice(&encode_instruction(&Bra { disp: -184 }).to_le_bytes());
        // 22: ADD #-1,R12  (delay slot: R12 -= 1, 정상 경로 ADD #2와 합산 → net +1)
        cave.extend_from_slice(&encode_instruction(&AddImm { imm: -1, rn: r12 }).to_le_bytes());
        assert_eq!(cave.len(), 24);
        bin[CODE_CAVE_FILE..CODE_CAVE_FILE + cave.len()].copy_from_slice(&cave);
    }

    // ── 3. 숫자 회전 루틴 (0x0D3D50, 14바이트) ──
    //
    // FONTDRAW row 11 = "1234567890" → '0'은 slot 169, '1'-'9'은 slot 160-168
    // R0 = digit (0-9, already subtracted 0x30 in code cave)
    // Result: R0 = FONTDRAW slot (160-169)
    {
        ensure!(
            bin[DIGIT_ROTATE_FILE] == 0x00 || bin[DIGIT_ROTATE_FILE] == 0x09,
            "숫자 회전 루틴(0x{:06X}) 영역이 free가 아님: {:02X}",
            DIGIT_ROTATE_FILE, bin[DIGIT_ROTATE_FILE]
        );
        let mut dr = Vec::new();
        // 0: TST R0,R0  — digit == 0 ?
        dr.extend_from_slice(&encode_instruction(&Tst { rm: r0, rn: r0 }).to_le_bytes());
        // 2: BF → not_zero (offset 6)  disp=(6-2-4)/2=0
        dr.extend_from_slice(&encode_instruction(&Bf { disp: 0 }).to_le_bytes());
        // 4: ADD #10,R0  — 0 → 10
        dr.extend_from_slice(&encode_instruction(&AddImm { imm: 10, rn: r0 }).to_le_bytes());
        // not_zero:
        // 6: ADD #-1,R0  — 10→9, 1→0, ..., 9→8
        dr.extend_from_slice(&encode_instruction(&AddImm { imm: -1, rn: r0 }).to_le_bytes());
        // 8: ADD #127,R0  — +127
        dr.extend_from_slice(&encode_instruction(&AddImm { imm: 127, rn: r0 }).to_le_bytes());
        // 10: ADD #33,R0  — +33, 합산 +160 → slot = 160 + rotated_digit
        dr.extend_from_slice(&encode_instruction(&AddImm { imm: 33, rn: r0 }).to_le_bytes());
        // 12: BRA → rendering(0x3EF4)  PC=0x3D5C, disp=(0x3EF4-0x3D60)/2=202
        //     (R12 보정은 이미 code cave delay slot에서 완료)
        dr.extend_from_slice(&encode_instruction(&Bra { disp: 202 }).to_le_bytes());
        // 14: NOP (delay slot)
        dr.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());
        assert_eq!(dr.len(), DIGIT_ROTATE_SIZE);
        bin[DIGIT_ROTATE_FILE..DIGIT_ROTATE_FILE + dr.len()].copy_from_slice(&dr);
    }

    // ── 4. JP 폴백 라우터 (0x0D3C80, 32바이트) ──
    //
    // Tail call 방식: 렌더러 BSR → fallback → BRA(sub-converter)
    // sub-converter RTS → PR이 렌더러를 가리킴 → 직접 복귀 (STS.L/LDS.L PR 불필요!)
    //
    // prefix 0x82/0x83 → BRA KO 컨버터(0x3D80)
    // 그 외 ≥0x80     → BRA JP 한자 컨버터(0x3926, dead code에 원본 무사)
    // 버튼설정 1P/SP/↶↷ 등 Shift-JIS 한자를 게임이 런타임에 쓰는 경우 정상 처리.
    {
        let r0 = Register::R0;
        let r1 = Register::R1;
        let r4 = Register::R4;
        ensure!(
            bin[JP_FALLBACK_FILE] == 0x00 || bin[JP_FALLBACK_FILE] == 0x09,
            "JP 폴백 라우터(0x{:06X}) 영역이 free가 아님: {:02X}",
            JP_FALLBACK_FILE, bin[JP_FALLBACK_FILE]
        );
        let mut fb = Vec::new();
        // 0: MOV R4,R0
        fb.extend_from_slice(&encode_instruction(&MovReg { rm: r4, rn: r0 }).to_le_bytes());
        // 2: SHLR8 R0
        fb.extend_from_slice(&encode_instruction(&Shlr8 { rn: r0 }).to_le_bytes());
        // 4: EXTU.B R0,R0  → R0 = prefix byte
        fb.extend_from_slice(&encode_instruction(&ExtuB { rm: r0, rn: r0 }).to_le_bytes());
        // 6: MOV #-126,R1
        fb.extend_from_slice(&encode_instruction(&MovImm { imm: -126, rn: r1 }).to_le_bytes());
        // 8: EXTU.B R1,R1  → R1 = 0x82
        fb.extend_from_slice(&encode_instruction(&ExtuB { rm: r1, rn: r1 }).to_le_bytes());
        // 10: CMP/EQ R1,R0  → prefix == 0x82?
        fb.extend_from_slice(&encode_instruction(&CmpEq { rm: r1, rn: r0 }).to_le_bytes());
        // 12: BT ko_jmp(24)  disp=(24-16)/2=4
        fb.extend_from_slice(&encode_instruction(&Bt { disp: 4 }).to_le_bytes());
        // 14: ADD #1,R1  → R1 = 0x83
        fb.extend_from_slice(&encode_instruction(&AddImm { imm: 1, rn: r1 }).to_le_bytes());
        // 16: CMP/EQ R1,R0  → prefix == 0x83?
        fb.extend_from_slice(&encode_instruction(&CmpEq { rm: r1, rn: r0 }).to_le_bytes());
        // 18: BT ko_jmp(24)  disp=(24-22)/2=1
        fb.extend_from_slice(&encode_instruction(&Bt { disp: 1 }).to_le_bytes());
        // — JP 경로 → tail call JP 한자 컨버터 —
        // 20: BRA jp_jmp(28)  disp=(28-24)/2=2
        fb.extend_from_slice(&encode_instruction(&Bra { disp: 2 }).to_le_bytes());
        // 22: NOP (delay slot of BRA at 20)
        fb.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());
        // — ko_jmp: tail call KO 컨버터 —
        // 24: BRA ko_converter(0x3D80)  PC=DC(0x3C80+24)=0x3C98
        //     disp=(0x3D80-(0x3C98+4))/2 = 0xE4/2 = 114
        fb.extend_from_slice(&encode_instruction(&Bra { disp: 114 }).to_le_bytes());
        // 26: NOP (delay slot)
        fb.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());
        // — jp_jmp: tail call JP 한자 컨버터 —
        // 28: BRA jp_kanji(0x3920)  PC=DC(0x3C80+28)=0x3C9C
        //     disp=(0x3920-(0x3C9C+4))/2 = (-0x380)/2 = -448
        fb.extend_from_slice(&encode_instruction(&Bra { disp: -448 }).to_le_bytes());
        // 30: NOP (delay slot)
        fb.extend_from_slice(&encode_instruction(&Nop).to_le_bytes());

        assert_eq!(fb.len(), JP_FALLBACK_SIZE, "JP 폴백 라우터 크기 불일치: {}", fb.len());
        bin[JP_FALLBACK_FILE..JP_FALLBACK_FILE + fb.len()].copy_from_slice(&fb);
    }

    // ── 5. 렌더러 BSR 리디렉트 (0x0D3EF0) ──
    //
    // 원래: BSR sub_8C0E3D80 (KO 컨버터 직접 호출)
    // 변경: BSR JP 폴백 라우터(0x3C80) → prefix 체크 후 KO/JP tail call 분기
    {
        let original_bsr = encode_instruction(&Bsr { disp: -186 }).to_le_bytes();
        ensure!(
            bin[RENDERER_BSR_FILE] == original_bsr[0] && bin[RENDERER_BSR_FILE + 1] == original_bsr[1],
            "렌더러 BSR(0x{:06X}) 바이트 불일치: {:02X}{:02X} (expected {:02X}{:02X})",
            RENDERER_BSR_FILE, bin[RENDERER_BSR_FILE], bin[RENDERER_BSR_FILE + 1],
            original_bsr[0], original_bsr[1]
        );
        // BSR → 0x3C80  PC=0x3EF0, disp=(0x3C80-(0x3EF0+4))/2 = (-0x274)/2 = -314
        let new_bsr = encode_instruction(&Bsr { disp: -314 }).to_le_bytes();
        bin[RENDERER_BSR_FILE..RENDERER_BSR_FILE + 2].copy_from_slice(&new_bsr);
    }

    Ok(())

}

// ============================================================
// 버튼설정 데이터 패치 — SJIS → KO MODE_KAN 인코딩
// ============================================================

/// 버튼 할당 데이터 테이블 (1ST_READ.BIN 0x1226D8, 12엔트리 × 12바이트)
/// SJIS ◀ＡＢＹ▶ 등을 KO MODE_KAN 인코딩으로 변환.
const BUTTON_TABLE_FILE: usize = 0x12_26D8;
const BUTTON_ENTRY_SIZE: usize = 12;
const BUTTON_ENTRY_COUNT: usize = 12;

/// SJIS → KO 2바이트 치환 맵 (버튼 설정 관련 전체)
const SJIS_TO_KO: &[([u8; 2], [u8; 2])] = &[
    // 화살표
    ([0x81, 0x83], [0x83, 0xD8]),   // ◀ → MODE_KAN cell 215
    ([0x81, 0x84], [0x83, 0xD9]),   // ▶ → MODE_KAN cell 216
    // 전각 버튼 문자 (SJIS 0x82XX → KO MODE_KAN)
    ([0x82, 0x60], [0x83, 0x71]),   // Ａ → MODE_KAN cell 112
    ([0x82, 0x61], [0x83, 0x72]),   // Ｂ → MODE_KAN cell 113
    ([0x82, 0x62], [0x83, 0xB8]),   // Ｃ → MODE_KAN cell 183
    ([0x82, 0x77], [0x83, 0xB9]),   // Ｘ → MODE_KAN cell 184
    ([0x82, 0x78], [0x83, 0xBA]),   // Ｙ → MODE_KAN cell 185
    // 아이콘 식별자 (SJIS 그리스 문자 → KO MODE_KAN 아이콘)
    ([0x83, 0xC1], [0x83, 0xBB]),   // α → ↶ (반시계) cell 186
    ([0x83, 0xC2], [0x83, 0xBC]),   // β → ↷ (시계)   cell 187
    ([0x83, 0xC3], [0x83, 0xBD]),   // ε → [1P]       cell 188
    ([0x83, 0xC4], [0x83, 0xBE]),   // ζ → [2P]       cell 189
    ([0x83, 0xC5], [0x83, 0xBF]),   // η → [3P]       cell 190
    ([0x83, 0xC6], [0x83, 0xC0]),   // θ → [4P]       cell 191
    ([0x83, 0xC7], [0x83, 0xC1]),   // κ → [SP]       cell 192
];

/// 버튼 아이콘 데이터 영역 (UI 텍스트 내 ε/ζ/η/θ + αβκ 헤더)
/// 0x0F79B5~0x0F79D3 (약 30바이트)
const BUTTON_ICON_START: usize = 0x0F_79B5;
const BUTTON_ICON_END: usize = 0x0F_79D4;

/// 바이너리 영역에서 SJIS 2바이트 쌍을 KO MODE_KAN으로 치환.
fn replace_sjis_pairs(bin: &mut [u8], start: usize, end: usize) -> usize {
    let mut patched = 0;
    let mut pos = start;
    while pos + 1 < end {
        let pair = [bin[pos], bin[pos + 1]];
        if pair == [0x20, 0x20] {
            bin[pos] = 0x82;
            bin[pos + 1] = 0x01; // FONTDRAW blank slot 0
            patched += 1;
            pos += 2;
        } else if let Some((_, ko)) = SJIS_TO_KO.iter().find(|(sjis, _)| *sjis == pair) {
            bin[pos] = ko[0];
            bin[pos + 1] = ko[1];
            patched += 1;
            pos += 2;
        } else {
            pos += 1;
        }
    }
    patched
}

/// 버튼설정 관련 SJIS 데이터를 KO MODE_KAN 인코딩으로 변환.
/// - 버튼 할당 테이블 (0x1226D8, 12×12B): ◀ＡＢＹ▶ 등
/// - 아이콘 데이터 (0x0F79B5~D4): 1P/2P/3P/4P/SP/↶/↷ 아이콘 식별자
pub fn patch_button_labels(bin: &mut [u8]) -> Result<()> {
    let mut total = 0;
    // 1. 버튼 할당 테이블
    let table_end = BUTTON_TABLE_FILE + BUTTON_ENTRY_COUNT * BUTTON_ENTRY_SIZE;
    total += replace_sjis_pairs(bin, BUTTON_TABLE_FILE, table_end);
    // 2. 아이콘 식별자 (UI 텍스트 영역 내)
    total += replace_sjis_pairs(bin, BUTTON_ICON_START, BUTTON_ICON_END);
    println!("  버튼설정 데이터: {total}개 SJIS→KO 치환");
    Ok(())
}

// ============================================================
// KO 인코딩 — 2바이트 + 1바이트 공백
// ============================================================

/// 2바이트 KO 인코딩: 문자열 → 바이트열.
///
/// - 한글/기호: [0x82, slot+1] (2바이트, high byte 0x82 ≠ 0x5C이므로 이스케이프 충돌 없음)
/// - 공백: [0x20] (1바이트, 코드 케이브에서 처리)
/// - 이스케이프(\n, \1, \0 등): [0x5C, code] (2바이트, JP 동일)
/// - %s 포맷: [0x25, 0x73] (2바이트, JP 동일)
/// - null: 0x00 (1바이트)
pub fn encode_ko_string(text: &str, encoding: &FontDrawEncoding) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() * 2);
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];

        match ch {
            '\0' => bytes.push(0x00),
            // JSON "\\n" → 파싱 후 '\' + 'n' → 첫 문자 '\\'가 여기 매치
            // 다음 문자(n, 0-4)는 아래 ASCII 경로에서 처리
            '\\' => {
                bytes.push(0x5C);
                // 다음 문자를 이스케이프 코드로 (n, 0, 1, 2, 3, 4)
                if i + 1 < chars.len() {
                    let code = chars[i + 1];
                    bytes.push(code as u8);
                    i += 2;
                    continue;
                }
            }
            '%' if i + 1 < chars.len() && chars[i + 1] == 's' => {
                bytes.push(0x25); // %
                bytes.push(0x73); // s
                i += 2;
                continue;
            }
            ' ' | '　' => {
                bytes.push(0x20); // 1바이트 공백
            }
            '０'..='９' => {
                let digit = ch as u32 - '０' as u32;
                // FONTDRAW row 11: "1234567890" → slot 160='1', 169='0'
                let slot = 160 + ((digit + 9) % 10) as u8;
                bytes.push(0x82);
                bytes.push(slot + 1);
            }
            '0'..='9' => {
                let digit = ch as u32 - '0' as u32;
                // FONTDRAW row 11: "1234567890" → slot 160='1', 169='0'
                let slot = 160 + ((digit + 9) % 10) as u8;
                bytes.push(0x82);
                bytes.push(slot + 1);
            }
            other => {
                if let Some(&(_, slot)) = SYMBOL_MAP.iter().find(|&&(c, _)| c == other) {
                    bytes.push(0x82);
                    bytes.push(slot + 1);
                } else if ('\u{AC00}'..='\u{D7A3}').contains(&other) {
                    let slot = *encoding.char_to_slot.get(&other)
                        .ok_or_else(|| anyhow::anyhow!("FONTNAZO/MODE_KAN에 없는 한글: '{}'", other))?;
                    if slot < 256 {
                        bytes.push(0x82);
                        bytes.push(slot as u8 + 1);
                    } else {
                        bytes.push(0x83); // MODE_KAN 경로
                        let mk_slot = (slot - 256) as u8;
                        bytes.push(mk_slot.wrapping_add(1));
                    }
                } else if let Some(&(_, cell)) = MODE_KAN_SYMBOL_MAP.iter().find(|&&(c, _)| c == other) {
                    // MODE_KAN 보존 셀의 전각 영문/기호 (tex 67, slot >= 256)
                    bytes.push(0x83);
                    bytes.push(cell + 1);
                } else {
                    // 기타 문자 — 무시 (2바이트 모드에서 1바이트 ASCII는 정렬 깨짐)
                    bytes.push(0x82);
                    bytes.push(0x01); // slot 0 (blank)
                }
            }
        }

        i += 1;
    }

    bytes.push(0x00);
    Ok(bytes)
}

// ============================================================
// UI 텍스트 기록
// ============================================================

/// 오프셋 위치의 선행 FF 패딩을 건너뛴 실제 텍스트 시작 위치를 반환.
fn skip_ff_padding(bin: &[u8], offset: usize) -> usize {
    let mut pos = offset;
    while pos < bin.len() && bin[pos] == 0xFF {
        pos += 1;
    }
    pos
}

/// UI 텍스트 데이터를 원본 오프셋 위치에 덮어쓰기.
///
/// - FF 패딩 자동 스킵 (게임 포인터는 FF 이후를 가리킴)
/// - 기록 후 원본 JP NUL 위치까지만 0x00으로 클리어 (stale JP 바이트 제거)
///   ※ 다음 엔트리까지 전부 클리어하면 엔트리 사이 게임 데이터 파괴됨
///   (예: 0x0F7A34 대전수 인덱스 테이블)
/// - 오버플로우 시 경고 출력 + 스킵
pub fn write_ui_texts(
    bin: &mut [u8],
    encoded_texts: &[(usize, Vec<u8>)],
) -> Result<()> {
    // 오프셋 순 정렬하여 다음 엔트리까지 거리 계산
    let mut sorted: Vec<_> = encoded_texts.iter().collect();
    sorted.sort_by_key(|(off, _)| *off);

    let mut overflow_errors: Vec<String> = Vec::new();

    for idx in 0..sorted.len() {
        let (offset, encoded) = sorted[idx];
        let actual = skip_ff_padding(bin, *offset);

        // 다음 엔트리까지 가용 공간 계산
        let next_boundary = if idx + 1 < sorted.len() {
            sorted[idx + 1].0
        } else {
            UI_TEXT_END
        };
        let _available = next_boundary - actual;

        // 원본 JP NUL 위치 기준 가용 공간 (FF 패딩 침범 방지)
        let jp_nul = bin[actual..next_boundary]
            .iter()
            .position(|&b| b == 0x00)
            .map(|p| actual + p + 1)
            .unwrap_or(next_boundary);
        let jp_available = jp_nul - actual;

        if encoded.len() > jp_available {
            eprintln!(
                "    ❌ UI 0x{:06X} 오버플로우: {}B 필요, {}B 가용 (+{}B 초과)",
                offset, encoded.len(), jp_available, encoded.len() - jp_available
            );
            overflow_errors.push(format!(
                "0x{:06X}: {}B > {}B (+{}B)",
                offset, encoded.len(), jp_available, encoded.len() - jp_available
            ));
            continue;
        }

        ensure!(
            actual >= UI_TEXT_FILE && actual + encoded.len() <= UI_TEXT_END,
            "UI 텍스트 오프셋(0x{:06X})이 영역 밖",
            offset
        );

        // KO 텍스트 기록
        bin[actual..actual + encoded.len()].copy_from_slice(encoded);

        // stale JP 바이트 클리어 — 원본 NUL 위치까지만 (엔트리 사이 데이터 보존)
        let clear_end = jp_nul.min(next_boundary);
        if actual + encoded.len() < clear_end {
            for b in &mut bin[actual + encoded.len()..clear_end] {
                *b = 0x00;
            }
        }
    }

    if !overflow_errors.is_empty() {
        anyhow::bail!(
            "UI 텍스트 오버플로우 {}건 — 번역을 줄여주세요:\n  {}",
            overflow_errors.len(),
            overflow_errors.join("\n  ")
        );
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn test_encoding() -> FontDrawEncoding {
        let mut enc = FontDrawEncoding {
            char_to_slot: HashMap::new(),
            hangul_capacity: 158,
        };
        enc.char_to_slot.insert('가', 1);
        enc.char_to_slot.insert('나', 2);
        enc
    }

    // ── 2바이트 인코딩 테스트 ──

    #[test]
    fn test_encode_2byte_basic() {
        let enc = test_encoding();
        let result = encode_ko_string("가나", &enc).unwrap();
        assert_eq!(result, vec![0x82, 0x02, 0x82, 0x03, 0x00]);
    }

    #[test]
    fn test_encode_2byte_space_is_1byte() {
        let enc = test_encoding();
        let result = encode_ko_string("가 나", &enc).unwrap();
        // 공백은 0x20 1바이트!
        assert_eq!(result, vec![0x82, 0x02, 0x20, 0x82, 0x03, 0x00]);
    }

    #[test]
    fn test_encode_2byte_escape() {
        let enc = test_encoding();
        // JSON "\\1가\\0" → 파싱 후 \1가\0
        let result = encode_ko_string("\\1가\\0", &enc).unwrap();
        assert_eq!(result, vec![0x5C, 0x31, 0x82, 0x02, 0x5C, 0x30, 0x00]);
    }

    #[test]
    fn test_encode_2byte_newline() {
        let enc = test_encoding();
        let result = encode_ko_string("가\\n나", &enc).unwrap();
        assert_eq!(result, vec![0x82, 0x02, 0x5C, 0x6E, 0x82, 0x03, 0x00]);
    }

    #[test]
    fn test_encode_2byte_symbols() {
        let enc = test_encoding();
        let result = encode_ko_string("０", &enc).unwrap();
        // FONTDRAW "1234567890": '0'→slot 169, byte 170
        assert_eq!(result, vec![0x82, 170, 0x00]);
    }

    #[test]
    fn test_encode_2byte_format_string() {
        let enc = test_encoding();
        let result = encode_ko_string("%s%s", &enc).unwrap();
        assert_eq!(result, vec![0x25, 0x73, 0x25, 0x73, 0x00]);
    }

    // ── FF 패딩 테스트 ──

    #[test]
    fn test_skip_ff_padding() {
        assert_eq!(skip_ff_padding(&[0xFF, 0xFF, 0xFF, 0x91], 0), 3);
        assert_eq!(skip_ff_padding(&[0x91, 0xCE], 0), 0);
        assert_eq!(skip_ff_padding(&[0xFF, 0x91], 0), 1);
    }

    // ── write_ui_texts 테스트 ──

    #[test]
    fn test_write_ui_texts_skips_ff() {
        let mut bin = vec![0x00u8; UI_TEXT_END + 200];
        let off = UI_TEXT_FILE;
        bin[off] = 0xFF;
        bin[off + 1] = 0xFF;
        bin[off + 2] = 0xFF;
        bin[off + 3] = 0x91; // JP 텍스트 시작
        bin[off + 4] = 0x92;
        bin[off + 5] = 0x93;
        bin[off + 6] = 0x00; // JP NUL 종단

        let ko_data = vec![0x82, 0x02, 0x00];
        write_ui_texts(&mut bin, &[(off, ko_data)]).unwrap();

        assert_eq!(bin[off], 0xFF); // FF 보존
        assert_eq!(bin[off + 3], 0x82); // KO 시작
        assert_eq!(bin[off + 4], 0x02);
        assert_eq!(bin[off + 5], 0x00);
    }

    #[test]
    fn test_write_ui_texts_preserves_gap_data() {
        // 엔트리 사이에 게임 데이터(옵션 인덱스 등)가 있을 때 보존 확인.
        // 구조: [entry1: "AB\0"] [gap: 0xDD 0xDD 0xDD 0xDD] [entry2: "XY\0"]
        let mut bin = vec![0x00u8; UI_TEXT_END + 200];
        let off1 = UI_TEXT_FILE;
        let off2 = UI_TEXT_FILE + 10;
        // 원본 JP: entry1 = "AB\0", gap = 0xDD×4, entry2 = "XY\0"
        bin[off1] = b'A'; bin[off1+1] = b'B'; bin[off1+2] = 0x00;
        // 갭 데이터 (게임이 참조하는 바이너리 데이터)
        for i in 3..7 { bin[off1+i] = 0xDD; }
        bin[off2] = b'X'; bin[off2+1] = b'Y'; bin[off2+2] = 0x00;

        // KO: entry1 = [0x82, 0x02, 0x00] (3B — 원본과 같은 길이)
        let ko1 = vec![0x82, 0x02, 0x00];
        let ko2 = vec![0x82, 0x03, 0x00];
        write_ui_texts(&mut bin, &[(off1, ko1), (off2, ko2)]).unwrap();

        // 원본 NUL(off1+2)까지만 클리어, 갭 데이터 보존
        assert_eq!(bin[off1], 0x82);
        assert_eq!(bin[off1+1], 0x02);
        assert_eq!(bin[off1+2], 0x00);
        // 갭 데이터가 보존되어야 함
        for i in 3..7 {
            assert_eq!(bin[off1+i], 0xDD, "갭 바이트 off1+{} 파괴됨", i);
        }
    }

    #[test]
    fn test_write_ui_texts_clears_stale_jp_within_nul() {
        // KO 텍스트가 JP보다 짧을 때, JP NUL까지만 0x00으로 클리어.
        let mut bin = vec![0x00u8; UI_TEXT_END + 200];
        let off = UI_TEXT_FILE;
        // 원본 JP: "ABCDEF\0" (7B)
        bin[off..off+6].copy_from_slice(b"ABCDEF");
        bin[off+6] = 0x00;
        // 갭 데이터 (NUL 이후)
        bin[off+7] = 0xDD;
        bin[off+8] = 0xDD;

        let ko = vec![0x82, 0x02, 0x00]; // 3B — JP보다 짧음
        write_ui_texts(&mut bin, &[(off, ko)]).unwrap();

        // KO 텍스트 기록
        assert_eq!(bin[off], 0x82);
        assert_eq!(bin[off+1], 0x02);
        assert_eq!(bin[off+2], 0x00);
        // stale JP 바이트 클리어 (off+3 ~ off+6)
        for i in 3..7 {
            assert_eq!(bin[off+i], 0x00, "stale JP 바이트 off+{} 미클리어", i);
        }
        // 갭 데이터 보존
        assert_eq!(bin[off+7], 0xDD, "갭 데이터 off+7 파괴됨");
        assert_eq!(bin[off+8], 0xDD, "갭 데이터 off+8 파괴됨");
    }

    // ── 골든 바이트 테스트 — SH-4 코드 케이브 회귀 방지 ──

    /// 패치용 버퍼 생성: 필요한 JP 원본 바이트를 설정한 충분한 크기의 버퍼.
    fn make_patch_buffer() -> Vec<u8> {
        // CODE_CAVE_FILE + 22 가 최대 기록 위치이므로 넉넉하게 확보
        let size = CODE_CAVE_FILE + 256;
        let mut bin = vec![0x09u8; size]; // 0x09 = NOP (SH-4)

        // apply_converter_patch ensure: bin[CONVERTER_FUNC_FILE] == 0x18, +1 == 0xD3
        bin[CONVERTER_FUNC_FILE] = 0x18;
        bin[CONVERTER_FUNC_FILE + 1] = 0xD3;

        // apply_space_patch ensure 1: R5_STORE_FILE == MOV.L R5,@(8,R15) = 0x1F52 LE
        bin[R5_STORE_FILE] = 0x52;
        bin[R5_STORE_FILE + 1] = 0x1F;

        // apply_space_patch ensure 2: R5_CAVE_FILE == NOP (0x0009)
        bin[R5_CAVE_FILE] = 0x09;
        bin[R5_CAVE_FILE + 1] = 0x00;

        // apply_space_patch ensure 3: ESCAPE_CHECK_FILE == EXTU.B R0,R0 = 0x600C LE
        bin[ESCAPE_CHECK_FILE] = 0x0C;
        bin[ESCAPE_CHECK_FILE + 1] = 0x60;

        // apply_space_patch ensure 4: CODE_CAVE_FILE == 0x00 or 0x09 (NOP)
        // Already 0x09 from fill

        // apply_converter_patch ensure: RENDERER_BSR_FILE == original BSR (0xBF46 LE)
        bin[RENDERER_BSR_FILE] = 0x46;
        bin[RENDERER_BSR_FILE + 1] = 0xBF;

        bin
    }

    #[test]
    fn test_converter_patch_golden_bytes() {
        let mut bin = make_patch_buffer();
        apply_converter_patch(&mut bin).unwrap();

        let start = CONVERTER_FUNC_FILE;
        let actual = &bin[start..start + CONVERTER_FUNC_SIZE];
        // 0x82/0x83 이중뱅크 컨버터 (44바이트 코드 + NOP 패딩)
        // 렌더러 스택 버퍼 스왑: low_byte=slot+1(둘째), high_byte=프리픽스(첫째)
        #[rustfmt::skip]
        let expected: &[u8] = &[
            // 0: EXTU.W R4,R0; 2: MOV.W @(18,PC),R3; 4: CMP/EQ R3,R0; 6: BT +14(→38)
            0x4D, 0x60, 0x12, 0x93, 0x30, 0x30, 0x0E, 0x89,
            // 8: EXTU.B R4,R3(=slot+1); 10: SHLR8 R4; 12: EXTU.B R4,R0(=prefix)
            0x4C, 0x63, 0x19, 0x44, 0x4C, 0x60,
            // 14: MOV #-125,R4; 16: EXTU.B R4,R4(=0x83)
            0x83, 0xE4, 0x4C, 0x64,
            // 18: CMP/EQ R4,R0(prefix==0x83?); 20: MOV R3,R0(=slot+1); 22: ADD #-1,R0(=slot)
            0x40, 0x30, 0x33, 0x60, 0xFF, 0x70,
            // 24: BF +3(→34); 26: MOV #1,R3; 28: SHLL8 R3(=256)
            0x03, 0x8B, 0x01, 0xE3, 0x18, 0x43,
            // 30: RTS; 32: ADD R3,R0(delay: slot+256)
            0x0B, 0x00, 0x3C, 0x30,
            // 34: RTS; 36: NOP
            0x0B, 0x00, 0x09, 0x00,
            // 38: RTS(space); 40: MOV #-1,R0(delay)
            0x0B, 0x00, 0xFF, 0xE0,
            // 42: .word 0x2020 (리터럴)
            0x20, 0x20,
            // NOP padding (26 × 0x0009 = 52 bytes to fill 96 total)
            0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
            0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
            0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
            0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
            0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
            0x09, 0x00, 0x09, 0x00, 0x09, 0x00, 0x09, 0x00,
            0x09, 0x00, 0x09, 0x00,
        ];
        assert_eq!(actual.len(), CONVERTER_FUNC_SIZE);
        assert_eq!(actual, expected, "컨버터 패치 골든 바이트 불일치");
    }

    #[test]
    fn test_r5_cave_golden_bytes() {
        let mut bin = make_patch_buffer();
        apply_space_patch(&mut bin).unwrap();

        let actual = &bin[R5_CAVE_FILE..R5_CAVE_FILE + 42];
        // R5 계산 케이브: 0x00→done, 0x5C→2byte, >=0x80→2byte, <0x80→1byte
        #[rustfmt::skip]
        let expected: &[u8] = &[
            // MOV.L R0,@-R15; MOV #0,R0; MOV #0,R3
            0x06, 0x2F, 0x00, 0xE0, 0x00, 0xE3,
            // loop: MOV R0,R1; MOV.B @(R0,R4),R0; EXTU.B R0,R0
            0x03, 0x61, 0x4C, 0x00, 0x0C, 0x60,
            // TST R0,R0; BT +13(→done); CMP/EQ #0x5C
            0x08, 0x20, 0x0D, 0x89, 0x5C, 0x88,
            // BT +6(→escape); ADD #-128,R0; CMP/PZ R0
            0x06, 0x89, 0x80, 0x70, 0x11, 0x40,
            // MOV R1,R0; BT +3(→two_byte)
            0x13, 0x60, 0x03, 0x89,
            // 1-byte: ADD #1,R0; BRA -14(→loop); ADD #1,R3(delay)
            0x01, 0x70, 0xF2, 0xAF, 0x01, 0x73,
            // escape: MOV R1,R0; two_byte: ADD #2,R0; BRA -18(→loop); ADD #1,R3(delay)
            0x13, 0x60, 0x02, 0x70, 0xEE, 0xAF, 0x01, 0x73,
        ];
        assert_eq!(actual.len(), 42);
        assert_eq!(actual, expected, "R5 케이브 골든 바이트 불일치");
    }

    #[test]
    fn test_escape_redirect_golden_bytes() {
        let mut bin = make_patch_buffer();
        apply_space_patch(&mut bin).unwrap();

        let actual = &bin[ESCAPE_CHECK_FILE..ESCAPE_CHECK_FILE + 6];
        #[rustfmt::skip]
        let expected: &[u8] = &[
            // BRA +34(→0x3EA8); EXTU.B R0,R0; NOP
            0x22, 0xA0, 0x0C, 0x60, 0x09, 0x00,
        ];
        assert_eq!(actual, expected, "이스케이프 리다이렉트 골든 바이트 불일치");
    }

    #[test]
    fn test_space_cave_golden_bytes() {
        let mut bin = make_patch_buffer();
        apply_space_patch(&mut bin).unwrap();

        // 코드 케이브 24바이트 (0x3EA8~0x3EC0)
        // 0x5C→escape, ≥0x80→2byte, 0x20→space, else→ASCII(digit_rotate)
        let actual = &bin[CODE_CAVE_FILE..CODE_CAVE_FILE + CODE_CAVE_SIZE];
        #[rustfmt::skip]
        let expected: &[u8] = &[
            // 0: CMP/EQ #0x5C; 2: BT -36(→0x3E66); 4: MOV #-128,R1; 6: EXTU.B R1,R1
            0x5C, 0x88, 0xDC, 0x89, 0x80, 0xE1, 0x1C, 0x61,
            // 8: CMP/HS R1,R0; 10: BT +22(→0x3EE2); 12: CMP/EQ #0x20; 14: BF +0(→ASCII)
            0x12, 0x30, 0x16, 0x89, 0x20, 0x88, 0x00, 0x8B,
            // 16: BRA -166(→space 0x3D70); 18: ADD #-48,R0; 20: BRA -184(→digit 0x3D50); 22: ADD #-1,R12
            0x5A, 0xAF, 0xD0, 0x70, 0x48, 0xAF, 0xFF, 0x7C,
        ];
        assert_eq!(actual.len(), CODE_CAVE_SIZE);
        assert_eq!(actual, expected, "공백 케이브 골든 바이트 불일치");

        // 숫자 회전 루틴 16바이트 (0x3D50~0x3D60)
        // FONTDRAW "1234567890" 순서: '0'→slot 169, '1'→slot 160
        let actual_dr = &bin[DIGIT_ROTATE_FILE..DIGIT_ROTATE_FILE + DIGIT_ROTATE_SIZE];
        #[rustfmt::skip]
        let expected_dr: &[u8] = &[
            // 0: TST R0,R0; 2: BF +0(→6); 4: ADD #10,R0;
            0x08, 0x20, 0x00, 0x8B, 0x0A, 0x70,
            // 6: ADD #-1,R0; 8: ADD #127,R0; 10: ADD #33,R0;
            0xFF, 0x70, 0x7F, 0x70, 0x21, 0x70,
            // 12: BRA +202(→0x3EF4); 14: NOP
            0xCA, 0xA0, 0x09, 0x00,
        ];
        assert_eq!(actual_dr, expected_dr, "숫자 회전 루틴 골든 바이트 불일치");
    }

    #[test]
    fn test_space_handler_golden_bytes() {
        let mut bin = make_patch_buffer();
        apply_space_patch(&mut bin).unwrap();

        let actual = &bin[SPACE_HANDLER_FILE..SPACE_HANDLER_FILE + SPACE_HANDLER_SIZE];
        #[rustfmt::skip]
        let expected: &[u8] = &[
            // 0: FADD FR15,FR14; 2: ADD #1,R13; 4: ADD #1,R12
            0xF0, 0xFE, 0x01, 0x7D, 0x01, 0x7C,
            // 6: BRA +242(→0x3F5E); 8: NOP (delay)
            0xF2, 0xA0, 0x09, 0x00,
        ];
        assert_eq!(actual, expected, "공백 핸들러 골든 바이트 불일치");
    }

    #[test]
    fn test_write_ui_texts_clears_stale() {
        let mut bin = vec![0xAA; UI_TEXT_END + 200];
        let off1 = UI_TEXT_FILE;
        let off2 = UI_TEXT_FILE + 20;
        bin[off1] = 0x91; // no FF

        let ko_data = vec![0x82, 0x02, 0x00]; // 3바이트
        write_ui_texts(&mut bin, &[(off1, ko_data), (off2, vec![0x82, 0x03, 0x00])]).unwrap();

        // off1 + 3 ~ off2 사이가 0x00으로 클리어되어야 함
        assert_eq!(bin[off1 + 3], 0x00);
        assert_eq!(bin[off1 + 10], 0x00);
    }
}
