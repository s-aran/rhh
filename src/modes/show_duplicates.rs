use std::{
    collections::HashSet,
    io::{self, BufWriter, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::atomic::{AtomicBool, Ordering},
};

use rayon::prelude::*;

use super::Mode;
use crate::{
    db::{HASH_TABLE_FILENAME, HashDatabase, SortKey},
    retry::{is_not_found, retry},
};

const OUTPUT_BUFFER_SIZE: usize = 64 * 1024;

/// Show the paths of the files in the database that have the same contents.
pub struct ShowDuplicatesMode {
    pub sort_key: SortKey,
    pub skip_first: bool,
    pub skip_last: bool,
}

impl Mode for ShowDuplicatesMode {
    fn run(&self) -> ExitCode {
        let db_path = Path::new(HASH_TABLE_FILENAME);
        let groups =
            match HashDatabase::open(db_path).and_then(|db| db.find_duplicates(self.sort_key)) {
                Ok(groups) => groups,
                Err(e) => {
                    eprintln!("{}: {}", db_path.display(), e);
                    return ExitCode::FAILURE;
                }
            };
        let has_error = AtomicBool::new(false);
        let groups: Vec<_> = groups
            .into_par_iter()
            .map(|group| retain_distinct_files(group, &has_error))
            .filter(|group| group.len() > 1)
            .collect();

        // the standard output is flushed every line if it is not buffered here
        let mut output = BufWriter::with_capacity(OUTPUT_BUFFER_SIZE, io::stdout().lock());
        match self
            .print(&mut output, &groups)
            .and_then(|_| output.flush())
        {
            Ok(()) if has_error.into_inner() => ExitCode::FAILURE,
            Ok(()) => ExitCode::SUCCESS,
            Err(e) => {
                eprintln!("cannot write the result: {}", e);
                ExitCode::FAILURE
            }
        }
    }
}

impl ShowDuplicatesMode {
    fn print(&self, output: &mut impl Write, groups: &[Vec<PathBuf>]) -> io::Result<()> {
        // the paths are likely to be passed to another command if some of them are skipped
        let separates_groups = !self.skip_first && !self.skip_last;

        for (i, group) in groups.iter().enumerate() {
            if separates_groups && i > 0 {
                writeln!(output)?;
            }
            for path in self.select(group) {
                writeln!(output, "{}", path.display())?;
            }
        }
        Ok(())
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
/// For the same reason, files that cannot be checked are also excluded, but they are reported and
/// `has_error` is set.
fn retain_distinct_files(group: Vec<PathBuf>, has_error: &AtomicBool) -> Vec<PathBuf> {
    let files: Vec<(PathBuf, PathBuf)> = group
        .into_par_iter()
        .filter_map(|path| match retry(&path, || path.canonicalize()) {
            Ok(real) => Some((path, real)),
            Err(e) => {
                if !is_not_found(&e) {
                    eprintln!("{}: {}", path.display(), e);
                    has_error.store(true, Ordering::Relaxed);
                }
                None
            }
        })
        .collect();

    let mut found = HashSet::new();
    files
        .into_iter()
        .filter_map(|(path, real)| found.insert(real).then_some(path))
        .collect()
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
    fn groups_are_separated_only_if_all_items_are_shown() {
        let groups = [["a", "b"], ["c", "d"]].map(|group| group.map(PathBuf::from).to_vec());
        let print = |skip_first| {
            let mode = ShowDuplicatesMode {
                sort_key: SortKey::Name,
                skip_first,
                skip_last: false,
            };
            let mut output = vec![];
            mode.print(&mut output, &groups).unwrap();
            String::from_utf8(output).unwrap()
        };
        assert_eq!(print(false), "a\nb\n\nc\nd\n");
        assert_eq!(print(true), "b\nd\n");
    }

    #[test]
    fn missing_and_identical_files_are_excluded() {
        let paths = ["Cargo.toml", "src/../Cargo.toml", "missing", "README.md"];
        let has_error = AtomicBool::new(false);
        assert_eq!(
            retain_distinct_files(paths.map(PathBuf::from).to_vec(), &has_error),
            ["Cargo.toml", "README.md"].map(PathBuf::from)
        );
        assert!(!has_error.into_inner());
    }
}
