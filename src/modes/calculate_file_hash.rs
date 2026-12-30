use std::{path::PathBuf, process::ExitCode};

use super::{Mode, print_hashes};
use crate::hashes::{HashAlgorithm, calc_file};

pub struct CalculateFileHashMode {
    pub algorithms: Vec<HashAlgorithm>,
    pub files: Vec<PathBuf>,
}

impl Mode for CalculateFileHashMode {
    fn run(&self) -> ExitCode {
        for file in &self.files {
            if !file.exists() {
                eprintln!("{} does not exist", file.display());
                return ExitCode::FAILURE;
            }

            match calc_file(file, &self.algorithms) {
                Ok(hashes) => print_hashes(&hashes, &file.to_string_lossy()),
                Err(e) => {
                    eprintln!("{}: {}", file.display(), e);
                    return ExitCode::FAILURE;
                }
            }
        }

        ExitCode::SUCCESS
    }
}
