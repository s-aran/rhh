use std::path::PathBuf;

use clap::Parser;

use crate::hashes::HashAlgorithm;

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

    #[arg(short = 'd', long = "use-db", help = "use hash database")]
    pub use_db: bool,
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
}
