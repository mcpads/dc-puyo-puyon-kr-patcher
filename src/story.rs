//! 스토리 텍스트 relocation 모듈.
//!
//! 원본 스토리 영역의 3단계 포인터 구조를 파싱하고,
//! 한국어 번역 텍스트로 교체 후 전체를 재배치한다.

use std::collections::HashSet;
use std::path::Path;

use anyhow::{Context, Result};

use crate::font::{self, GlyphMapping};
use crate::text::control;
use crate::text::encode;
use crate::text::script::ScriptEntry;

// ---------------------------------------------------------------------------
// 스토리 영역 상수
// ---------------------------------------------------------------------------

/// 씬 데이터 배치 시작 오프셋 (1ST_READ.BIN 내).
///
/// 0x120B18~0x124D40 영역에는 씬/서브테이블에 속하지 않는 독립 데이터 테이블이
/// 존재한다 (394개 코드가 직접 참조하는 에피소드 상태·포인터 배열).
/// 이 영역을 보존하기 위해 씬 배치는 첫 번째 씬 데이터 시작점(0x124D40)부터 수행.
///
/// 참고: docs/44_story_region_independent_data.md
pub(crate) const STORY_START: usize = 0x124D40;

/// Master table 시작 오프셋. 이 앞까지가 대화+서브테이블 데이터 공간.
const MASTER_TABLE_OFFSET: usize = 0x12F770;

/// Master table 엔트리 수.
const MASTER_TABLE_COUNT: usize = 28;

/// 1ST_READ.BIN이 로드되는 RAM 시작 주소.
const RAM_BASE: usize = crate::addr::RAM_BASE as usize;

/// 스토리 영역 총 크기 (대화 + 서브테이블).
pub(crate) const STORY_REGION_SIZE: usize = MASTER_TABLE_OFFSET - STORY_START;

/// 번역 엔트리 (빌드용).
pub(crate) struct PatchEntry {
    pub(crate) id: String,
    pub(crate) offset: usize,
    pub(crate) raw_bytes: Vec<u8>,
    pub(crate) ko: String,
}

/// Master table 한 엔트리의 파싱 결과.
struct StoryMasterEntry {
    /// 서브테이블 파일 오프셋.
    subtable_offset: usize,
    /// 각 씬의 파일 오프셋 (서브테이블에서 읽은 RAM 포인터를 변환).
    scene_offsets: Vec<usize>,
}

// ---------------------------------------------------------------------------
// 스토리 relocation
// ---------------------------------------------------------------------------

/// Master table + 서브테이블 구조 파싱.
fn parse_story_layout(bin: &[u8]) -> Result<Vec<StoryMasterEntry>> {
    let mut entries = Vec::with_capacity(MASTER_TABLE_COUNT);

    for i in 0..MASTER_TABLE_COUNT {
        let ptr_off = MASTER_TABLE_OFFSET + i * 4;
        let ram_addr = u32::from_le_bytes(
            bin.get(ptr_off..ptr_off + 4)
                .with_context(|| format!("Master[{}] 포인터 읽기 범위 초과 (0x{:X})", i, ptr_off))?
                .try_into()
                .context("Master 테이블 포인터 읽기 실패")?
        ) as usize;
        let subtable_offset = ram_addr
            .checked_sub(RAM_BASE)
            .with_context(|| format!("Master[{}] RAM 주소 0x{:08X} 변환 실패", i, ram_addr))?;

        // 서브테이블: u32 포인터 배열, NULL(0) 종료
        let mut scene_offsets = Vec::new();
        let mut pos = subtable_offset;
        loop {
            if pos + 4 > bin.len() {
                anyhow::bail!("Master[{}] 서브테이블이 바이너리 범위 밖 (0x{:X})", i, pos);
            }
            let ptr = u32::from_le_bytes(
                bin[pos..pos + 4].try_into()
                    .context("서브테이블 포인터 읽기 실패")?
            );
            if ptr == 0 {
                break;
            }
            let file_off = (ptr as usize)
                .checked_sub(RAM_BASE)
                .with_context(|| {
                    format!("Master[{}] 씬 포인터 0x{:08X} 변환 실패", i, ptr)
                })?;
            scene_offsets.push(file_off);
            pos += 4;
        }

        entries.push(StoryMasterEntry {
            subtable_offset,
            scene_offsets,
        });
    }

    Ok(entries)
}

/// 스토리 영역 전체를 relocation하여 한국어 텍스트 삽입.
///
/// 각 씬의 원본 바이트에서 PatchEntry에 해당하는 부분만 한국어 인코딩으로
/// 교체(splice)하고, 모든 씬과 서브테이블을 순차적으로 재배치한다.
/// Master table 포인터도 갱신한다.
///
/// 반환: (패치 성공 수, 건너뜀 수)
pub(crate) fn relocate_story(
    bin: &mut [u8],
    entries: &[PatchEntry],
    mapping: &GlyphMapping,
) -> Result<(usize, usize)> {
    let layout = parse_story_layout(bin)?;

    // Master 엔트리를 메모리 순서로 정렬 (첫 씬 오프셋 기준)
    let mut master_order: Vec<usize> = (0..MASTER_TABLE_COUNT).collect();
    master_order.sort_by_key(|&i| {
        layout[i]
            .scene_offsets
            .first()
            .copied()
            .unwrap_or(usize::MAX)
    });

    // ── Phase 1: 씬 블롭 빌드 ──────────────────────────────────────────
    // 각 씬의 KO 인코딩된 바이트 데이터를 미리 생성.
    struct SceneBlob {
        master_idx: usize,
        scene_idx: usize,
        data: Vec<u8>,
    }
    let mut blobs: Vec<SceneBlob> = Vec::new();
    let mut patched = 0usize;
    let mut skipped = 0usize;

    // 씬 경계를 넘는 패치가 있는 master 추적 (Phase 3에서 연속 배치 필요)
    let mut cross_boundary_masters: HashSet<usize> = HashSet::new();

    for &master_idx in &master_order {
        let master = &layout[master_idx];

        // 씬 경계를 넘는 패치 추적: 이전 씬의 패치가 이 씬 영역을 이미 소비한 경우
        // consumed_until = 이전 씬 패치가 소비한 최대 오프셋
        let mut consumed_until = 0usize;

        for (scene_idx, &scene_start) in master.scene_offsets.iter().enumerate() {
            let scene_end = if scene_idx + 1 < master.scene_offsets.len() {
                master.scene_offsets[scene_idx + 1]
            } else {
                master.subtable_offset
            };

            // 이 씬의 실제 시작점: 이전 패치가 소비한 영역 이후
            let effective_start = scene_start.max(consumed_until);

            // 이 씬에 속하는 패치 + 이 씬에서 시작하여 경계를 넘는 패치 포함
            let scene_patches: Vec<&PatchEntry> = entries
                .iter()
                .filter(|e| e.offset >= effective_start && e.offset < scene_end)
                .collect();

            // 씬 바이트를 splice하면서 재구성
            let mut scene_data = Vec::new();
            let mut cursor = effective_start;
            for patch in &scene_patches {
                if patch.offset > cursor {
                    scene_data.extend_from_slice(&bin[cursor..patch.offset]);
                }
                match encode::encode_ko(&patch.ko, mapping) {
                    Ok(encoded) => {
                        scene_data.extend_from_slice(&encoded);
                        patched += 1;
                    }
                    Err(e) => {
                        eprintln!("  경고: {} 인코딩 실패: {}", patch.id, e);
                        scene_data.extend_from_slice(&blank_entry_bytes(&patch.raw_bytes));
                        skipped += 1;
                    }
                }
                cursor = patch.offset + patch.raw_bytes.len();
            }

            // 패치가 씬 경계를 넘었으면 확장 범위까지 포함
            let effective_end = scene_end.max(cursor);
            if cursor < effective_end {
                scene_data.extend_from_slice(&bin[cursor..effective_end]);
            }

            // 다음 씬이 건너뛸 영역 기록
            if effective_end > scene_end {
                consumed_until = effective_end;
                cross_boundary_masters.insert(master_idx);
            }

            blobs.push(SceneBlob { master_idx, scene_idx, data: scene_data });
        }
    }

    // ── Phase 2: 서브테이블 홀 맵 ──────────────────────────────────────
    // 서브테이블은 원래 주소에 유지 — 게임 엔진이 직접 참조하므로 이동 불가.
    struct Hole {
        start: usize,
        size: usize,
    }
    let mut holes: Vec<Hole> = layout.iter().map(|m| {
        let size = (m.scene_offsets.len() + 1) * 4; // 씬 포인터 + NULL 종료
        Hole { start: m.subtable_offset, size }
    }).collect();
    holes.sort_by_key(|h| h.start);

    let subtable_total: usize = holes.iter().map(|h| h.size).sum();
    let scene_budget = STORY_REGION_SIZE - subtable_total;
    let scene_total: usize = blobs.iter().map(|b| b.data.len()).sum();

    if scene_total > scene_budget {
        anyhow::bail!(
            "스토리 영역 오버플로: 씬 {}B > 가용 {}B (서브테이블 {}B 고정)\n\
             번역 텍스트가 원본 영역에 들어가지 않습니다",
            scene_total, scene_budget, subtable_total
        );
    }

    // ── Phase 3: 씬 배치 — 서브테이블 홀 보존 + 씬 경계 보장 ────────
    //
    // 제약:
    // 1. 서브테이블 주소 고정 (게임 엔진 하드코딩 참조)
    // 2. 씬 경계를 넘는 패치가 있는 master → 해당 씬들 연속 배치 필수
    // 3. 나머지 씬은 독립 배치 가능 (게임이 포인터로 찾음)
    //
    // 전략: 홈 갭(서브테이블 직전 공간)에 먼저 배치 → 초과분은 남은 갭에 개별 배치

    // 스토리 영역 초기화
    for b in &mut bin[STORY_START..MASTER_TABLE_OFFSET] {
        *b = 0;
    }

    // 서브테이블 홀 (중복 제거)
    let mut unique_holes: Vec<(usize, usize)> = Vec::new();
    {
        let mut seen = HashSet::new();
        for h in &holes {
            if seen.insert(h.start) {
                unique_holes.push((h.start, h.start + h.size));
            }
        }
        unique_holes.sort_by_key(|&(s, _)| s);
    }

    // cross_boundary_masters: Phase 1에서 실제 씬 경계 초과가 감지된 master
    // (consumed_until 발동 = 패치 raw_bytes가 다음 씬 영역까지 침범)

    // 홈 갭 계산
    let mut subtable_order: Vec<usize> = (0..MASTER_TABLE_COUNT).collect();
    subtable_order.sort_by_key(|&i| layout[i].subtable_offset);

    struct HomeGap { master_idx: usize, start: usize, size: usize }
    let mut home_gaps: Vec<HomeGap> = Vec::new();
    let mut prev_end = STORY_START;
    for &mi in &subtable_order {
        let sub_start = layout[mi].subtable_offset;
        let gap_size = sub_start.saturating_sub(prev_end);
        home_gaps.push(HomeGap { master_idx: mi, start: prev_end, size: gap_size });
        let sub_size = (layout[mi].scene_offsets.len() + 1) * 4;
        prev_end = (sub_start + sub_size).max(prev_end);
    }

    // 각 master의 블록 크기
    let master_block_size: Vec<usize> = (0..MASTER_TABLE_COUNT).map(|mi| {
        blobs.iter().filter(|b| b.master_idx == mi).map(|b| b.data.len()).sum()
    }).collect();

    // Pass 1: 홈 갭에 맞는 master → 연속 블록으로 배치
    let mut scene_addrs: std::collections::HashMap<(usize, usize), usize> = std::collections::HashMap::new();
    let mut placed_regions: Vec<(usize, usize)> = Vec::new();
    let mut overflow_blobs: Vec<usize> = Vec::new(); // blobs[] 인덱스

    for hg in &home_gaps {
        let mi = hg.master_idx;
        let total = master_block_size[mi];
        if total == 0 { continue; }

        if total <= hg.size {
            // 홈 갭에 연속 배치
            let mut cursor = hg.start;
            for blob in blobs.iter().filter(|b| b.master_idx == mi) {
                bin[cursor..cursor + blob.data.len()].copy_from_slice(&blob.data);
                scene_addrs.insert((blob.master_idx, blob.scene_idx), cursor);
                cursor += blob.data.len();
            }
            placed_regions.push((hg.start, hg.start + total));
        } else if cross_boundary_masters.contains(&mi) {
            // 씬 경계 초과 master → 연속 블록 필수, 남은 갭에서 찾기
            overflow_blobs.extend(
                blobs.iter().enumerate()
                    .filter(|(_, b)| b.master_idx == mi)
                    .map(|(i, _)| i)
            );
            // 마커: 이 master의 블롭들은 연속 배치 필요
        } else {
            // 씬 경계 초과 없는 master → 개별 씬 배치 가능
            overflow_blobs.extend(
                blobs.iter().enumerate()
                    .filter(|(_, b)| b.master_idx == mi)
                    .map(|(i, _)| i)
            );
        }
    }

    // Pass 2: 오버플로우 → 남은 갭에 배치
    if !overflow_blobs.is_empty() {
        // 남은 갭 계산
        let mut occupied: Vec<(usize, usize)> = unique_holes.clone();
        occupied.extend(&placed_regions);
        occupied.sort_by_key(|&(s, _)| s);
        let mut free_gaps: Vec<(usize, usize)> = Vec::new();
        let mut pe = STORY_START;
        for &(s, e) in &occupied {
            if s > pe { free_gaps.push((pe, s - pe)); }
            pe = pe.max(e);
        }
        if pe < MASTER_TABLE_OFFSET { free_gaps.push((pe, MASTER_TABLE_OFFSET - pe)); }

        // 씬 경계 초과 master → 연속 블록으로 배치 (결정적 순서 보장)
        let mut overflow_master_list: Vec<usize> = overflow_blobs.iter()
            .map(|&bi| blobs[bi].master_idx).collect::<HashSet<_>>().into_iter().collect();
        overflow_master_list.sort();
        let mut individual_blobs: Vec<usize> = Vec::new();

        for &mi in &overflow_master_list {
            if cross_boundary_masters.contains(&mi) {
                // 연속 블록 필수
                let total = master_block_size[mi];
                let gap = free_gaps.iter_mut().find(|g| g.1 >= total);
                match gap {
                    Some(g) => {
                        let mut cursor = g.0;
                        for blob in blobs.iter().filter(|b| b.master_idx == mi) {
                            bin[cursor..cursor + blob.data.len()].copy_from_slice(&blob.data);
                            scene_addrs.insert((blob.master_idx, blob.scene_idx), cursor);
                            cursor += blob.data.len();
                        }
                        placed_regions.push((g.0, cursor));
                        g.0 = cursor;
                        g.1 -= total;
                    }
                    None => anyhow::bail!(
                        "Master[{}] 연속 블록 {}B 배치 실패 — 빈 갭 부족", mi, total
                    ),
                }
            } else {
                // 개별 배치 가능
                individual_blobs.extend(
                    overflow_blobs.iter()
                        .filter(|&&bi| blobs[bi].master_idx == mi)
                        .copied()
                );
            }
        }

        // 개별 씬 배치 (갭 재계산)
        if !individual_blobs.is_empty() {
            let mut occupied2: Vec<(usize, usize)> = unique_holes.clone();
            occupied2.extend(&placed_regions);
            occupied2.sort_by_key(|&(s, _)| s);
            let mut gaps2: Vec<(usize, usize)> = Vec::new();
            let mut pe2 = STORY_START;
            for &(s, e) in &occupied2 {
                if s > pe2 { gaps2.push((pe2, s - pe2)); }
                pe2 = pe2.max(e);
            }
            if pe2 < MASTER_TABLE_OFFSET { gaps2.push((pe2, MASTER_TABLE_OFFSET - pe2)); }

            for &bi in &individual_blobs {
                let blob = &blobs[bi];
                let len = blob.data.len();
                let gap = gaps2.iter_mut().find(|g| g.1 >= len);
                match gap {
                    Some(g) => {
                        bin[g.0..g.0 + len].copy_from_slice(&blob.data);
                        scene_addrs.insert((blob.master_idx, blob.scene_idx), g.0);
                        g.0 += len;
                        g.1 -= len;
                    }
                    None => anyhow::bail!(
                        "씬 배치 실패: Master[{}] scene[{}] ({}B)", blob.master_idx, blob.scene_idx, len
                    ),
                }
            }
        }

        let overflow_count: HashSet<usize> = overflow_blobs.iter()
            .map(|&bi| blobs[bi].master_idx).collect();
        println!("  오버플로우: {}개 master ({:?})",
            overflow_count.len(), overflow_count.iter().collect::<Vec<_>>());
    }

    let used = scene_total + subtable_total;
    let free = STORY_REGION_SIZE - used;
    println!(
        "  스토리 영역: {}/{} bytes 사용 (씬 {}B + 서브테이블 {}B 고정, 여유 {}B, {:.1}%)",
        used, STORY_REGION_SIZE, scene_total, subtable_total,
        free, used as f64 / STORY_REGION_SIZE as f64 * 100.0
    );

    // ── Phase 4: 서브테이블 in-place 갱신 ──────────────────────────────
    // 마스터 테이블 포인터는 변경하지 않음 — 게임 엔진의 하드코딩 참조 보존.
    // 서브테이블 내 씬 포인터만 새 주소로 갱신.
    for (master_idx, master) in layout.iter().enumerate() {
        let mut pos = master.subtable_offset;
        for scene_idx in 0..master.scene_offsets.len() {
            let addr = scene_addrs.get(&(master_idx, scene_idx))
                .with_context(|| format!("Master[{}] scene[{}] 주소 누락", master_idx, scene_idx))?;
            let ram_addr = (*addr + RAM_BASE) as u32;
            bin[pos..pos + 4].copy_from_slice(&ram_addr.to_le_bytes());
            pos += 4;
        }
        // NULL 종료
        bin[pos..pos + 4].copy_from_slice(&0u32.to_le_bytes());
    }

    Ok((patched, skipped))
}

/// 번역 JSON 로드 (스토리 필터링).
pub(crate) fn load_translations(translations_dir: &str, stories: &[u32]) -> Result<Vec<PatchEntry>> {
    let mut entries = Vec::new();
    let base = Path::new(translations_dir);

    for subdir in &["complete", "needs_human_review", "needs_review"] {
        let dir = base.join(subdir);
        if !dir.exists() {
            continue;
        }
        for fs_entry in std::fs::read_dir(&dir)? {
            let fs_entry = fs_entry?;
            let path = fs_entry.path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }

            // 스토리 파일 필터링
            let stem = path.file_stem().unwrap().to_string_lossy();
            if !stem.starts_with("story_") {
                continue;
            }
            if !stories.is_empty() {
                let num: Option<u32> = stem
                    .strip_prefix("story_")
                    .and_then(|s| s.parse().ok());
                match num {
                    Some(n) if stories.contains(&n) => {}
                    _ => continue,
                }
            }

            let content = std::fs::read_to_string(&path)
                .with_context(|| format!("{} 읽기 실패", path.display()))?;
            let dump: serde_json::Value = serde_json::from_str(&content)
                .with_context(|| format!("{} JSON 파싱 실패", path.display()))?;

            if let Some(arr) = dump.get("entries").and_then(|v| v.as_array()) {
                for val in arr {
                    let entry: ScriptEntry = serde_json::from_value(val.clone())
                        .with_context(|| format!("{} 엔트리 파싱 실패", path.display()))?;
                    let ko = match &entry.ko {
                        Some(k) if !k.is_empty() => k.clone(),
                        _ => continue,
                    };

                    // offset: "0x124DB0" → usize
                    let offset = usize::from_str_radix(
                        entry.offset.trim_start_matches("0x").trim_start_matches("0X"),
                        16,
                    ).with_context(|| format!("오프셋 파싱 실패: {}", entry.offset))?;

                    // raw_hex: "0B F0 05 00 ..." → Vec<u8>
                    let raw_bytes = parse_hex_bytes(&entry.raw_hex)?;

                    entries.push(PatchEntry {
                        id: entry.id,
                        offset,
                        raw_bytes,
                        ko,
                    });
                }
            }
        }
    }

    // 오프셋 기준 정렬
    entries.sort_by_key(|e| e.offset);

    // 오버랩 검증: 연속 엔트리 간 겹침이 없는지 확인
    for i in 0..entries.len().saturating_sub(1) {
        let end = entries[i].offset + entries[i].raw_bytes.len();
        if end > entries[i + 1].offset {
            anyhow::bail!(
                "패치 엔트리 오버랩 감지: '{}' (0x{:X}..0x{:X})과 '{}' (0x{:X}..0x{:X}) 겹침",
                entries[i].id,
                entries[i].offset,
                end,
                entries[i + 1].id,
                entries[i + 1].offset,
                entries[i + 1].offset + entries[i + 1].raw_bytes.len(),
            );
        }
    }

    Ok(entries)
}

/// 공백 구분 hex 문자열을 바이트 벡터로 변환.
pub(crate) fn parse_hex_bytes(hex: &str) -> Result<Vec<u8>> {
    hex.split_whitespace()
        .map(|h| u8::from_str_radix(h, 16).with_context(|| format!("hex 파싱 실패: '{}'", h)))
        .collect()
}

/// 번역 엔트리에서 HIRA/KATA/KANJI 렌더링 대상 문자 수집.
///
/// NUMBER 텍스처 기호는 별도로 리렌더링하므로 여기서 제외.
/// 엔진 특수코드(' '→0x013C, '…'→0x8000, '！'→0x8001)도 제외.
///
/// 사용 빈도 내림차순으로 정렬하여, 슬롯 초과 시 가장 드문 글자가 잘리도록 한다.
pub(crate) fn collect_chars_from_entries(entries: &[PatchEntry]) -> Vec<char> {
    use std::collections::HashMap;
    let mut freq: HashMap<char, usize> = HashMap::new();
    for entry in entries {
        let mut it = entry.ko.chars().peekable();
        while let Some(ch) = it.next() {
            match ch {
                '{' => {
                    for c in it.by_ref() {
                        if c == '}' { break; }
                    }
                }
                '%' => { it.next(); }
                '\\' => { it.next(); }
                ' ' | '\t' | '\n' | '\r' => {}
                _ => {
                    if !font::is_number_or_special(ch) {
                        *freq.entry(ch).or_insert(0) += 1;
                    }
                }
            }
        }
    }
    // 빈도 내림차순 → 동일 빈도면 문자 코드 오름차순 (안정적 순서)
    let mut sorted: Vec<char> = freq.keys().copied().collect();
    sorted.sort_by(|a, b| {
        freq[b].cmp(&freq[a]).then(a.cmp(b))
    });
    sorted
}

/// 인코딩 실패한 엔트리의 원본 바이트에서 ctrl 구조를 유지하고
/// 가시 글리프를 공백(0x013C)으로 치환한다.
pub(crate) fn blank_entry_bytes(raw: &[u8]) -> Vec<u8> {
    let mut result = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i + 1 < raw.len() {
        let word = u16::from_le_bytes([raw[i], raw[i + 1]]);
        if word >= 0xF000 {
            // ctrl 코드 — 그대로 복사 + 파라미터 워드
            result.extend_from_slice(&raw[i..i + 2]);
            i += 2;
            let params = control::param_count(word);
            for _ in 0..params {
                if i + 1 < raw.len() {
                    result.extend_from_slice(&raw[i..i + 2]);
                    i += 2;
                }
            }
        } else {
            // 가시 글리프 → 공백
            result.extend_from_slice(&0x013Cu16.to_le_bytes());
            i += 2;
        }
    }
    result
}

#[cfg(test)]
#[path = "story_tests.rs"]
mod tests;
