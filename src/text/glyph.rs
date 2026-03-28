use std::collections::HashMap;

/// HIRA(0-79), KATA(80-159), KANJI(160-287) 순차 매핑 (Mapping A, 검증 완료)
const HIRA_CHARS: &str = "あいうえおかきくけこさしすせそたちつてとなにぬねのはひふへほまみむめもやゆよらりるれろわをんがぎぐげござじずぜぞだぢづでどばびぶべぼぱぴぷぺぽぁぃぅぇぉゃゅょっ";
const KATA_CHARS: &str = "アイウエオカキクケコサシスセソタチツテトナニヌネノハヒフヘホマミムメモヤユヨラリルレロワヲンガギグゲゴザジズゼゾダヂヅデドバビブベボパピプペポァィゥェォャュョッ";
const KANJI_CHARS: &str = "行何来見友人知待食思少界私美甘言勝負日手伝長魔宝結誰今目本落団聞案内魚不出先入神殿無子自連気力体教事分飲茶客口足方法陣導心金用困泣死会場読書儀式石視中形間者新世前帰当話時配感男優肉老幸王被害妄想名声材料多説秘薬良黄色耳真赤的居所裏吸闇師通理様身仲大好特技使";

/// NUMBER(288+) 기호/구두점/숫자 텍스처 — assets/ocr/NUMBER.txt 기반
/// 유니코드 이모지(💧💦💔✨)는 원본 아이콘 대체 — 교체 금지
const NUMBER_CHARS: &[Option<char>] = &[
    // Row 0 (slots 0-15): 숫자 + 기본 기호
    Some('1'), Some('2'), Some('3'), Some('4'), Some('5'),
    Some('6'), Some('7'), Some('8'), Some('9'), Some('0'),
    Some('!'), Some('"'), Some('#'), Some('$'), Some('%'), Some('&'),
    // Row 1 (slots 16-31): 구두점 + 괄호
    Some('('), Some(')'), Some('?'), Some('「'), Some('」'),
    Some('~'), Some('.'), Some(','), Some('・'), Some('"'),
    Some('~'), Some('-'), Some(' '), Some('…'), Some('♥'), Some('☆'),
    // Row 2 (slots 32-43): 도형 + 이모지 아이콘
    Some('★'), Some('♪'), Some('○'), Some('●'), Some('×'),
    Some('△'), Some('□'), Some('💧'), Some('💦'), Some('💔'),
    Some('✨'), None, // {회전(반시계)} — 단일 char 불가, 미매핑
    // Slots 44-63: 비어있음
    None, None, None, None, None, None, None, None,
    None, None, None, None, None, None, None, None,
    None, None, None, None,
];

/// NUMBER 텍스처 시작 인덱스
const NUMBER_BASE: u16 = 288;

/// 글리프 인덱스 → 유니코드 문자 매핑 테이블
pub struct GlyphTable {
    /// 인덱스 0-287: HIRA/KATA/KANJI
    chars: Vec<Option<char>>,
    /// 0x8000+ 특수 문자
    specials: HashMap<u16, char>,
}

impl Default for GlyphTable {
    fn default() -> Self {
        Self::new()
    }
}

impl GlyphTable {
    /// 내장 OCR 데이터로 글리프 테이블 생성
    pub fn new() -> Self {
        let mut chars = vec![None; 288];

        let hira: Vec<char> = HIRA_CHARS.chars().collect();
        let kata: Vec<char> = KATA_CHARS.chars().collect();
        let kanji: Vec<char> = KANJI_CHARS.chars().collect();

        for (i, &ch) in hira.iter().enumerate().take(80) {
            chars[i] = Some(ch);
        }
        for (i, &ch) in kata.iter().enumerate().take(80) {
            chars[80 + i] = Some(ch);
        }
        for (i, &ch) in kanji.iter().enumerate().take(128) {
            chars[160 + i] = Some(ch);
        }

        let mut specials = HashMap::new();
        specials.insert(0x8000, '…'); // 말줄임표
        specials.insert(0x8001, '！'); // 강조 느낌표 (F011:645A:1E32 후 등장)

        Self { chars, specials }
    }

    /// 글리프 인덱스 → 문자 디코딩. 매핑 실패 시 None.
    pub fn decode(&self, index: u16) -> Option<char> {
        if index == 0x013C {
            return Some(' ');
        }
        if let Some(&ch) = self.specials.get(&index) {
            return Some(ch);
        }
        // HIRA/KATA/KANJI (0-287)
        let idx = index as usize;
        if idx < self.chars.len() {
            return self.chars[idx];
        }
        // NUMBER (288+)
        if index >= NUMBER_BASE {
            let num_idx = (index - NUMBER_BASE) as usize;
            if num_idx < NUMBER_CHARS.len() {
                return NUMBER_CHARS[num_idx];
            }
        }
        None
    }
}

#[cfg(test)]
#[path = "glyph_tests.rs"]
mod tests;
