use std::process::ExitCode;

use clap::Parser;

mod args;
mod checksum;
mod db;
mod files;
mod hashes;
mod modes;

fn main() -> ExitCode {
    let args = args::Args::parse();
    modes::determine_mode(args).run()
}
