use std::{
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
};

use rayon::prelude::*;

use super::Mode;
use crate::{
    db::{FileHashes, HASH_TABLE_FILENAME, HashDatabase},
    files::list_files,
    hashes::{HashAlgorithm, calc_file},
};

/// Store the hashes of all files under the current directory in the database.
pub struct BuildDatabaseMode {
    /// Remove the existing database first.
    pub initialize: bool,
}

impl Mode for BuildDatabaseMode {
    fn run(&self) -> ExitCode {
        let db_path = Path::new(HASH_TABLE_FILENAME);
        if self.initialize {
            if db_path.exists()
                && let Err(e) = fs::remove_file(db_path)
            {
                eprintln!("{}: {}", db_path.display(), e);
                return ExitCode::FAILURE;
            }
        } else if !db_path.exists() {
            eprintln!("{} does not exist", db_path.display());
            return ExitCode::FAILURE;
        }

        let mut files = list_files();
        // the hash of the database itself becomes outdated as soon as it is stored
        files.retain(|f| f != db_path);
        let file_count = files.len();
        let hashes = calc_files(files);

        if let Err(e) = HashDatabase::open(db_path).and_then(|mut db| db.store(&hashes)) {
            eprintln!("{}: {}", db_path.display(), e);
            return ExitCode::FAILURE;
        }

        if hashes.len() == file_count {
            ExitCode::SUCCESS
        } else {
            ExitCode::FAILURE
        }
    }
}

/// Files that cannot be read are reported and excluded from the result.
fn calc_files(files: Vec<PathBuf>) -> Vec<FileHashes> {
    files
        .into_par_iter()
        .filter_map(|path| {
            println!("{}", path.display());
            match calc_file(&path, &HashAlgorithm::ALL) {
                Ok(hashes) => Some(FileHashes { path, hashes }),
                Err(e) => {
                    eprintln!("{}: {}", path.display(), e);
                    None
                }
            }
        })
        .collect()
}
