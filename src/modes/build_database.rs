use std::{
    io,
    path::{Path, PathBuf},
    process::ExitCode,
};

use super::Mode;
use crate::{
    db::{FileHashes, HASH_TABLE_FILENAME, HashDatabase},
    files::list_files,
    hashes::{HashAlgorithm, calc_file},
    parallel::map_ordered,
};

/// Store the hashes of all files under the current directory in the database.
pub struct BuildDatabaseMode {
    /// Recreate the database instead of updating the existing one.
    pub initialize: bool,
}

impl Mode for BuildDatabaseMode {
    fn run(&self) -> ExitCode {
        let db_path = Path::new(HASH_TABLE_FILENAME);
        match self.build(db_path) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{}: {}", db_path.display(), e);
                ExitCode::FAILURE
            }
        }
    }
}

impl BuildDatabaseMode {
    /// Returns whether all the files could be read.
    fn build(&self, db_path: &Path) -> Result<bool, String> {
        // open the database first so that an unusable one is reported before the long calculation
        let mut db = if self.initialize {
            HashDatabase::create(db_path)?
        } else {
            HashDatabase::open(db_path)?
        };

        // canonicalized so that the same directory always has the same notation (e.g. letter case)
        let root = dunce::canonicalize(".").map_err(|e| e.to_string())?;
        let mut files = list_files();
        // the hash of the database itself becomes outdated as soon as it is stored
        files.retain(|f| f != db_path);
        let file_count = files.len();
        let hashes = calc_files(root, files);

        db.store(&hashes).map_err(|e| e.to_string())?;
        Ok(hashes.len() == file_count)
    }
}

/// Calculate the hashes of the files, whose paths are relative to `root`.
/// Files that cannot be read are reported and excluded from the result.
fn calc_files(root: PathBuf, files: Vec<PathBuf>) -> Vec<FileHashes> {
    map_ordered(files, move |path| {
        println!("{}", path.display());
        calc_file_hashes(&root, &path)
            .inspect_err(|e| eprintln!("{}: {}", path.display(), e))
            .ok()
    })
    .flatten()
    .collect()
}

fn calc_file_hashes(root: &Path, path: &Path) -> io::Result<FileHashes> {
    const ALGORITHMS: [HashAlgorithm; 3] = [
        HashAlgorithm::Md5,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
    ];
    let [md5, sha1, sha256] = calc_file(path, &ALGORITHMS)?
        .try_into()
        .expect("the number of hashes is the same as that of algorithms");

    Ok(FileHashes {
        full_path: root.join(path),
        md5,
        sha1,
        sha256,
    })
}
