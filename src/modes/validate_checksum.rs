use std::{path::PathBuf, process::ExitCode};

use super::Mode;
use crate::checksum;

pub struct ValidateChecksumMode {
    pub checksum_filepath: PathBuf,
    pub ignore_missing: bool,
}

impl Mode for ValidateChecksumMode {
    fn run(&self) -> ExitCode {
        match checksum::check(&self.checksum_filepath, self.ignore_missing) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{}", e);
                ExitCode::FAILURE
            }
        }
    }
}
