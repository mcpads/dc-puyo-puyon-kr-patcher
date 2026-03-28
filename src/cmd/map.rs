use anyhow::{Context, Result};
use std::path::Path;

use super::glyph::GlyphMap;

/// OCR 텍스트를 토큰으로 파싱. `{중괄호}` 내부는 하나의 토큰으로 처리.
/// `--`로 시작하는 주석 줄은 건너뜀.
fn parse_ocr_tokens(content: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    for line in content.lines() {
        let line = line.trim_end_matches('\r');
        if line.starts_with("--") || line.is_empty() {
            continue;
        }
        let mut chars = line.chars().peekable();
        while let Some(&c) = chars.peek() {
            if c == '{' {
                let mut token = String::new();
                for ch in chars.by_ref() {
                    token.push(ch);
                    if ch == '}' {
                        break;
                    }
                }
                tokens.push(token);
            } else {
                tokens.push(c.to_string());
                chars.next();
            }
        }
    }
    tokens
}

pub fn cmd_map(ocr_dir: &str, glyphs_dir: &str) -> Result<()> {
    println!("=== OCR → 글리프 매핑 병합 ===\n");

    let ocr_path = Path::new(ocr_dir);
    if !ocr_path.exists() {
        anyhow::bail!("OCR 디렉토리가 없습니다: {}", ocr_dir);
    }

    let mut entries: Vec<_> = std::fs::read_dir(ocr_path)?
        .filter_map(|e| e.ok())
        .filter(|e| e.path().extension().is_some_and(|ext| ext == "txt"))
        .collect();
    entries.sort_by_key(|e| e.path());

    for entry in &entries {
        let path = entry.path();
        let name = path.file_stem().unwrap().to_string_lossy().to_string();
        let map_path = Path::new(glyphs_dir).join(format!("{}_map.json", name));

        if !map_path.exists() {
            println!("  {} — 매핑 JSON 없음, 건너뜀", name);
            continue;
        }

        // OCR 토큰 파싱
        let ocr_content = std::fs::read_to_string(&path)
            .with_context(|| format!("{} 읽기 실패", path.display()))?;
        let tokens = parse_ocr_tokens(&ocr_content);

        // 기존 매핑 JSON 읽기
        let map_json = std::fs::read_to_string(&map_path)
            .with_context(|| format!("{} 읽기 실패", map_path.display()))?;
        let mut map: GlyphMap = serde_json::from_str(&map_json)
            .with_context(|| format!("{} JSON 파싱 실패", map_path.display()))?;

        // 토큰 → char_value 병합
        let mut mapped = 0u32;
        for (i, token) in tokens.iter().enumerate() {
            if i < map.glyphs.len() {
                map.glyphs[i].char_value = token.clone();
                mapped += 1;
            }
        }

        // JSON 저장
        let json = serde_json::to_string_pretty(&map)
            .context("JSON 직렬화 실패")?;
        std::fs::write(&map_path, &json)?;

        // 매핑 안 된 비어있지 않은 슬롯 체크
        let unmapped_used = map.glyphs.iter()
            .skip(tokens.len())
            .filter(|g| !g.empty)
            .count();

        println!("  {} — {} 토큰 → {} 슬롯 (사용 {}, 미매핑 사용슬롯 {})",
            name, mapped, map.total_slots, map.used_slots, unmapped_used);
    }

    println!("\n매핑 병합 완료 → {}", glyphs_dir);
    Ok(())
}
