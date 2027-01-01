use std::{
    path::{Path, PathBuf},
    process::ExitCode,
};

use super::{Mode, print_hashes};
use crate::{
    hashes::{HashAlgorithm, HashValue, calc_file},
    parallel::map_ordered,
    retry,
};

pub struct CalculateFileHashMode {
    pub algorithms: Vec<HashAlgorithm>,
    pub files: Vec<PathBuf>,
}

impl Mode for CalculateFileHashMode {
    fn run(&self) -> ExitCode {
        let algorithms = self.algorithms.clone();
        let results = map_ordered(self.files.clone(), move |file| {
            calculate(&file, &algorithms)
        });

        for (file, result) in self.files.iter().zip(results) {
            match result {
                Ok(hashes) => print_hashes(&hashes, &file.to_string_lossy()),
                Err(e) => {
                    eprintln!("{}", e);
                    return ExitCode::FAILURE;
                }
            }
        }

        ExitCode::SUCCESS
    }
}

fn calculate(file: &Path, algorithms: &[HashAlgorithm]) -> Result<Vec<HashValue>, String> {
    if !retry::exists(file).map_err(|e| format!("{}: {}", file.display(), e))? {
        return Err(format!("{} does not exist", file.display()));
    }
    calc_file(file, algorithms).map_err(|e| format!("{}: {}", file.display(), e))
}
