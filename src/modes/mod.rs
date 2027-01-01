use std::process::ExitCode;

use crate::{args::Args, hashes::HashValue};

mod build_database;
mod calculate_file_hash;
mod calculate_stdin_hash;
mod show_duplicates;
mod use_database;
mod validate_checksum;

use build_database::BuildDatabaseMode;
use calculate_file_hash::CalculateFileHashMode;
use calculate_stdin_hash::CalculateStdinHashMode;
use show_duplicates::ShowDuplicatesMode;
use use_database::UseDatabaseMode;
use validate_checksum::ValidateChecksumMode;

pub trait Mode {
    fn run(&self) -> ExitCode;
}

pub fn determine_mode(args: Args) -> Box<dyn Mode> {
    if args.initialize_database || args.update_database {
        return Box::new(BuildDatabaseMode {
            initialize: args.initialize_database,
            fast: args.fast,
            skip_unmodified: args.skip_unmodified,
        });
    }

    if args.duplicates {
        return Box::new(ShowDuplicatesMode {
            sort_key: args.sort_key,
            skip_first: args.skip_first,
            skip_last: args.skip_last,
        });
    }

    if args.use_db {
        return Box::new(UseDatabaseMode {});
    }

    let algorithms = args.algorithms();
    if let Some(checksum_filepath) = args.checksum_filepath {
        return Box::new(ValidateChecksumMode {
            checksum_filepath,
            ignore_missing: args.ignore_missing,
        });
    }

    if args.files.is_empty() {
        Box::new(CalculateStdinHashMode { algorithms })
    } else {
        Box::new(CalculateFileHashMode {
            algorithms,
            files: args.files,
        })
    }
}

fn print_hashes(hashes: &[HashValue], name: &str) {
    let hashes: Vec<String> = hashes.iter().map(HashValue::to_string).collect();
    println!("{}  {}", hashes.join("  "), name);
}
