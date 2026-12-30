use std::path::PathBuf;

use glob::{Pattern, glob};

/// List all files under the current directory recursively.
pub fn list_files() -> Vec<PathBuf> {
    let mut files = vec![];
    collect_files("./*", &mut files);
    files
}

fn collect_files(pattern: &str, files: &mut Vec<PathBuf>) {
    for entry in glob(pattern).expect("Failed to read glob pattern") {
        match entry {
            Ok(path) if path.is_dir() => {
                // the directory name itself may contain characters such as '['
                let directory = Pattern::escape(&path.to_string_lossy());
                collect_files(&format!("{}/*", directory), files);
            }
            Ok(path) => files.push(path),
            Err(e) => eprintln!("{}", e),
        }
    }
}
