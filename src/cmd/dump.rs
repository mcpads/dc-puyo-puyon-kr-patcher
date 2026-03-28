use anyhow::Result;
use std::path::Path;

use crate::text;

pub fn cmd_dump(input_dir: &str, output_dir: &str, max_entries: usize) -> Result<()> {
    println!("=== 텍스트 스크립트 덤프 ===\n");
    text::dump::dump_all(
        Path::new(input_dir),
        Path::new(output_dir),
        max_entries,
    )
}
