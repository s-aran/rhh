use std::{fs, path::Path};

use crate::{
    hashes::{HashAlgorithm, calc_file},
    parallel::map_ordered,
    retry,
};

const DELIMITER: &str = "  ";

#[derive(Debug, PartialEq)]
struct ChecksumEntry {
    hash: String,
    filename: String,
}

enum Verification {
    Matched,
    Mismatched,
    Missing,
}

/// Verify the files listed in the checksum file and print the results.
/// Returns whether all the hashes matched.
pub fn check(checksum_filepath: &Path, ignore_missing: bool) -> Result<bool, String> {
    let content = fs::read_to_string(checksum_filepath)
        .map_err(|e| format!("{}: {}", checksum_filepath.display(), e))?;
    let results = map_ordered(parse(&content)?, |entry| {
        let result = verify(&entry);
        (entry.filename, result)
    });

    let mut all_matched = true;
    for (filename, result) in results {
        match result? {
            Verification::Matched => println!("{}: OK", filename),
            Verification::Mismatched => {
                println!("{}: FAILED", filename);
                all_matched = false;
            }
            Verification::Missing if ignore_missing => {}
            Verification::Missing => return Err(format!("{} not found", filename)),
        }
    }

    Ok(all_matched)
}

fn parse(content: &str) -> Result<Vec<ChecksumEntry>, String> {
    content
        .lines()
        .map(|line| {
            line.split_once(DELIMITER)
                .map(|(hash, filename)| ChecksumEntry {
                    hash: hash.to_owned(),
                    filename: filename.to_owned(),
                })
                .ok_or_else(|| "delimiter not found".to_owned())
        })
        .collect()
}

fn verify(entry: &ChecksumEntry) -> Result<Verification, String> {
    let path = Path::new(&entry.filename);
    if !retry::exists(path).map_err(|e| format!("{}: {}", entry.filename, e))? {
        return Ok(Verification::Missing);
    }

    let algorithm = HashAlgorithm::from_hex_length(entry.hash.len())
        .ok_or_else(|| format!("invalid hash length: {}  {}", entry.hash, entry.filename))?;
    let hashes = calc_file(path, &[algorithm]).map_err(|e| format!("{}: {}", entry.filename, e))?;

    Ok(if hashes[0].to_string() == entry.hash {
        Verification::Matched
    } else {
        Verification::Mismatched
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lines() {
        let entry = |hash: &str, filename: &str| ChecksumEntry {
            hash: hash.to_owned(),
            filename: filename.to_owned(),
        };
        assert_eq!(
            parse("abc  a.txt\r\ndef  b  c.txt\n").unwrap(),
            [entry("abc", "a.txt"), entry("def", "b  c.txt")]
        );
        assert!(parse("abc a.txt").is_err());
    }
}
