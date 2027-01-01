use std::path::PathBuf;

use clap::{Parser, value_parser};

use crate::{db::SortKey, hashes::HashAlgorithm};

/// Creating far more threads than CPUs only wastes time and memory.
const MAX_JOBS: i64 = 1024;

#[derive(Parser, Debug)]
#[command(author, version, about, long_about=None)]
pub struct Args {
    #[arg(help = "FILE")]
    pub files: Vec<PathBuf>,

    #[arg(long = "md5", help = "show md5 hash")]
    pub md5: bool,

    #[arg(long = "sha1", help = "show sha1 hash")]
    pub sha1: bool,

    #[arg(long = "sha256", help = "show sha256 hash")]
    pub sha256: bool,

    #[arg(
        short = 'c',
        long = "check",
        help = "read checksums from the FILEs and check them"
    )]
    pub checksum_filepath: Option<PathBuf>,

    #[arg(
        long = "ignore-missing",
        alias = "ignore",
        help = "do not fail or report status for missing files"
    )]
    pub ignore_missing: bool,

    #[arg(
        long = "init-db",
        conflicts_with_all = ["update_database", "use_db"],
        help = "drop database and insert file and hash records"
    )]
    pub initialize_database: bool,

    #[arg(
        long = "update-db",
        conflicts_with = "use_db",
        help = "append file and hash records to database"
    )]
    pub update_database: bool,

    #[arg(
        long = "fast",
        requires = "update_database",
        // `requires` is ignored if an option that conflicts with the required one is specified
        conflicts_with_all = ["initialize_database", "use_db", "duplicates"],
        help = "regard files whose size and CRC32 are the same as those of any file in database as identical"
    )]
    pub fast: bool,

    #[arg(
        long = "skip-unmodified",
        requires = "update_database",
        conflicts_with_all = ["initialize_database", "use_db", "duplicates"],
        help = "skip files whose size and modification time are the same as those in database"
    )]
    pub skip_unmodified: bool,

    #[arg(short = 'd', long = "use-db", help = "use hash database")]
    pub use_db: bool,

    #[arg(
        long = "duplicates",
        conflicts_with_all = [
            "files",
            "checksum_filepath",
            "initialize_database",
            "update_database",
            "use_db",
        ],
        help = "show paths of duplicate files in hash database"
    )]
    pub duplicates: bool,

    #[arg(
        long = "sort",
        value_name = "KEY",
        value_enum,
        default_value_t = SortKey::Name,
        requires = "duplicates",
        help = "order of files in each duplicate group"
    )]
    pub sort_key: SortKey,

    #[arg(
        long = "skip-first",
        requires = "duplicates",
        help = "do not show the first file of each duplicate group"
    )]
    pub skip_first: bool,

    #[arg(
        long = "skip-last",
        requires = "duplicates",
        help = "do not show the last file of each duplicate group"
    )]
    pub skip_last: bool,

    #[arg(
        short = 'j',
        long = "jobs",
        value_name = "N",
        value_parser = value_parser!(u16).range(1..=MAX_JOBS),
        help = "number of threads to use [default: number of logical CPUs]"
    )]
    pub jobs: Option<u16>,
}

impl Args {
    /// The hash algorithms to show. All of them if nothing is specified.
    pub fn algorithms(&self) -> Vec<HashAlgorithm> {
        let selected: Vec<_> = [
            (self.md5, HashAlgorithm::Md5),
            (self.sha1, HashAlgorithm::Sha1),
            (self.sha256, HashAlgorithm::Sha256),
        ]
        .into_iter()
        .filter_map(|(enabled, algorithm)| enabled.then_some(algorithm))
        .collect();

        if selected.is_empty() {
            HashAlgorithm::ALL.to_vec()
        } else {
            selected
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Result<Args, clap::Error> {
        Args::try_parse_from([&["rhh"], args].concat())
    }

    #[test]
    fn all_algorithms_are_used_by_default() {
        assert_eq!(parse(&[]).unwrap().algorithms(), HashAlgorithm::ALL);
        assert_eq!(
            parse(&["--sha256", "--md5"]).unwrap().algorithms(),
            [HashAlgorithm::Md5, HashAlgorithm::Sha256]
        );
    }

    #[test]
    fn database_options_are_exclusive() {
        assert!(parse(&["--init-db", "--update-db"]).is_err());
        assert!(parse(&["--init-db", "--use-db"]).is_err());
        assert!(parse(&["--update-db", "--use-db"]).is_err());
        assert!(parse(&["--update-db"]).is_ok());
    }

    #[test]
    fn options_for_updating_database() {
        assert!(parse(&["--update-db", "--fast"]).unwrap().fast);
        assert!(!parse(&["--update-db"]).unwrap().fast);
        assert!(parse(&["--fast"]).is_err());
        assert!(parse(&["--skip-unmodified"]).is_err());
        let args = parse(&["--update-db", "--fast", "--skip-unmodified"]).unwrap();
        assert!(args.fast && args.skip_unmodified);
        for option in ["--init-db", "--use-db", "--duplicates"] {
            assert!(parse(&[option, "--fast"]).is_err());
            assert!(parse(&[option, "--skip-unmodified"]).is_err());
        }
    }

    #[test]
    fn duplicates_options() {
        let args = parse(&["--duplicates"]).unwrap();
        assert_eq!(args.sort_key, SortKey::Name);
        let args = parse(&["--duplicates", "--sort", "time", "--skip-first"]).unwrap();
        assert_eq!(args.sort_key, SortKey::Time);
        assert!(args.skip_first && !args.skip_last);

        for option in ["--skip-first", "--skip-last", "--sort=time"] {
            assert!(parse(&[option]).is_err());
        }
        for option in ["a.txt", "--check=a", "--init-db", "--update-db", "--use-db"] {
            assert!(parse(&["--duplicates", option]).is_err());
        }
    }

    #[test]
    fn jobs_must_be_in_range() {
        let jobs = |args: &[&str]| parse(args).map(|a| a.jobs);
        assert_eq!(jobs(&["a.txt"]).unwrap(), None);
        assert_eq!(jobs(&["-j", "4", "a.txt"]).unwrap(), Some(4));
        assert_eq!(jobs(&["-j4"]).unwrap(), Some(4));
        assert_eq!(jobs(&["--jobs", "1"]).unwrap(), Some(1));
        assert_eq!(jobs(&["-j", "1024"]).unwrap(), Some(1024));
        assert!(jobs(&["-j", "0"]).is_err());
        assert!(jobs(&["-j", "1025"]).is_err());
        assert!(jobs(&["-j", "a.txt"]).is_err());
    }
}
