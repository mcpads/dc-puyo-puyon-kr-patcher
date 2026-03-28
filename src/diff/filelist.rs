//! ISO9660 디렉토리 파일 목록 비교.

use std::collections::BTreeMap;
use crate::disc::DirectoryEntry;
use super::{FileListDiff, FileEntry, FilePairDiff, ContentDiff};

/// 두 ISO9660 루트 디렉토리의 파일 목록을 비교한다.
pub fn compare_file_lists(a: &[DirectoryEntry], b: &[DirectoryEntry]) -> FileListDiff {
    let map_a = to_map(a);
    let map_b = to_map(b);

    let mut only_a = Vec::new();
    let mut only_b = Vec::new();
    let mut both = Vec::new();

    for (name, entry) in &map_a {
        if let Some(entry_b) = map_b.get(name) {
            both.push(FilePairDiff {
                name: name.clone(),
                size_a: entry.size,
                size_b: entry_b.size,
                content: ContentDiff::NotCompared,
            });
        } else {
            only_a.push(FileEntry { name: name.clone(), size: entry.size });
        }
    }

    for (name, entry) in &map_b {
        if !map_a.contains_key(name) {
            only_b.push(FileEntry { name: name.clone(), size: entry.size });
        }
    }

    FileListDiff { only_a, only_b, both }
}

fn to_map(entries: &[DirectoryEntry]) -> BTreeMap<String, &DirectoryEntry> {
    entries.iter()
        .filter(|e| !e.is_directory && e.name != "." && e.name != "..")
        .map(|e| (e.name.clone(), e))
        .collect()
}

#[cfg(test)]
#[path = "filelist_tests.rs"]
mod tests;
