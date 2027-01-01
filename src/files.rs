use std::{
    fs, io,
    path::{Path, PathBuf},
};

use crate::retry::retry;

pub struct FileList {
    /// Relative to the current directory, and in the order of names.
    pub files: Vec<PathBuf>,
    /// Number of the directories that could not be read.
    pub error_count: usize,
}

/// List all files under the current directory recursively.
/// Directories that cannot be read are reported.
pub fn list_files() -> FileList {
    let mut list = FileList {
        files: vec![],
        error_count: 0,
    };
    collect_files(Path::new(""), &mut list);
    list
}

fn collect_files(directory: &Path, list: &mut FileList) {
    let entries = match retry(directory, || read_directory(directory)) {
        Ok(entries) => entries,
        Err(e) => {
            eprintln!("{}: {}", display_directory(directory).display(), e);
            list.error_count += 1;
            return;
        }
    };
    for (path, is_directory) in entries {
        if is_directory {
            collect_files(&path, list);
        } else {
            list.files.push(path);
        }
    }
}

/// Returns the paths in the directory and whether each of them is a directory or a link to it.
fn read_directory(directory: &Path) -> io::Result<Vec<(PathBuf, bool)>> {
    let mut entries = fs::read_dir(display_directory(directory))?
        .map(|entry| {
            let entry = entry?;
            let path = directory.join(entry.file_name());
            let file_type = entry.file_type()?;
            let is_directory = file_type.is_dir() || (file_type.is_symlink() && path.is_dir());
            Ok((path, is_directory))
        })
        .collect::<io::Result<Vec<_>>>()?;
    entries.sort();
    Ok(entries)
}

/// The current directory is an empty path so that it does not appear in the paths of files.
fn display_directory(directory: &Path) -> &Path {
    if directory.as_os_str().is_empty() {
        Path::new(".")
    } else {
        directory
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_listed_recursively() {
        let list = list_files();
        for path in ["Cargo.toml", "src/files.rs", "src/modes/mod.rs"] {
            assert!(list.files.contains(&PathBuf::from(path)));
        }
        assert!(!list.files.contains(&PathBuf::from("src")));
    }

    #[test]
    fn unreadable_directories_are_counted() {
        let mut list = FileList {
            files: vec![],
            error_count: 0,
        };
        collect_files(Path::new("missing"), &mut list);
        assert_eq!((list.files.len(), list.error_count), (0, 1));
    }
}
