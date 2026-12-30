use std::{
    fs::File,
    io::{self, ErrorKind, Read},
    path::Path,
};

use sha2::Digest;

use super::{md5::Md5Hash, sha1::Sha1Hash, sha256::Sha256Hash};

const BUFFER_SIZE: usize = 64 * 1024;

pub trait Hash {
    type Hasher: Digest;

    fn calc_from_reader(reader: &mut impl Read) -> io::Result<String> {
        let mut hasher = Self::Hasher::new();
        read_chunks(reader, |chunk| hasher.update(chunk))?;
        Ok(finalize_to_hex(hasher))
    }

    fn calc_from_path(path: &Path) -> io::Result<String> {
        Self::calc_from_reader(&mut File::open(path)?)
    }

    fn get_hash_length() -> usize;
}

/// Calculate the selected hashes (MD5, SHA1, SHA256) while reading the input only once.
pub fn calc_hashes(
    reader: &mut impl Read,
    md5: bool,
    sha1: bool,
    sha256: bool,
) -> io::Result<(Option<String>, Option<String>, Option<String>)> {
    let mut md5 = md5.then(<Md5Hash as Hash>::Hasher::new);
    let mut sha1 = sha1.then(<Sha1Hash as Hash>::Hasher::new);
    let mut sha256 = sha256.then(<Sha256Hash as Hash>::Hasher::new);

    read_chunks(reader, |chunk| {
        if let Some(h) = md5.as_mut() {
            h.update(chunk);
        }
        if let Some(h) = sha1.as_mut() {
            h.update(chunk);
        }
        if let Some(h) = sha256.as_mut() {
            h.update(chunk);
        }
    })?;

    Ok((
        md5.map(finalize_to_hex),
        sha1.map(finalize_to_hex),
        sha256.map(finalize_to_hex),
    ))
}

/// Pass the input to `handler` in fixed-size chunks so that memory usage does not depend on
/// the input size.
fn read_chunks(reader: &mut impl Read, mut handler: impl FnMut(&[u8])) -> io::Result<()> {
    let mut buffer = vec![0u8; BUFFER_SIZE];
    loop {
        match reader.read(&mut buffer) {
            Ok(0) => return Ok(()),
            Ok(n) => handler(&buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

fn finalize_to_hex(hasher: impl Digest) -> String {
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{:02x}", byte))
        .collect()
}

pub struct ChecksumFileUtils;

impl ChecksumFileUtils {
    const DELIMITER: &'static str = "  ";

    pub fn check(checksum_filepath: &Path, ignore_missing: bool) -> Result<(), String> {
        let hash_filename_map = match Self::parse_checksum_file(checksum_filepath) {
            Ok(m) => m,
            Err(e) => {
                return Err(format!("{}", e));
            }
        };

        for (hash, filename) in hash_filename_map {
            let path = Path::new(&filename);
            if !path.exists() && ignore_missing {
                continue;
            }

            match Self::check_hash(&hash, &path) {
                Ok(r) => {
                    println!("{}: {}", filename, r);
                }
                Err(e) => {
                    return Err(format!("{}", e));
                }
            };
        }

        Ok(())
    }

    fn parse_checksum_file(checksum_file: &Path) -> Result<Vec<(String, String)>, String> {
        let mut checksum_file = match File::open(checksum_file) {
            Ok(f) => f,
            Err(e) => {
                return Err(format!("{}", e));
            }
        };
        let mut buf = String::new();
        if let Err(e) = checksum_file.read_to_string(&mut buf) {
            return Err(format!("{}", e));
        }

        let delimiter_length = Self::DELIMITER.len();

        // key ... checksum
        // value ... filename
        let mut checksum_filename_vec = Vec::<(String, String)>::new();
        for line in buf.lines() {
            let space_pos = match line.find(Self::DELIMITER) {
                Some(n) => n,
                None => {
                    return Err(format!("delimiter not found"));
                }
            };

            let hash = line[0..space_pos].to_owned();
            let filename = line[space_pos + delimiter_length..line.len()].to_owned();

            checksum_filename_vec.push((hash, filename));
        }

        Ok(checksum_filename_vec)
    }

    fn check_hash(hash: &String, path: &Path) -> Result<&'static str, String> {
        if !path.exists() {
            return Err(format!("{} not found", path.display()));
        }

        let calculated = if hash.len() == Md5Hash::get_hash_length() {
            Md5Hash::calc_from_path(path)
        } else if hash.len() == Sha1Hash::get_hash_length() {
            Sha1Hash::calc_from_path(path)
        } else if hash.len() == Sha256Hash::get_hash_length() {
            Sha256Hash::calc_from_path(path)
        } else {
            return Err(format!("invalid hash length: {}  {}", hash, path.display()));
        };
        let matched = match calculated {
            Ok(h) => hash == &h,
            Err(e) => return Err(format!("{}: {}", path.display(), e)),
        };

        Ok(if matched { "OK" } else { "FAILED" })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FailingReader {
        remaining: usize,
    }

    impl Read for FailingReader {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.remaining == 0 {
                return Err(io::Error::other("read failed"));
            }
            let n = self.remaining.min(buf.len());
            self.remaining -= n;
            Ok(n)
        }
    }

    fn calc_all(mut input: &[u8]) -> (String, String, String) {
        let (md5, sha1, sha256) = calc_hashes(&mut input, true, true, true).unwrap();
        (md5.unwrap(), sha1.unwrap(), sha256.unwrap())
    }

    #[test]
    fn known_values() {
        let (md5, sha1, sha256) = calc_all(b"abc");
        assert_eq!(md5, "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(sha1, "a9993e364706816aba3e25717850c26c9cd0d89d");
        assert_eq!(
            sha256,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn non_utf8_input_is_hashed_as_bytes() {
        let (md5, _, sha256) = calc_all(b"\xff\xfe\x00\x80bin");
        assert_eq!(md5, "8e41fbe30f0a678cd89f55df52c1913d");
        assert_eq!(
            sha256,
            "abc7b094390de398ec95f35ef141413f2897700575ff0504daaab714dd336083"
        );
    }

    #[test]
    fn input_larger_than_buffer_matches_one_shot() {
        let input: Vec<u8> = (0..BUFFER_SIZE * 2 + 17).map(|i| (i % 251) as u8).collect();
        let (md5, sha1, sha256) = calc_all(&input);

        assert_eq!(md5, finalize_to_hex(md5::Md5::new_with_prefix(&input)));
        assert_eq!(sha1, finalize_to_hex(sha1::Sha1::new_with_prefix(&input)));
        assert_eq!(
            sha256,
            finalize_to_hex(sha2::Sha256::new_with_prefix(&input))
        );
        assert_eq!(md5, Md5Hash::calc_from_reader(&mut &input[..]).unwrap());
        assert_eq!(sha1, Sha1Hash::calc_from_reader(&mut &input[..]).unwrap());
        assert_eq!(
            sha256,
            Sha256Hash::calc_from_reader(&mut &input[..]).unwrap()
        );
    }

    #[test]
    fn only_selected_hashes_are_calculated() {
        let (md5, sha1, sha256) = calc_hashes(&mut &b"abc"[..], false, true, false).unwrap();
        assert!(md5.is_none());
        assert!(sha1.is_some());
        assert!(sha256.is_none());
    }

    #[test]
    fn read_error_is_returned() {
        let remaining = BUFFER_SIZE + 1;
        assert!(calc_hashes(&mut FailingReader { remaining }, true, true, true).is_err());
        assert!(Md5Hash::calc_from_reader(&mut FailingReader { remaining }).is_err());
    }
}
