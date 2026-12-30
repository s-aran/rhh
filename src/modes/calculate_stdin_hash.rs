use std::io;
use std::process::ExitCode;

use super::utils::Mode;
use crate::hashes::hash::calc_hashes;
use crate::print_some;

pub struct CalculateStdinHashMode {
    pub md5: bool,
    pub sha1: bool,
    pub sha256: bool,
}

impl Mode for CalculateStdinHashMode {
    fn run(&self) -> ExitCode {
        // calculate all hashes if nothing is specified
        let all = !self.md5 && !self.sha1 && !self.sha256;
        let mut lock = io::stdin().lock();
        let (md5, sha1, sha256) = match calc_hashes(
            &mut lock,
            all || self.md5,
            all || self.sha1,
            all || self.sha256,
        ) {
            Ok(hashes) => hashes,
            Err(e) => {
                eprintln!("{}", e);
                return 255.into();
            }
        };

        print_some!(md5);
        print_some!(sha1);
        print_some!(sha256);
        println!("-");

        0.into()
    }
}
