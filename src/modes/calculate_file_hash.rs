use std::{
    fs::File,
    io,
    path::{Path, PathBuf},
    process::ExitCode,
};

use crate::{hashes::hash::calc_hashes, print_some};

use super::utils::Mode;

pub struct CalculateFileHashMode {
    pub md5: bool,
    pub sha1: bool,
    pub sha256: bool,
    pub files: Vec<PathBuf>,
}

impl Mode for CalculateFileHashMode {
    fn run(&self) -> ExitCode {
        let mut hashes = vec![];
        for file in self.files.iter() {
            if !file.exists() {
                eprintln!("{} does not exist", file.to_string_lossy());
                return 1.into();
            }

            match Self::calc_hash(file, self.md5, self.sha1, self.sha256) {
                Ok(hash) => hashes.push((file, hash)),
                Err(e) => {
                    eprintln!("{}: {}", file.to_string_lossy(), e);
                    return 1.into();
                }
            }
        }

        for (file, hash) in hashes.iter() {
            let (md5, sha1, sha256) = hash;

            print_some!(md5);
            print_some!(sha1);
            print_some!(sha256);
            println!("{}", file.to_string_lossy());
        }

        0.into()
    }
}

impl CalculateFileHashMode {
    fn calc_hash(
        file: &Path,
        md5: bool,
        sha1: bool,
        sha256: bool,
    ) -> io::Result<(Option<String>, Option<String>, Option<String>)> {
        // calculate all hashes if nothing is specified
        let all = !md5 && !sha1 && !sha256;
        let mut file = File::open(file)?;

        calc_hashes(&mut file, all || md5, all || sha1, all || sha256)
    }
}
