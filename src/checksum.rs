use std::{fs, path::Path};

use crate::hashes::{HashAlgorithm, calc_file};

const DELIMITER: &str = "  ";

#[derive(Debug, PartialEq)]
struct ChecksumEntry<'a> {
    hash: &'a str,
    filename: &'a str,
}

/// Verify the files listed in the checksum file and print the results.
/// Returns whether all the hashes matched.
pub fn check(checksum_filepath: &Path, ignore_missing: bool) -> Result<bool, String> {
    let content = fs::read_to_string(checksum_filepath)
        .map_err(|e| format!("{}: {}", checksum_filepath.display(), e))?;

    let mut all_matched = true;
    for entry in parse(&content)? {
        let exists = Path::new(entry.filename).exists();
        if !exists && ignore_missing {
            continue;
        }
        if !exists {
            return Err(format!("{} not found", entry.filename));
        }

        let matched = matches(&entry)?;
        let result = if matched { "OK" } else { "FAILED" };
        println!("{}: {}", entry.filename, result);
        all_matched &= matched;
    }

    Ok(all_matched)
}

fn parse(content: &str) -> Result<Vec<ChecksumEntry<'_>>, String> {
    content
        .lines()
        .map(|line| {
            line.split_once(DELIMITER)
                .map(|(hash, filename)| ChecksumEntry { hash, filename })
                .ok_or_else(|| "delimiter not found".to_owned())
        })
        .collect()
}

fn matches(entry: &ChecksumEntry) -> Result<bool, String> {
    let algorithm = HashAlgorithm::from_hex_length(entry.hash.len())
        .ok_or_else(|| format!("invalid hash length: {}  {}", entry.hash, entry.filename))?;
    let hashes = calc_file(Path::new(entry.filename), &[algorithm])
        .map_err(|e| format!("{}: {}", entry.filename, e))?;

    Ok(hashes[0] == entry.hash)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_lines() {
        let entry = |hash, filename| ChecksumEntry { hash, filename };
        assert_eq!(
            parse("abc  a.txt\r\ndef  b  c.txt\n").unwrap(),
            [entry("abc", "a.txt"), entry("def", "b  c.txt")]
        );
        assert!(parse("abc a.txt").is_err());
    }
}
