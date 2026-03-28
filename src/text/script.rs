use serde::{Deserialize, Serialize};

/// 번역 상태
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TranslationStatus {
    Untranslated,
    NeedsReview,
    NeedsHumanReview,
    Done,
}

/// 개별 텍스트 엔트리
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptEntry {
    /// 엔트리 ID (예: UI_0001, STORY_0042)
    pub id: String,
    /// 바이너리 내 바이트 오프셋 (예: "0x0F6BE8")
    pub offset: String,
    /// 원본 바이트 hex (예: "83 74 83 40 ...")
    pub raw_hex: String,
    /// 디코딩된 JP 텍스트
    pub text: String,
    /// 한국어 번역 (번역 전 null)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ko: Option<String>,
    /// 번역 상태
    pub status: TranslationStatus,
    /// 메모
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub notes: String,
}

/// 스크립트 덤프 (JSON 출력 단위)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScriptDump {
    /// 원본 파일명
    pub source: String,
    /// 텍스트 엔트리
    pub entries: Vec<ScriptEntry>,
    /// 필터링된 노이즈 엔트리
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filtered: Vec<ScriptEntry>,
}

/// 바이트 슬라이스를 공백 구분 hex 문자열로 변환
pub fn bytes_to_hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

/// ScriptDump를 32개씩 청킹하여 JSON 파일로 저장
pub fn write_chunked(
    source: &str,
    entries: Vec<ScriptEntry>,
    filtered: Vec<ScriptEntry>,
    output_dir: &std::path::Path,
    stem: &str,
    max_entries: usize,
) -> anyhow::Result<()> {
    if max_entries == 0 || entries.len() <= max_entries {
        // 단일 파일
        let dump = ScriptDump {
            source: source.to_string(),
            entries,
            filtered,
        };
        let path = output_dir.join(format!("{}.json", stem));
        let json = serde_json::to_string_pretty(&dump)?;
        std::fs::write(&path, &json)?;
        println!("  {} ({} 엔트리, {} 필터링)", path.display(), dump.entries.len(), dump.filtered.len());
    } else {
        // 청킹
        let chunks: Vec<_> = entries.chunks(max_entries).collect();
        for (i, chunk) in chunks.iter().enumerate() {
            let dump = ScriptDump {
                source: source.to_string(),
                entries: chunk.to_vec(),
                // filtered는 첫 번째 청크에만 포함
                filtered: if i == 0 { filtered.clone() } else { vec![] },
            };
            let path = output_dir.join(format!("{}_{:02}.json", stem, i + 1));
            let json = serde_json::to_string_pretty(&dump)?;
            std::fs::write(&path, &json)?;
            println!("  {} ({} 엔트리{})",
                path.display(),
                dump.entries.len(),
                if i == 0 && !filtered.is_empty() {
                    format!(", {} 필터링", filtered.len())
                } else {
                    String::new()
                },
            );
        }
    }
    Ok(())
}
