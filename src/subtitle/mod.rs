//! 오프닝 자막 엔티티 시스템 — CaveBuilder 기반 단일 패스 빌드.
//!
//! ## 패치 구성 (KO 독자 시스템)
//!
//! 1. **코드 케이브** (0xFF 링커 패딩): FSM 콜백 + 컨트롤러 + 데이터 테이블 + 파일 로딩 테이블
//! 2. **트램폴린** (0x8C0E8948, NOP 24B): JMP 기반 매 프레임 디투어
//! 3. **컨트롤러**: 매 프레임 타이밍 체크 → FSM 엔티티 스폰 → JMP 복귀
//! 4. **초기화 디투어** (0x0D8D6C): 자막 카운터 0 초기화
//! 5. **파일 로딩 테이블**: entry[1-10] UV/status 갱신
//!
//! ## 빌드 파이프라인
//!
//! ```text
//! 1. bake_subtitle()             → UV rect 수집 (원본 디스크)
//! 2. build_subtitle_system(bin, uv_rects) → CaveOutput
//! 3. cave_output.apply(bin)      → cave + 외부 패치 1회 적용
//! 4. write_file_at(bin)          → 디스크 1회 기록
//! ```

pub mod cave_builder;
pub mod code_gen;
pub mod constants;
pub mod file_table;

use anyhow::{ensure, Context, Result};

use cave_builder::{CaveBuilder, CaveOutput, ExternalPatch};
use constants::*;

/// 동적으로 생성된 FSM 데이터 테이블 (strip 수 기반)
struct SceneData {
    scene_map: [u8; MAX_TABLE_ENTRIES],
    scene_count: [u8; MAX_TABLE_ENTRIES],
    spawn_timing: [u8; MAX_TABLE_ENTRIES * 2],   // u16 LE × 22
    dismiss_timing: [u8; MAX_TABLE_ENTRIES * 2],  // u16 LE × 22
    max_subtitles: i8,
}

/// BakeResult에서 strip 수를 읽어 per-spawn 데이터를 동적 생성.
///
/// 각 씬의 display duration을 strip 수로 균등 분할하여 시간 순차 표시.
fn expand_scene_data(
    uv_rects: &[(String, crate::opening::BakeResult)],
) -> SceneData {
    let mut scene_map = [0u8; MAX_TABLE_ENTRIES];
    let mut scene_count = [0u8; MAX_TABLE_ENTRIES];
    let mut spawn_timing = [0u8; MAX_TABLE_ENTRIES * 2];
    let mut dismiss_timing = [0u8; MAX_TABLE_ENTRIES * 2];

    let mut idx = 0usize; // 현재 spawn 인덱스

    // 각 씬별 자막 strip 확장. region[0] 배경은 표시하지 않는다.
    for scene_idx in 0..10 {
        let scene_name = SCENE_ORDER[scene_idx];
        let strip_count = uv_rects
            .iter()
            .find(|(name, _)| name == scene_name)
            .map(|(_, r)| r.strips.len())
            .unwrap_or(1); // 미베이킹 씬은 1 strip

        let scene_spawn = SCENE_SPAWN_FRAMES[scene_idx];
        let scene_dismiss = SCENE_DISMISS_FRAMES[scene_idx];
        let duration = scene_dismiss - scene_spawn;

        for strip_idx in 0..strip_count {
            if idx >= MAX_TABLE_ENTRIES {
                break;
            }
            scene_map[idx] = SCENE_TEXTURE_IDS[scene_idx];
            scene_count[idx] = (strip_idx + 1) as u8; // 1-based region index

            // strip별 타이밍: scene duration을 strip 수로 균등 분할
            let strip_spawn =
                scene_spawn + (strip_idx as u16 * duration) / strip_count as u16;
            let strip_dismiss =
                scene_spawn + ((strip_idx as u16 + 1) * duration) / strip_count as u16;

            spawn_timing[idx * 2..idx * 2 + 2].copy_from_slice(&strip_spawn.to_le_bytes());
            dismiss_timing[idx * 2..idx * 2 + 2]
                .copy_from_slice(&strip_dismiss.to_le_bytes());
            idx += 1;
        }
    }

    let max_subtitles = idx as i8;

    // 남은 엔트리 패딩
    for i in idx..MAX_TABLE_ENTRIES {
        // spawn_timing: sentinel 0x7FFF
        spawn_timing[i * 2..i * 2 + 2].copy_from_slice(&0x7FFFu16.to_le_bytes());
        // dismiss_timing: sentinel 0x7FFF
        dismiss_timing[i * 2..i * 2 + 2].copy_from_slice(&0x7FFFu16.to_le_bytes());
    }

    SceneData {
        scene_map,
        scene_count,
        spawn_timing,
        dismiss_timing,
        max_subtitles,
    }
}

/// 자막 FSM이 실제로 로드되는 OPENING 텍스처의 자막 region만 참조하는지 검증.
fn validate_scene_data(scene_data: &SceneData) -> Result<()> {
    let active_count = scene_data.max_subtitles as usize;
    ensure!(
        active_count <= MAX_TABLE_ENTRIES,
        "자막 스폰 수({active_count})가 테이블 한도({MAX_TABLE_ENTRIES})를 초과"
    );

    for index in 0..active_count {
        let texture_id = scene_data.scene_map[index] as usize;
        let region = scene_data.scene_count[index];
        ensure!(
            (1..FILE_TABLE_JP_COUNT).contains(&texture_id),
            "자막[{index}] texture entry[{texture_id}]가 로딩 테이블 범위를 벗어남"
        );
        ensure!(
            region > 0,
            "자막[{index}]가 배경 region[0]을 참조함"
        );
    }

    Ok(())
}

/// 오프닝 자막 시스템 전체를 빌드하여 CaveOutput으로 반환.
///
/// `jp_bin`: JP 원본 1ST_READ.BIN (읽기 전용 — 파일 테이블 복사 + init litpool 읽기)
/// `uv_rects`: 베이킹된 UV 좌표 (빈 슬라이스면 하드코딩 UV 폴백)
pub fn build_subtitle_system(
    jp_bin: &[u8],
    uv_rects: &[(String, crate::opening::BakeResult)],
) -> Result<CaveOutput> {
    let mut cave = CaveBuilder::new(CODE_CAVE_DC, CODE_CAVE_FILE, CODE_CAVE_SIZE);

    // ================================================================
    // 0. 동적 scene 데이터 생성 (strip 수 기반)
    // ================================================================
    let scene_data = expand_scene_data(uv_rects);
    validate_scene_data(&scene_data)?;

    // ================================================================
    // 1. FSM 콜백 코드 (SH-4 어셈블러로 생성)
    // ================================================================
    cave.begin_block("fsm_code");
    let (fsm_bytes, fsm_relocs) = code_gen::build_fsm_callback();
    let fsm_start = cave.cursor();
    cave.emit(&fsm_bytes);

    // FSM 리터럴풀 릴로케이션 (어셈블러가 배치한 센티넬 위치에 실제 주소 패치)
    cave.add_reloc(fsm_start + fsm_relocs.coords, "coords");
    cave.add_reloc(fsm_start + fsm_relocs.dismiss_timing, "fsm_timing");
    cave.add_reloc(fsm_start + fsm_relocs.scene_map, "scene_map");
    cave.add_reloc(fsm_start + fsm_relocs.scene_count, "scene_count");

    // 좌표 테이블 (21 × {u16 x=321, u16 y=414})
    cave.begin_block("coords");
    for _ in 0..FSM_COORDS_COUNT {
        cave.emit(&FSM_COORDS_DEFAULT.0.to_le_bytes());
        cave.emit(&FSM_COORDS_DEFAULT.1.to_le_bytes());
    }

    // ================================================================
    // 2. KO 데이터 테이블 (동적 생성)
    // ================================================================
    cave.begin_block("fsm_timing");
    cave.emit(&scene_data.dismiss_timing);

    cave.begin_block("scene_map");
    cave.emit(&scene_data.scene_map);

    cave.align2();

    cave.begin_block("scene_count");
    cave.emit(&scene_data.scene_count);

    // ================================================================
    // 3. KO 스폰 타이밍 + 자막 카운터 + 컨트롤러
    // ================================================================
    cave.begin_block("spawn_timing");
    cave.emit(&scene_data.spawn_timing);

    cave.align4();

    cave.begin_block("subtitle_counter");
    cave.emit_u32(0x00000000);

    cave.begin_block("controller");
    let controller_bytes = code_gen::build_controller(
        cave.symbol_dc("subtitle_counter").unwrap(),
        FRAME_COUNTER_RAM,
        cave.symbol_dc("spawn_timing").unwrap(),
        cave.symbol_dc("fsm_code").unwrap(),
        FN_TASK_SPAWN,
        0x0138,
        TRAMPOLINE_RETURN_DC,
        scene_data.max_subtitles,
    );
    cave.emit(&controller_bytes);

    // ================================================================
    // 4. 파일 로딩 테이블
    // ================================================================
    file_table::emit_file_table(&mut cave, jp_bin, uv_rects);

    // ================================================================
    // 5. 초기화 코드 (코드 케이브 내)
    // ================================================================
    cave.align4();
    cave.begin_block("init_code");
    let init_cave_dc = cave.cursor_dc();
    let subtitle_ctr_dc = cave.symbol_dc("subtitle_counter").unwrap();
    let orig_r2 = u32::from_le_bytes(
        jp_bin[INIT_LITPOOL_R2_FILE..INIT_LITPOOL_R2_FILE + 4]
            .try_into()
            .unwrap(),
    );
    let orig_r1 = u32::from_le_bytes(
        jp_bin[INIT_LITPOOL_R1_FILE..INIT_LITPOOL_R1_FILE + 4]
            .try_into()
            .unwrap(),
    );
    let return_dc: u32 = crate::addr::RAM_BASE + (INIT_DETOUR_FILE + 4) as u32;
    let init_bytes =
        code_gen::build_init_code(init_cave_dc, subtitle_ctr_dc, orig_r2, orig_r1, return_dc);
    cave.emit(&init_bytes);

    // ================================================================
    // 6. 외부 패치 등록
    // ================================================================

    // 6a. 프롤로그 재구성
    cave.add_external_patch(ExternalPatch {
        file_offset: PROLOGUE_FILE,
        expected: Some(PROLOGUE_JP.to_vec()),
        data: PROLOGUE_KO.to_vec(),
    });

    // 6a-2. 프롤로그 함수 포인터 (진입점 0x89C0 → 0x89B8)
    cave.add_external_patch(ExternalPatch {
        file_offset: PROLOGUE_FUNCPTR_FILE,
        expected: Some(PROLOGUE_FUNCPTR_JP.to_vec()),
        data: PROLOGUE_FUNCPTR_KO.to_vec(),
    });

    // 6b. 프레임 카운터 중복 증가 제거
    cave.add_external_patch(ExternalPatch {
        file_offset: COUNTER_INC_PATCH_1_FILE,
        expected: Some(COUNTER_INC_PATCH_1_JP.to_vec()),
        data: COUNTER_INC_PATCH_1_KO.to_vec(),
    });
    cave.add_external_patch(ExternalPatch {
        file_offset: COUNTER_INC_PATCH_2_FILE,
        expected: Some(COUNTER_INC_PATCH_2_JP.to_vec()),
        data: COUNTER_INC_PATCH_2_KO.to_vec(),
    });

    // 6c. 트램폴린
    // JP NOP 패딩 바이트가 [0x09,0x00] 또는 [0x00,0x09] 혼재하므로 expected=None
    let controller_dc = cave.symbol_dc("controller").unwrap();
    let trampoline = code_gen::build_trampoline_ko(controller_dc);
    cave.add_external_patch(ExternalPatch {
        file_offset: TRAMPOLINE_FILE,
        expected: None,
        data: trampoline,
    });

    // 6d. init detour (EN 방식 인라인 — 리터럴풀 미침범)
    // NOP 패딩(0x8D8A)에 카운터 리셋 코드를 인라인 배치.
    // 2회차 오프닝 진입 시 subtitle_counter를 0으로 리셋하여 자막 재표시.
    let subtitle_ctr_dc = cave.symbol_dc("subtitle_counter").unwrap();
    cave.add_external_patch(ExternalPatch {
        file_offset: INIT_DETOUR_FILE,
        expected: Some(INIT_DETOUR_JP.to_vec()),
        data: INIT_DETOUR_KO.to_vec(),
    });
    cave.add_external_patch(ExternalPatch {
        file_offset: INIT_INLINE_FILE,
        expected: None, // NOP 패딩 (0x00/0x09 혼재)
        data: code_gen::build_inline_init(subtitle_ctr_dc).to_vec(),
    });

    // 6e. 파일 테이블 pointer 리다이렉트
    let file_table_dc = cave.symbol_dc("file_table").unwrap();
    cave.add_external_patch(ExternalPatch {
        file_offset: FILE_TABLE_PTR_FILE,
        expected: Some(0x8C17E3CCu32.to_le_bytes().to_vec()),
        data: file_table_dc.to_le_bytes().to_vec(),
    });

    // ================================================================
    // 7. Finalize — 심볼 해결 + 크기 검증
    // ================================================================
    cave.finalize()
        .context("오프닝 자막 코드 케이브 빌드 실패")
}

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
