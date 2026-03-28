//! 함수 경계 탐지.
//!
//! SH-4 프롤로그 패턴 스캔 및 Call xref 기반 함수 등록.

use super::address::{AddressSpace, VAddr};
use super::analysis::{AddrType, AnalysisDb, XRefKind};

/// STS.L PR,@-R15 옵코드 (리틀엔디언 u16).
/// 함수 프롤로그의 대표적 패턴 — PR(복귀 주소)을 스택에 저장.
const STS_L_PR_AT_MINUS_R15: u16 = 0x4F22;

/// 주소 범위를 스캔하여 SH-4 함수 프롤로그를 탐지한다.
///
/// `STS.L PR,@-R15` (0x4F22) 패턴을 찾아 함수 엔트리로 등록.
/// 이미 등록된 주소는 건너뛴다.
pub fn detect_functions(
    space: &AddressSpace,
    db: &mut AnalysisDb,
    start: VAddr,
    end: VAddr,
) {
    let mut pc = start;
    // SH-4 명령어는 2바이트 정렬
    while pc < end {
        // 데이터/리터럴풀 영역은 건너뛴다 (false positive 방지)
        if matches!(db.addr_types.get(&pc), Some(AddrType::Data) | Some(AddrType::LiteralPool)) {
            pc += 2;
            continue;
        }
        if !db.functions.contains(&pc)
            && let Some(opcode) = space.read_u16_le(pc)
            && opcode == STS_L_PR_AT_MINUS_R15 {
                db.mark_function(pc, None);
            }
        pc += 2;
    }
}

/// 모든 Call xref의 대상 주소를 함수로 등록한다.
///
/// 재귀 디스어셈블리 이후 호출하면 BSR/JSR 대상 중
/// 아직 등록되지 않은 함수를 보완할 수 있다.
pub fn register_call_targets(db: &mut AnalysisDb) {
    // xrefs_to를 순회하면서 Call 타입의 대상 주소를 수집
    // (borrow checker 때문에 먼저 수집 후 등록)
    let call_targets: Vec<VAddr> = db
        .xrefs_to
        .iter()
        .filter_map(|(&target, xrefs)| {
            let has_call = xrefs.iter().any(|x| matches!(x.kind, XRefKind::Call));
            if has_call && !db.functions.contains(&target) {
                Some(target)
            } else {
                None
            }
        })
        .collect();

    for addr in call_targets {
        db.mark_function(addr, None);
    }
}

#[cfg(test)]
#[path = "functions_tests.rs"]
mod tests;
