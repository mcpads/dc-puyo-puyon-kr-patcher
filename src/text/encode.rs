//! 한글 텍스트 → 글리프 인덱스 인코더.
//!
//! ko 문자열을 u16 LE 워드 시퀀스로 변환한다.

use crate::font::GlyphMapping;

/// 인코딩 에러.
#[derive(Debug, thiserror::Error)]
pub enum EncodeError {
    #[error("매핑에 없는 문자 '{0}'")]
    UnknownChar(char),
    #[error("[{entry_id}] 인코딩 결과({encoded_len})가 원본({original_len})보다 깁니다")]
    #[allow(dead_code)]
    TooLong {
        entry_id: String,
        encoded_len: usize,
        original_len: usize,
    },
    #[error("ctrl 태그 파싱 실패: {0}")]
    InvalidCtrl(String),
}

/// ko 문자열을 글리프 인덱스 바이트열로 인코딩한다.
///
/// - `{ctrl:XXXX:YYYY:...}` → u16 LE 워드로 변환
/// - 가시 문자 → mapping.char_to_index 조회
/// - ' ' → 0x013C
/// - `\n`, `\t` → 무시
pub fn encode_ko(ko: &str, mapping: &GlyphMapping) -> Result<Vec<u8>, EncodeError> {
    let mut result = Vec::new();
    let mut it = ko.chars().peekable();

    while let Some(ch) = it.next() {
        match ch {
            '{' => {
                // ctrl 태그 파싱: {ctrl:F00B:0005} 등
                let mut tag = String::new();
                let mut closed = false;
                for c in it.by_ref() {
                    if c == '}' {
                        closed = true;
                        break;
                    }
                    tag.push(c);
                }
                if !closed {
                    return Err(EncodeError::InvalidCtrl(
                        format!("닫히지 않은 '{{' 태그: {{{}", tag),
                    ));
                }
                let parts: Vec<&str> = tag.split(':').collect();
                match parts.first() {
                    Some(&"ctrl") if parts.len() >= 2 => {
                        for part in &parts[1..] {
                            let word = u16::from_str_radix(part, 16)
                                .map_err(|_| EncodeError::InvalidCtrl(format!("'{}'", part)))?;
                            result.extend_from_slice(&word.to_le_bytes());
                        }
                    }
                    Some(&"glyph") if parts.len() == 2 => {
                        // {glyph:800E} → u16 LE 직접 출력 (특수 기호 글리프)
                        let word = u16::from_str_radix(parts[1], 16)
                            .map_err(|_| EncodeError::InvalidCtrl(format!("glyph:'{}'", parts[1])))?;
                        result.extend_from_slice(&word.to_le_bytes());
                    }
                    _ => {
                        return Err(EncodeError::InvalidCtrl(tag));
                    }
                }
            }
            ' ' => {
                result.extend_from_slice(&0x013Cu16.to_le_bytes());
            }
            '\n' | '\t' | '\r' => {}
            _ => {
                let index = mapping
                    .char_to_index
                    .get(&ch)
                    .ok_or(EncodeError::UnknownChar(ch))?;
                result.extend_from_slice(&index.to_le_bytes());
            }
        }
    }

    Ok(result)
}

/// ko 문자열을 인코딩하고 원본 길이에 맞게 패딩한다.
///
/// - 짧으면 0x013C(공백) 워드로 패딩
/// - 길면 EncodeError::TooLong 반환
#[allow(dead_code)]
pub fn encode_padded(
    ko: &str,
    original_len: usize,
    mapping: &GlyphMapping,
    entry_id: &str,
) -> Result<Vec<u8>, EncodeError> {
    let mut encoded = encode_ko(ko, mapping)?;

    if encoded.len() > original_len {
        return Err(EncodeError::TooLong {
            entry_id: entry_id.to_string(),
            encoded_len: encoded.len(),
            original_len,
        });
    }

    // 공백(0x013C) 워드로 패딩 (2바이트 단위)
    while encoded.len() + 1 < original_len {
        encoded.extend_from_slice(&0x013Cu16.to_le_bytes());
    }
    // 홀수 바이트가 남으면 0으로 채움
    while encoded.len() < original_len {
        encoded.push(0x00);
    }

    Ok(encoded)
}

#[cfg(test)]
#[path = "encode_tests.rs"]
mod tests;
