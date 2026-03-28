use super::*;

#[test]
fn test_hira_mapping() {
    let table = GlyphTable::new();
    assert_eq!(table.decode(0), Some('あ'));
    assert_eq!(table.decode(1), Some('い'));
    assert_eq!(table.decode(79), Some('っ'));
}

#[test]
fn test_kata_mapping() {
    let table = GlyphTable::new();
    assert_eq!(table.decode(80), Some('ア'));
    assert_eq!(table.decode(81), Some('イ'));
    assert_eq!(table.decode(159), Some('ッ'));
}

#[test]
fn test_kanji_mapping() {
    let table = GlyphTable::new();
    assert_eq!(table.decode(160), Some('行'));
    assert_eq!(table.decode(161), Some('何'));
    assert_eq!(table.decode(287), Some('使'));
}

#[test]
fn test_space() {
    let table = GlyphTable::new();
    assert_eq!(table.decode(0x013C), Some(' '));
}

#[test]
fn test_number_punctuation() {
    let table = GlyphTable::new();
    // ! = slot 10, base 288
    assert_eq!(table.decode(298), Some('!'));
    // ? = slot 18
    assert_eq!(table.decode(306), Some('?'));
    // , = slot 23
    assert_eq!(table.decode(311), Some(','));
    // ♥ = slot 30
    assert_eq!(table.decode(318), Some('♥'));
    // ★ = slot 32
    assert_eq!(table.decode(320), Some('★'));
    // 💧 = slot 39 (이모지 — 교체 금지)
    assert_eq!(table.decode(327), Some('💧'));
}

#[test]
fn test_number_digits() {
    let table = GlyphTable::new();
    assert_eq!(table.decode(288), Some('1'));
    assert_eq!(table.decode(297), Some('0'));
}

#[test]
fn test_moo_honto_ni() {
    // "もぉホントに" = も(34) ぉ(75) ホ(109) ン(125) ト(99) に(21)
    let table = GlyphTable::new();
    let indices = [34u16, 75, 109, 125, 99, 21];
    let decoded: String = indices.iter()
        .filter_map(|&i| table.decode(i))
        .collect();
    assert_eq!(decoded, "もぉホントに");
}

#[test]
fn test_sentence_with_punctuation() {
    // "何かご用ですか!" = 何(161) か(5) ご(50) 用(222) で(59) す(12) か(5) !(298)
    let table = GlyphTable::new();
    let indices = [161u16, 5, 50, 222, 59, 12, 5, 298];
    let decoded: String = indices.iter()
        .filter_map(|&i| table.decode(i))
        .collect();
    assert_eq!(decoded, "何かご用ですか!");
}
