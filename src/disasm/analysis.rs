//! 디스어셈블리 분석 데이터베이스.
//!
//! 아키텍처 무관한 데이터 구조.

#![allow(dead_code)]

use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::address::VAddr;
use super::linear::DisasmLine;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AddrType {
    Code,
    LiteralPool,
    Data,
    FunctionEntry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XRefKind {
    Branch,
    ConditionalBranch,
    Call,
    LiteralPoolRef,
    IndirectRef,
}

#[derive(Debug, Clone)]
pub struct XRef {
    pub from: VAddr,
    pub to: VAddr,
    pub kind: XRefKind,
}

pub struct AnalysisDb {
    pub addr_types: BTreeMap<VAddr, AddrType>,
    pub instructions: BTreeMap<VAddr, DisasmLine>,
    pub xrefs_to: HashMap<VAddr, Vec<XRef>>,
    pub xrefs_from: HashMap<VAddr, Vec<XRef>>,
    pub functions: BTreeSet<VAddr>,
    pub literal_pool_values: BTreeMap<VAddr, u32>,
    pub labels: BTreeMap<VAddr, String>,
}

impl AnalysisDb {
    pub fn new() -> Self {
        Self {
            addr_types: BTreeMap::new(),
            instructions: BTreeMap::new(),
            xrefs_to: HashMap::new(),
            xrefs_from: HashMap::new(),
            functions: BTreeSet::new(),
            literal_pool_values: BTreeMap::new(),
            labels: BTreeMap::new(),
        }
    }

    pub fn mark_code(&mut self, addr: VAddr) {
        self.addr_types.entry(addr).or_insert(AddrType::Code);
    }

    pub fn mark_literal_pool(&mut self, addr: VAddr, value: u32) {
        self.addr_types.insert(addr, AddrType::LiteralPool);
        self.literal_pool_values.insert(addr, value);
    }

    pub fn mark_function(&mut self, addr: VAddr, name: Option<String>) {
        self.addr_types.insert(addr, AddrType::FunctionEntry);
        self.functions.insert(addr);
        if let Some(n) = name {
            self.labels.insert(addr, n);
        } else {
            self.labels.entry(addr).or_insert_with(|| format!("sub_{addr:08X}"));
        }
    }

    pub fn add_xref(&mut self, xref: XRef) {
        self.xrefs_to.entry(xref.to).or_default().push(xref.clone());
        self.xrefs_from.entry(xref.from).or_default().push(xref);
    }

    pub fn xrefs_to(&self, addr: VAddr) -> &[XRef] {
        self.xrefs_to.get(&addr).map_or(&[], |v| v.as_slice())
    }

    pub fn xrefs_from(&self, addr: VAddr) -> &[XRef] {
        self.xrefs_from.get(&addr).map_or(&[], |v| v.as_slice())
    }

    pub fn code_count(&self) -> usize {
        self.addr_types.values()
            .filter(|t| matches!(t, AddrType::Code | AddrType::FunctionEntry))
            .count()
    }

    pub fn find_literal_pool_by_value(&self, target: u32) -> Vec<(VAddr, Vec<&XRef>)> {
        let mut results = Vec::new();
        for (&pool_addr, &value) in &self.literal_pool_values {
            if value == target {
                let ref_borrows: Vec<&XRef> = self.xrefs_to
                    .get(&pool_addr)
                    .map_or(Vec::new(), |v| v.iter().collect());
                results.push((pool_addr, ref_borrows));
            }
        }
        results.sort_by_key(|(addr, _)| *addr);
        results
    }

    pub fn find_callers(&self, func_addr: VAddr) -> Vec<VAddr> {
        self.xrefs_to(func_addr)
            .iter()
            .filter(|x| matches!(x.kind, XRefKind::Call))
            .map(|x| x.from)
            .collect()
    }

    pub fn containing_function(&self, addr: VAddr) -> Option<VAddr> {
        self.functions.range(..=addr).next_back().copied()
    }

    pub fn function_instructions(&self, func_addr: VAddr) -> Vec<(&VAddr, &DisasmLine)> {
        let next_func = self.functions.range((
            std::ops::Bound::Excluded(func_addr),
            std::ops::Bound::Unbounded,
        )).next().copied();

        self.instructions.range(func_addr..)
            .take_while(|&(&addr, _)| {
                addr == func_addr || next_func.is_none_or(|nf| addr < nf)
            })
            .collect()
    }
}

impl Default for AnalysisDb {
    fn default() -> Self { Self::new() }
}

#[cfg(test)]
#[path = "analysis_tests.rs"]
mod tests;
