use super::*;
use crate::disc::DirectoryEntry;

fn entry(name: &str, size: u32) -> DirectoryEntry {
    DirectoryEntry { name: name.to_string(), lba: 0, size, is_directory: false }
}

#[test]
fn test_only_in_a() {
    let a = vec![entry("FOO.PVR", 100), entry("BAR.PVR", 200)];
    let b = vec![entry("BAR.PVR", 200)];
    let result = compare_file_lists(&a, &b);
    assert_eq!(result.only_a.len(), 1);
    assert_eq!(result.only_a[0].name, "FOO.PVR");
    assert_eq!(result.only_b.len(), 0);
}

#[test]
fn test_only_in_b() {
    let a = vec![entry("BAR.PVR", 200)];
    let b = vec![entry("BAR.PVR", 200), entry("NEW.CNX", 500)];
    let result = compare_file_lists(&a, &b);
    assert_eq!(result.only_a.len(), 0);
    assert_eq!(result.only_b.len(), 1);
    assert_eq!(result.only_b[0].name, "NEW.CNX");
}

#[test]
fn test_both_exist_same_size() {
    let a = vec![entry("FILE.BIN", 1024)];
    let b = vec![entry("FILE.BIN", 1024)];
    let result = compare_file_lists(&a, &b);
    assert_eq!(result.both.len(), 1);
    assert_eq!(result.both[0].size_a, 1024);
    assert_eq!(result.both[0].size_b, 1024);
}

#[test]
fn test_both_exist_different_size() {
    let a = vec![entry("FILE.BIN", 1024)];
    let b = vec![entry("FILE.BIN", 2048)];
    let result = compare_file_lists(&a, &b);
    assert_eq!(result.both.len(), 1);
    assert_eq!(result.both[0].size_a, 1024);
    assert_eq!(result.both[0].size_b, 2048);
}

#[test]
fn test_dot_entries_filtered() {
    let a = vec![entry(".", 0), entry("..", 0), entry("FILE.BIN", 100)];
    let b = vec![entry(".", 0), entry("..", 0), entry("FILE.BIN", 100)];
    let result = compare_file_lists(&a, &b);
    assert_eq!(result.both.len(), 1);
    assert_eq!(result.only_a.len(), 0);
}

#[test]
fn test_directories_filtered() {
    let a = vec![
        DirectoryEntry { name: "SUBDIR".into(), lba: 0, size: 0, is_directory: true },
        entry("FILE.BIN", 100),
    ];
    let b = vec![entry("FILE.BIN", 100)];
    let result = compare_file_lists(&a, &b);
    assert_eq!(result.only_a.len(), 0);
    assert_eq!(result.both.len(), 1);
}
