use std::process::ExitCode;

use super::Mode;

pub struct UseDatabaseMode {}

impl Mode for UseDatabaseMode {
    fn run(&self) -> ExitCode {
        eprintln!("--use-db is not implemented yet");
        ExitCode::FAILURE
    }
}
