use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    process::ExitCode,
};

use super::Mode;
use crate::db::{HASH_TABLE_FILENAME, HashDatabase, SortKey};

/// Show the paths of the files in the database that have the same contents.
pub struct ShowDuplicatesMode {
    pub sort_key: SortKey,
    pub skip_first: bool,
    pub skip_last: bool,
}

impl Mode for ShowDuplicatesMode {
    fn run(&self) -> ExitCode {
        let db_path = Path::new(HASH_TABLE_FILENAME);
        match HashDatabase::open(db_path).and_then(|db| db.find_duplicates(self.sort_key)) {
            Ok(groups) => {
                self.print(groups);
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}: {}", db_path.display(), e);
                ExitCode::FAILURE
            }
        }
    }
}

impl ShowDuplicatesMode {
    fn print(&self, groups: Vec<Vec<PathBuf>>) {
        // the paths are likely to be passed to another command if some of them are skipped
        let separates_groups = !self.skip_first && !self.skip_last;

        let groups = groups
            .into_iter()
            .map(retain_distinct_files)
            .filter(|group| group.len() > 1);
        for (i, group) in groups.enumerate() {
            if separates_groups && i > 0 {
                println!();
            }
            for path in self.select(&group) {
                println!("{}", path.display());
            }
        }
    }

    /// Exclude the first and the last items if specified. `group` must have two or more items.
    fn select<'a>(&self, group: &'a [PathBuf]) -> &'a [PathBuf] {
        let start = usize::from(self.skip_first);
        let end = group.len() - usize::from(self.skip_last);
        &group[start..end]
    }
}

/// Exclude the files that no longer exist, and all but the first of the paths that refer to the
/// same file through links. Otherwise the only copy could be regarded as a duplicate.
fn retain_distinct_files(mut group: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut found = HashSet::new();
    group.retain(|path| path.canonicalize().is_ok_and(|real| found.insert(real)));
    group
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_and_last_items_are_skipped() {
        let select = |skip_first, skip_last, group: &[&str]| {
            let group: Vec<PathBuf> = group.iter().map(PathBuf::from).collect();
            let mode = ShowDuplicatesMode {
                sort_key: SortKey::Name,
                skip_first,
                skip_last,
            };
            let selected = mode.select(&group).iter();
            selected
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
        };
        assert_eq!(select(false, false, &["a", "b", "c"]), ["a", "b", "c"]);
        assert_eq!(select(true, false, &["a", "b", "c"]), ["b", "c"]);
        assert_eq!(select(false, true, &["a", "b", "c"]), ["a", "b"]);
        assert_eq!(select(true, true, &["a", "b", "c"]), ["b"]);
        assert!(select(true, true, &["a", "b"]).is_empty());
    }

    #[test]
    fn missing_and_identical_files_are_excluded() {
        let paths = ["Cargo.toml", "src/../Cargo.toml", "missing", "README.md"];
        assert_eq!(
            retain_distinct_files(paths.map(PathBuf::from).to_vec()),
            ["Cargo.toml", "README.md"].map(PathBuf::from)
        );
    }
}
