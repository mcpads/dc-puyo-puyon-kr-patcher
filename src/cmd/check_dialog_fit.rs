//! check-dialog-fit: 씬별 대사창 오버플로우 분석
//!
//! 번역 JSON의 JP/KO 텍스트를 씬 단위로 연결한 뒤
//! F002/F00A/F00C 기준 행 분리, F0CC 대사창 크기와 비교하여
//! 오버플로우를 감지한다.

use anyhow::{Context, Result};
use std::path::Path;

use crate::text::script::{ScriptDump, ScriptEntry};

// ── 토큰 ────────────────────────────────────────────

#[derive(Debug, Clone)]
enum Token {
    Glyph(char),
    Ctrl { code: u16, params: Vec<u16> },
}

fn tokenize(text: &str) -> Vec<Token> {
    let mut tokens = Vec::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '{' {
            let mut tag = String::new();
            for c in chars.by_ref() {
                if c == '}' {
                    break;
                }
                tag.push(c);
            }
            let parts: Vec<&str> = tag.split(':').collect();
            match parts.first() {
                Some(&"ctrl") if parts.len() >= 2 => {
                    if let Ok(code) = u16::from_str_radix(parts[1], 16) {
                        let params: Vec<u16> = parts[2..]
                            .iter()
                            .filter_map(|p| u16::from_str_radix(p, 16).ok())
                            .collect();
                        tokens.push(Token::Ctrl { code, params });
                    }
                }
                Some(&"glyph") => tokens.push(Token::Glyph('□')),
                _ => {}
            }
        } else if !matches!(ch, '\n' | '\t' | '\r') {
            tokens.push(Token::Glyph(ch));
        }
    }
    tokens
}

// ── 행 분석 ──────────────────────────────────────────

#[derive(Debug, Clone)]
struct LineInfo {
    glyph_count: usize,
    text_preview: String,
    scale_pct: u16,
}

impl LineInfo {
    /// 오버플로우 판정용 글리프 수.
    /// F012 스케일은 렌더링 크기만 변경, 커서는 32px 고정 이동 (HITL 확인).
    fn effective_glyphs(&self) -> usize {
        self.glyph_count
    }
}

/// 행 분리 코드 판정
/// - F002: 블록 종료 → Y커서 이동 (유일한 줄바꿈)
/// - F00A: 인라인 애니메이션 (줄바꿈 아님)
/// - F00C: 줄간격 값만 설정 (줄바꿈 아님, HITL 확정)
fn is_line_break_token(code: u16, _params: &[u16]) -> bool {
    code == 0xF002
}

/// F001 블록: 하나의 대사 표시 단위
#[derive(Debug, Clone)]
struct DialogBlock {
    lines: Vec<LineInfo>,
    /// F00F로 설정된 텍스트 시작 x 오프셋 (기본 8)
    f00f_x: u16,
}

/// 토큰 스트림을 F001 블록 단위로 분할한 뒤, 각 블록 내 행 분석.
/// F001은 대사창 텍스트를 리셋하므로 각 블록이 독립적으로 대사창에 맞아야 한다.
fn analyze_blocks(tokens: &[Token]) -> Vec<DialogBlock> {
    let mut blocks: Vec<DialogBlock> = Vec::new();
    let mut current_lines: Vec<LineInfo> = Vec::new();
    let mut count = 0usize;
    let mut text = String::new();
    let mut scale: u16 = 100;
    let mut f00f_x: u16 = 8;

    let flush_line =
        |lines: &mut Vec<LineInfo>, count: &mut usize, text: &mut String, scale: u16| {
            if *count > 0 {
                lines.push(LineInfo {
                    glyph_count: *count,
                    text_preview: std::mem::take(text),
                    scale_pct: scale,
                });
                *count = 0;
            } else {
                text.clear();
            }
        };

    for token in tokens {
        match token {
            Token::Glyph(ch) => {
                count += 1;
                if text.len() < 30 {
                    text.push(*ch);
                }
            }
            Token::Ctrl { code, params } => {
                // F001/F352: 새 블록 시작 (이전 블록 커밋)
                // F001 = 마커 리셋, F352 = 포트레이트 갱신 → 둘 다 대사창 텍스트 리셋
                if *code == 0xF001 || *code == 0xF352 {
                    flush_line(&mut current_lines, &mut count, &mut text, scale);
                    if !current_lines.is_empty() {
                        blocks.push(DialogBlock {
                            lines: std::mem::take(&mut current_lines),
                            f00f_x,
                        });
                    }
                    scale = 100;
                    // F001만 F00F 리셋. F352는 F00F 유지 (HITL 확정)
                    if *code == 0xF001 {
                        f00f_x = 8;
                    }
                    continue;
                }

                if is_line_break_token(*code, params) {
                    flush_line(&mut current_lines, &mut count, &mut text, scale);
                }
                if *code == 0xF012 && !params.is_empty() {
                    scale = params[0];
                }
                // F00F/F010: 텍스트 시작 x 위치 설정
                if (*code == 0xF00F || *code == 0xF010) && !params.is_empty() {
                    f00f_x = params[0];
                }
            }
        }
    }

    // 마지막 블록 플러시
    flush_line(&mut current_lines, &mut count, &mut text, scale);
    if !current_lines.is_empty() {
        blocks.push(DialogBlock {
            lines: current_lines,
            f00f_x,
        });
    }

    blocks
}

// ── 씬 구조 ─────────────────────────────────────────

#[derive(Debug)]
struct SceneLayout {
    setup_id: String,
    f0cc_w: u16,
    f0cc_h: u16,
    max_glyphs: usize,
    max_lines: usize,
    jp_blocks: Vec<DialogBlock>,
    ko_blocks: Vec<DialogBlock>,
}

struct BlockIssue {
    block_idx: usize,
    width_over: Vec<(usize, usize, usize, String)>, // (line_idx, effective, max, text)
    height_over: Option<(usize, usize)>,             // (actual, max)
}

fn detect_issues(s: &SceneLayout) -> Vec<BlockIssue> {
    let mut out = Vec::new();
    for (bi, block) in s.ko_blocks.iter().enumerate() {
        let mut issue = BlockIssue {
            block_idx: bi,
            width_over: Vec::new(),
            height_over: None,
        };
        // F00F x 오프셋을 반영한 블록별 가용 너비
        let block_max_glyphs =
            ((s.f0cc_w as usize).saturating_sub(block.f00f_x as usize + 8)) / 32;
        let block_max_glyphs = block_max_glyphs.max(1);
        for (li, line) in block.lines.iter().enumerate() {
            // F012 100% 초과 (감정 강조) → 대사창 밖 렌더 허용, 체크 제외
            if line.scale_pct > 100 {
                continue;
            }
            let eff = line.effective_glyphs();
            if eff > block_max_glyphs {
                issue
                    .width_over
                    .push((li, eff, block_max_glyphs, line.text_preview.clone()));
            }
        }
        if block.lines.len() > s.max_lines {
            issue.height_over = Some((block.lines.len(), s.max_lines));
        }
        if !issue.width_over.is_empty() || issue.height_over.is_some() {
            out.push(issue);
        }
    }
    out
}

fn suggest_f0cc(s: &SceneLayout) -> (u16, u16) {
    // 모든 KO 블록 중 최대 너비/행수
    let ko_max_eff = s
        .ko_blocks
        .iter()
        .flat_map(|b| b.lines.iter())
        .map(|l| l.effective_glyphs())
        .max()
        .unwrap_or(0);
    let ko_max_rows = s
        .ko_blocks
        .iter()
        .map(|b| b.lines.len())
        .max()
        .unwrap_or(0);
    // F00F x 오프셋 중 최대값 반영 (기본 8 → 패딩 8과 동일하므로 추가분만)
    let max_f00f_x = s
        .ko_blocks
        .iter()
        .map(|b| b.f00f_x)
        .max()
        .unwrap_or(8);
    let need_w = (ko_max_eff * 32 + max_f00f_x as usize + 8) as u16;
    let need_h = (ko_max_rows * 32 + 40) as u16;
    (need_w.max(s.f0cc_w), need_h.max(s.f0cc_h))
}

// ── JSON 로드 ────────────────────────────────────────

fn load_story_entries(dir: &Path) -> Result<Vec<ScriptEntry>> {
    let mut all = Vec::new();
    for sub in &["complete", "needs_human_review", "needs_review"] {
        let d = dir.join(sub);
        if !d.exists() {
            continue;
        }
        for fs in std::fs::read_dir(&d)? {
            let path = fs?.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            if !path
                .file_stem()
                .unwrap()
                .to_string_lossy()
                .starts_with("story_")
            {
                continue;
            }
            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("{} 읽기 실패", path.display()))?;
            let dump: ScriptDump = serde_json::from_str(&content)
                .with_context(|| format!("{} JSON 파싱 실패", path.display()))?;
            all.extend(dump.entries);
        }
    }
    all.sort_by_key(|e| parse_offset(&e.offset));
    Ok(all)
}

fn parse_offset(s: &str) -> usize {
    usize::from_str_radix(s.trim_start_matches("0x").trim_start_matches("0X"), 16).unwrap_or(0)
}

// ── 씬 분할 + 분석 ──────────────────────────────────

fn build_scenes(entries: &[ScriptEntry]) -> Vec<SceneLayout> {
    // 1단계: F0CC 기준으로 씬 분할 (엔트리 인덱스 범위)
    struct RawScene {
        setup_id: String,
        f0cc_w: u16,
        f0cc_h: u16,
        start_idx: usize, // F0CC 엔트리의 다음 인덱스
    }

    let mut raw_scenes: Vec<RawScene> = Vec::new();

    for (i, entry) in entries.iter().enumerate() {
        // ko가 있으면 ko에서 F0CC 읽기 (KO에서 대사창 크기 변경 가능)
        let source = entry.ko.as_deref().unwrap_or(&entry.text);
        let tokens = tokenize(source);
        for token in &tokens {
            if let Token::Ctrl {
                code: 0xF0CC,
                params,
            } = token
            {
                if params.len() >= 2 {
                    raw_scenes.push(RawScene {
                        setup_id: entry.id.clone(),
                        f0cc_w: params[0],
                        f0cc_h: params[1],
                        start_idx: i, // 이 엔트리부터 (셋업 코드 자체도 포함)
                    });
                }
                break;
            }
        }
    }

    // 2단계: 각 씬의 JP/KO 토큰을 연결하여 행 분석
    let mut scenes = Vec::new();

    for (si, raw) in raw_scenes.iter().enumerate() {
        let end_idx = if si + 1 < raw_scenes.len() {
            raw_scenes[si + 1].start_idx
        } else {
            entries.len()
        };

        let max_glyphs = ((raw.f0cc_w as usize).saturating_sub(16)) / 32;
        let max_lines = ((raw.f0cc_h as usize).saturating_sub(40)) / 32;

        // 씬 내 모든 엔트리의 토큰을 연결
        let mut jp_tokens = Vec::new();
        let mut ko_tokens = Vec::new();

        for entry in &entries[raw.start_idx..end_idx] {
            jp_tokens.extend(tokenize(&entry.text));
            if let Some(ko) = &entry.ko {
                ko_tokens.extend(tokenize(ko));
            } else {
                // ko 없으면 JP 토큰 사용 (제어코드 전용 엔트리 → 원본 유지)
                ko_tokens.extend(tokenize(&entry.text));
            }
        }

        let jp_blocks = analyze_blocks(&jp_tokens);
        let ko_blocks = analyze_blocks(&ko_tokens);

        scenes.push(SceneLayout {
            setup_id: raw.setup_id.clone(),
            f0cc_w: raw.f0cc_w,
            f0cc_h: raw.f0cc_h,
            max_glyphs: max_glyphs.max(1),
            max_lines: max_lines.max(1),
            jp_blocks,
            ko_blocks,
        });
    }

    scenes
}

// ── 메인 ─────────────────────────────────────────────

pub fn cmd_check_dialog_fit(translations_dir: &str) -> Result<()> {
    println!("=== 대사창 맞춤 검사 (check-dialog-fit) ===\n");

    let entries = load_story_entries(Path::new(translations_dir))?;
    println!("엔트리: {}개", entries.len());

    let scenes = build_scenes(&entries);
    println!("씬: {}개\n", scenes.len());

    let mut total_w = 0usize;
    let mut total_h = 0usize;
    let mut problem_count = 0usize;

    for scene in &scenes {
        let issues = detect_issues(scene);
        if issues.is_empty() {
            continue;
        }
        problem_count += 1;

        let (sug_w, sug_h) = suggest_f0cc(scene);

        println!(
            "── {} ──  F0CC:{:04X}:{:04X} ({}자×{}행)  →  제안 {:04X}:{:04X} ({}자×{}행)",
            scene.setup_id,
            scene.f0cc_w,
            scene.f0cc_h,
            scene.max_glyphs,
            scene.max_lines,
            sug_w,
            sug_h,
            ((sug_w as usize).saturating_sub(16)) / 32,
            ((sug_h as usize).saturating_sub(40)) / 32,
        );

        for issue in &issues {
            let bi = issue.block_idx;
            let ko_block = scene.ko_blocks.get(bi);
            let jp_lines = scene.jp_blocks.get(bi).map(|b| &b.lines[..]).unwrap_or(&[]);
            let ko_lines = ko_block.map(|b| &b.lines[..]).unwrap_or(&[]);
            let rows = jp_lines.len().max(ko_lines.len());
            let block_f00f_x = ko_block.map(|b| b.f00f_x).unwrap_or(8);
            let block_max_glyphs =
                ((scene.f0cc_w as usize).saturating_sub(block_f00f_x as usize + 8)) / 32;
            let block_max_glyphs = block_max_glyphs.max(1);

            println!("  블록{}:", bi + 1);
            for i in 0..rows {
                let jp = jp_lines.get(i);
                let ko = ko_lines.get(i);
                let mark = if let Some(k) = ko {
                    if k.effective_glyphs() > block_max_glyphs {
                        total_w += 1;
                        " ⚠너비"
                    } else if i >= scene.max_lines {
                        total_h += 1;
                        " ⚠행수"
                    } else {
                        ""
                    }
                } else {
                    ""
                };
                let fmt = |l: &LineInfo| {
                    let s = if l.scale_pct != 100 { format!("{}%", l.scale_pct) } else { String::new() };
                    format!("{:2}자{} {}", l.glyph_count, s, l.text_preview)
                };
                let jp_s = jp.map(&fmt).unwrap_or_else(|| "—".into());
                let ko_s = ko.map(fmt).unwrap_or_else(|| "—".into());
                println!("    행{:2}: JP[{:24}]  KO[{:24}]{}", i + 1, jp_s, ko_s, mark);
            }
        }
        println!();
    }

    // === F00F y 중앙 정렬 진단 ===
    let mut y_issues = 0usize;
    for scene in &scenes {
        for (bi, ko_block) in scene.ko_blocks.iter().enumerate() {
            let jp_block = scene.jp_blocks.get(bi);
            let ko_lines_count = ko_block.lines.len();
            let jp_lines_count = jp_block.map(|b| b.lines.len()).unwrap_or(0);

            if ko_lines_count == 0 {
                continue;
            }

            // JP에서 F00F y로 수직 중앙 정렬한 경우, KO 행 수가 다르면 y 조정 필요
            // 공식: y_center = 8 + (max_lines - actual_lines) * 16
            let jp_expected_y = 8 + (scene.max_lines.saturating_sub(jp_lines_count)) * 16;
            let ko_expected_y = 8 + (scene.max_lines.saturating_sub(ko_lines_count)) * 16;

            // 현재 F00F y는 씬 셋업에서 설정된 값 (JP 기준)
            // KO 행 수가 달라졌으면 y 조정 제안
            if ko_lines_count != jp_lines_count && jp_expected_y != ko_expected_y {
                // 실제로 씬 셋업의 F00F y를 확인
                let _setup_has_f00f_y = scene.f0cc_h > 0; // 항상 true
                if ko_expected_y != jp_expected_y {
                    y_issues += 1;
                    println!(
                        "── {} ──  F00F y 중앙 정렬",
                        scene.setup_id
                    );
                    println!(
                        "  이유: JP {}행 → KO {}행 ({}행 박스), y 중앙 정렬 불일치",
                        jp_lines_count, ko_lines_count, scene.max_lines
                    );
                    println!(
                        "  제안: F00F y={} → y={} (수직 중앙: 8 + ({}-{})×16)",
                        jp_expected_y, ko_expected_y, scene.max_lines, ko_lines_count
                    );
                    println!();
                }
            }
        }
    }

    // === 수평 정렬 진단 (F00F x) ===
    // JP의 정렬도 계산해서 "우리가 만든 문제"만 분리
    let mut x_ko_only = 0usize; // F0CC 확장으로 생긴 문제
    let mut x_worse = 0usize; // JP→KO 텍스트 차이로 악화
    for scene in &scenes {
        for (bi, ko_block) in scene.ko_blocks.iter().enumerate() {
            let jp_block = scene.jp_blocks.get(bi);
            if ko_block.lines.is_empty() {
                continue;
            }

            let ko_max_g = ko_block
                .lines
                .iter()
                .filter(|l| l.scale_pct <= 100)
                .map(|l| l.glyph_count)
                .max()
                .unwrap_or(0);
            let jp_max_g = jp_block
                .map(|b| {
                    b.lines
                        .iter()
                        .filter(|l| l.scale_pct <= 100)
                        .map(|l| l.glyph_count)
                        .max()
                        .unwrap_or(0)
                })
                .unwrap_or(0);

            if ko_max_g == 0 {
                continue;
            }

            let current_x = ko_block.f00f_x as usize;
            let ko_text_w = ko_max_g * 32;
            let jp_text_w = jp_max_g * 32;
            let box_w = scene.f0cc_w as usize;

            // JP에서의 여백 vs KO에서의 여백
            let jp_right_space =
                (box_w as isize) - (current_x as isize) - (jp_text_w as isize) - 8;
            let ko_right_space =
                (box_w as isize) - (current_x as isize) - (ko_text_w as isize) - 8;
            let jp_left_space = current_x as isize - 8;

            // 이상적 x
            let ko_avail = box_w.saturating_sub(16);
            let ko_ideal_x = if ko_avail > ko_text_w {
                (ko_avail - ko_text_w) / 2 + 8
            } else {
                8
            };
            let ko_diff = (current_x as isize - ko_ideal_x as isize).unsigned_abs();
            let jp_ideal_x = if ko_avail > jp_text_w {
                (ko_avail - jp_text_w) / 2 + 8
            } else {
                8
            };
            let jp_diff = (current_x as isize - jp_ideal_x as isize).unsigned_abs();

            // 32px 이상 차이만
            if ko_diff < 32 {
                continue;
            }

            // JP에서도 동일한 수준의 불일치면 원본 의도 → 스킵
            if jp_diff >= ko_diff.saturating_sub(16) {
                continue;
            }

            // 분류
            let category = if ko_right_space > 64 && jp_right_space <= 32 {
                x_ko_only += 1;
                "KO전용: F0CC 확장으로 오른쪽 빈 공간 발생"
            } else if ko_right_space < -16 {
                x_worse += 1;
                "악화: KO 텍스트 길이로 오른쪽 넘침"
            } else {
                x_worse += 1;
                "악화: KO 텍스트 길이로 정렬 틀어짐"
            };

            println!(
                "── {} 블록{} ──  {}",
                scene.setup_id,
                bi + 1,
                category
            );
            println!(
                "  대사창 {}px, JP텍스트 {}px({}자), KO텍스트 {}px({}자)",
                box_w, jp_text_w, jp_max_g, ko_text_w, ko_max_g
            );
            println!(
                "  F00F x={}, 좌여백={}px, JP우여백={}px, KO우여백={}px",
                current_x, jp_left_space, jp_right_space, ko_right_space
            );
            println!(
                "  제안: F00F x={} → x={} (중앙 정렬)",
                current_x, ko_ideal_x
            );
            println!();
        }
    }

    println!("=== 요약 ===");
    println!("  전체 씬: {}  문제 씬: {}", scenes.len(), problem_count);
    println!("  너비 초과 행: {}건", total_w);
    println!("  행 수 초과 행: {}건", total_h);
    if y_issues > 0 {
        println!("  F00F y 수직 중앙 제안: {}건", y_issues);
    }
    if x_ko_only + x_worse > 0 {
        println!(
            "  F00F x 수평 정렬: KO전용 {}건, 악화 {}건",
            x_ko_only, x_worse
        );
    }

    Ok(())
}
