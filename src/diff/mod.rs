//! ROM diff 비교 엔진.

pub mod binary;
pub mod filelist;
pub mod content;
pub mod output;

use serde::Serialize;

/// 1ST_READ.BIN 전체 비교 결과.
pub struct BinDiff {
    pub size_a: usize,
    pub size_b: usize,
    pub chunks: Vec<DiffChunk>,
    pub total_changed_bytes: usize,
}

/// 연속 변경 영역 1개.
pub struct DiffChunk {
    pub file_offset: usize,
    pub dc_addr: u32,
    pub size: usize,
    pub region_type: RegionType,
    /// 알려진 기능 영역 라벨 (None = 미분류).
    pub region_label: Option<&'static str>,
    pub bytes_a: Vec<u8>,
    pub bytes_b: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RegionType {
    Code,
    Data,
}

impl std::fmt::Display for RegionType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            RegionType::Code => write!(f, "코드"),
            RegionType::Data => write!(f, "데이터"),
        }
    }
}

pub struct FileListDiff {
    pub only_a: Vec<FileEntry>,
    pub only_b: Vec<FileEntry>,
    pub both: Vec<FilePairDiff>,
}

#[derive(Serialize)]
pub struct FileEntry {
    pub name: String,
    pub size: u32,
}

pub struct FilePairDiff {
    pub name: String,
    pub size_a: u32,
    pub size_b: u32,
    pub content: ContentDiff,
}

#[derive(Clone)]
pub enum ContentDiff {
    NotCompared,
    Identical,
    Modified { diff_bytes: usize, diff_pct: f64 },
    SizeDifferent { size_a: u32, size_b: u32, common_diff_bytes: usize, common_diff_pct: f64 },
}

pub struct DiffReport {
    pub path_a: String,
    pub path_b: String,
    pub bin_diff: Option<BinDiff>,
    pub file_list: Option<FileListDiff>,
}
