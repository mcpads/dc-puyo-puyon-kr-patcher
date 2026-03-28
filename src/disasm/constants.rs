//! 상수 값 역참조 검색.
//!
//! MOV #imm, 리터럴 풀, 데이터 영역에서 특정 상수 값이 사용되는
//! 모든 위치를 찾아 반환한다.

use super::address::{AddressSpace, VAddr};
use super::analysis::{AddrType, AnalysisDb};
use crate::sh4::InstructionKind;

/// 상수가 나타나는 소스 유형.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConstSource {
    /// MOV #imm 명령어 주소
    MovImm(VAddr),
    /// 리터럴 풀 엔트리 주소
    LiteralPool(VAddr),
    /// 데이터 영역의 u32 LE 값 주소
    DataWord(VAddr),
}

/// 상수 참조 정보.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConstRef {
    /// 상수가 나타나는 주소
    pub addr: VAddr,
    /// 상수 소스 유형
    pub source: ConstSource,
    /// 포함된 함수 (있을 경우)
    pub function: Option<VAddr>,
}

/// 주어진 값이 사용되는 모든 위치를 검색한다.
///
/// 세 가지 경로를 탐색:
/// 1. MOV #imm 명령어 (i8 범위: -128..127, 부호 확장하여 비교)
/// 2. 리터럴 풀 엔트리
/// 3. 데이터 영역 u32 LE 값 (Code/LiteralPool/FunctionEntry로 분류된 주소는 제외)
pub fn find_constant_refs(
    db: &AnalysisDb,
    space: &AddressSpace,
    value: u32,
) -> Vec<ConstRef> {
    let mut results = Vec::new();

    // 1. MOV #imm 명령어 검색 (i8 범위만 해당)
    // MovImm의 imm은 i8이며, 실행 시 32비트로 부호 확장됨
    let imm_match: Option<i8> = if value <= 127 {
        Some(value as i8)
    } else if value >= 0xFFFF_FF80 {
        // 음수 i8의 부호 확장: 0xFFFFFF80..0xFFFFFFFF → -128..-1
        Some(value as i8)
    } else {
        None
    };

    if let Some(target_imm) = imm_match {
        for (&addr, line) in &db.instructions {
            if let InstructionKind::MovImm { imm, .. } = &line.instruction.kind
                && *imm == target_imm {
                    results.push(ConstRef {
                        addr,
                        source: ConstSource::MovImm(addr),
                        function: db.containing_function(addr),
                    });
                }
        }
    }

    // 2. 리터럴 풀 값 검색
    for (&pool_addr, &pool_value) in &db.literal_pool_values {
        if pool_value == value {
            results.push(ConstRef {
                addr: pool_addr,
                source: ConstSource::LiteralPool(pool_addr),
                function: db.containing_function(pool_addr),
            });
        }
    }

    // 3. 데이터 영역 검색 (Code/LiteralPool/FunctionEntry는 제외)
    let data_addrs = space.find_u32_le(value);
    for addr in data_addrs {
        let skip = matches!(db.addr_types.get(&addr), Some(AddrType::Code) | Some(AddrType::LiteralPool) | Some(AddrType::FunctionEntry));
        if !skip {
            // 리터럴 풀에서 이미 찾은 주소는 중복 방지
            let already_found = results.iter().any(|r| r.addr == addr);
            if !already_found {
                results.push(ConstRef {
                    addr,
                    source: ConstSource::DataWord(addr),
                    function: db.containing_function(addr),
                });
            }
        }
    }

    // 주소순 정렬
    results.sort_by_key(|r| r.addr);
    results
}

/// 여러 상수 값을 한 번에 검색하는 편의 함수.
pub fn find_multiple_constants(
    db: &AnalysisDb,
    space: &AddressSpace,
    values: &[u32],
) -> Vec<(u32, Vec<ConstRef>)> {
    values
        .iter()
        .map(|&v| (v, find_constant_refs(db, space, v)))
        .collect()
}

#[cfg(test)]
#[path = "constants_tests.rs"]
mod tests;
