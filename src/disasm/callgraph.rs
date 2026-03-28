//! 콜 그래프 구축 및 출력.
//!
//! AnalysisDb의 XRef(Call) 정보를 기반으로 함수 간 호출 관계를 구성하고,
//! 트리 형태로 시각화한다.

use std::collections::{HashMap, HashSet};
use std::io::{self, Write};

use super::address::VAddr;
use super::analysis::{AnalysisDb, XRefKind};

/// 함수 간 호출 관계 그래프.
pub struct CallGraph {
    /// 함수 → 호출하는 함수 목록 (callee)
    edges_out: HashMap<VAddr, Vec<VAddr>>,
    /// 함수 → 호출하는 쪽 함수 목록 (caller)
    edges_in: HashMap<VAddr, Vec<VAddr>>,
}

impl CallGraph {
    /// 해당 함수가 호출하는 함수 목록 반환.
    pub fn callees(&self, func: VAddr) -> &[VAddr] {
        self.edges_out.get(&func).map_or(&[], |v| v.as_slice())
    }

    /// 해당 함수를 호출하는 함수 목록 반환.
    pub fn callers(&self, func: VAddr) -> &[VAddr] {
        self.edges_in.get(&func).map_or(&[], |v| v.as_slice())
    }
}

/// AnalysisDb에서 콜 그래프를 구축한다.
///
/// 모든 XRef 중 Call 종류만 필터링하고,
/// `containing_function()`으로 호출 원점 함수를 결정한다.
/// 엣지는 중복 제거 후 주소 순 정렬된다.
pub fn build_callgraph(db: &AnalysisDb) -> CallGraph {
    let mut edges_out: HashMap<VAddr, HashSet<VAddr>> = HashMap::new();
    let mut edges_in: HashMap<VAddr, HashSet<VAddr>> = HashMap::new();

    // 모든 xref를 순회하며 Call 타입만 수집
    for xrefs in db.xrefs_to.values() {
        for xref in xrefs {
            if xref.kind != XRefKind::Call {
                continue;
            }

            // 호출 명령어가 속한 함수 찾기
            let caller_func = match db.containing_function(xref.from) {
                Some(f) => f,
                None => continue, // 함수에 속하지 않는 호출은 무시
            };

            let callee_func = xref.to;

            // 자기 자신 호출(재귀)도 포함
            edges_out.entry(caller_func).or_default().insert(callee_func);
            edges_in.entry(callee_func).or_default().insert(caller_func);
        }
    }

    // HashSet → 정렬된 Vec으로 변환
    let edges_out = edges_out
        .into_iter()
        .map(|(k, v)| {
            let mut sorted: Vec<VAddr> = v.into_iter().collect();
            sorted.sort();
            (k, sorted)
        })
        .collect();

    let edges_in = edges_in
        .into_iter()
        .map(|(k, v)| {
            let mut sorted: Vec<VAddr> = v.into_iter().collect();
            sorted.sort();
            (k, sorted)
        })
        .collect();

    CallGraph { edges_out, edges_in }
}

/// 함수 이름을 반환한다. 라벨이 없으면 주소 형태로 생성.
fn func_name(db: &AnalysisDb, addr: VAddr) -> String {
    db.labels
        .get(&addr)
        .cloned()
        .unwrap_or_else(|| format!("sub_{addr:08X}"))
}

/// callee 트리를 재귀적으로 포맷한다.
///
/// - `line_prefix`: 현재 노드의 줄 앞에 붙일 문자열
/// - `child_indent`: 자식 노드의 커넥터 앞에 붙일 들여쓰기
/// - `visited`: 사이클 감지용 방문 집합
/// - `depth`: 현재 깊이 (0 = 루트)
/// - `max_depth`: 최대 깊이
#[allow(clippy::too_many_arguments)]
fn format_tree_recursive(
    graph: &CallGraph,
    db: &AnalysisDb,
    addr: VAddr,
    depth: usize,
    max_depth: usize,
    visited: &mut HashSet<VAddr>,
    lines: &mut Vec<String>,
    line_prefix: &str,
    child_indent: &str,
) {
    let name = func_name(db, addr);

    // 사이클 감지
    if visited.contains(&addr) {
        lines.push(format!("{line_prefix}{name} (재귀)"));
        return;
    }

    lines.push(format!("{line_prefix}{name}"));

    // 최대 깊이 도달 시 하위 탐색 중단
    if depth >= max_depth {
        return;
    }

    visited.insert(addr);

    let callees = graph.callees(addr);
    for (i, &callee) in callees.iter().enumerate() {
        let is_last = i == callees.len() - 1;
        let connector = if is_last { "└── " } else { "├── " };
        let next_child_indent = if is_last {
            format!("{child_indent}    ")
        } else {
            format!("{child_indent}│   ")
        };

        format_tree_recursive(
            graph,
            db,
            callee,
            depth + 1,
            max_depth,
            visited,
            lines,
            &format!("{child_indent}{connector}"),
            &next_child_indent,
        );
    }

    visited.remove(&addr);
}

/// callee 트리를 문자열로 포맷한다.
///
/// `root`에서 시작하여 `max_depth`까지 재귀적으로 호출 관계를 표시.
/// 사이클이 발견되면 "(재귀)"를 표시하고 중단한다.
pub fn format_callee_tree(
    graph: &CallGraph,
    db: &AnalysisDb,
    root: VAddr,
    max_depth: usize,
) -> String {
    let mut lines = Vec::new();
    let mut visited = HashSet::new();

    format_tree_recursive(
        graph, db, root, 0, max_depth, &mut visited, &mut lines, "", "",
    );

    lines.join("\n")
}

/// 콜 그래프를 출력한다.
///
/// - `focus`가 지정되면: 해당 함수의 caller 목록과 callee 트리를 출력
/// - `focus`가 없으면: caller가 없는 루트 함수 상위 20개를 depth 3으로 출력
pub fn write_callgraph<W: Write>(
    graph: &CallGraph,
    db: &AnalysisDb,
    writer: &mut W,
    focus: Option<VAddr>,
    max_depth: usize,
) -> io::Result<()> {
    match focus {
        Some(addr) => {
            let name = func_name(db, addr);
            writeln!(writer, "=== 함수: {name} (0x{addr:08X}) ===")?;

            // 호출하는 쪽 (callers)
            let callers = graph.callers(addr);
            writeln!(writer, "\n호출하는 쪽 ({} 개):", callers.len())?;
            for &caller in callers {
                let caller_name = func_name(db, caller);
                writeln!(writer, "  ← {caller_name} (0x{caller:08X})")?;
            }

            // callee 트리
            writeln!(writer, "\n호출 트리 (깊이 {max_depth}):")?;
            let tree = format_callee_tree(graph, db, addr, max_depth);
            writeln!(writer, "{tree}")?;
        }
        None => {
            // 루트 함수 찾기: caller가 없는 함수
            let mut roots: Vec<VAddr> = db
                .functions
                .iter()
                .filter(|&&f| graph.callers(f).is_empty())
                .copied()
                .collect();
            roots.sort();

            writeln!(
                writer,
                "=== 루트 함수 (caller 없음, 상위 {}) ===\n",
                roots.len().min(20)
            )?;

            for &root in roots.iter().take(20) {
                let tree = format_callee_tree(graph, db, root, max_depth.min(3));
                writeln!(writer, "{tree}\n")?;
            }
        }
    }

    Ok(())
}

#[cfg(test)]
#[path = "callgraph_tests.rs"]
mod tests;
