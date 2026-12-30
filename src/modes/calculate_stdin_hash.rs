use std::{io, process::ExitCode};

use super::{Mode, print_hashes};
use crate::hashes::{HashAlgorithm, calc_reader};

pub struct CalculateStdinHashMode {
    pub algorithms: Vec<HashAlgorithm>,
}

impl Mode for CalculateStdinHashMode {
    fn run(&self) -> ExitCode {
        match calc_reader(&mut io::stdin().lock(), &self.algorithms) {
            Ok(hashes) => {
                print_hashes(&hashes, "-");
                ExitCode::SUCCESS
            }
            Err(e) => {
                eprintln!("{}", e);
                255.into()
            }
        }
    }
}
