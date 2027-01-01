use std::process::ExitCode;

use clap::Parser;

mod args;
mod checksum;
mod db;
mod files;
mod hashes;
mod modes;
mod parallel;
mod retry;

fn main() -> ExitCode {
    let args = args::Args::parse();
    if let Some(jobs) = args.jobs
        && let Err(e) = parallel::set_thread_count(jobs.into())
    {
        eprintln!("cannot use {} threads: {}", jobs, e);
        return ExitCode::FAILURE;
    }
    modes::determine_mode(args).run()
}
