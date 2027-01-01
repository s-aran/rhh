use std::{
    fs::File,
    io::{self, ErrorKind, Read},
    path::Path,
};

use rayon::prelude::*;

use super::{
    algorithm::{HashAlgorithm, Hasher},
    value::HashValue,
};
use crate::retry::retry;

const BUFFER_SIZE: usize = 1024 * 1024;

/// Chunks smaller than this are hashed sequentially because distributing them to threads
/// costs more than it saves.
const PARALLEL_THRESHOLD: usize = 128 * 1024;

/// Calculate the hashes of the file. The result is in the same order as `algorithms`.
pub fn calc_file(path: &Path, algorithms: &[HashAlgorithm]) -> io::Result<Vec<HashValue>> {
    retry(path, || calc_reader(&mut File::open(path)?, algorithms))
}

/// Calculate the hashes while reading the input only once, in fixed-size chunks, so that
/// memory usage does not depend on the input size.
/// The result is in the same order as `algorithms`.
pub fn calc_reader(
    reader: &mut impl Read,
    algorithms: &[HashAlgorithm],
) -> io::Result<Vec<HashValue>> {
    let mut hashers: Vec<Hasher> = algorithms.iter().map(|a| a.new_hasher()).collect();
    let mut buffer = vec![0u8; BUFFER_SIZE];

    loop {
        match reader.read(&mut buffer) {
            Ok(0) => break,
            Ok(n) => update_all(&mut hashers, &buffer[..n]),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }

    Ok(hashers.into_iter().map(finalize).collect())
}

fn update_all(hashers: &mut [Hasher], chunk: &[u8]) {
    if hashers.len() > 1 && chunk.len() >= PARALLEL_THRESHOLD {
        hashers.par_iter_mut().for_each(|h| h.update(chunk));
    } else {
        hashers.iter_mut().for_each(|h| h.update(chunk));
    }
}

fn finalize(hasher: Hasher) -> HashValue {
    HashValue::new(hasher.finalize())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Returns at most `step` bytes at a time, and optionally fails at the end.
    struct StepReader<'a> {
        data: &'a [u8],
        step: usize,
        fail: bool,
    }

    impl Read for StepReader<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.data.is_empty() && self.fail {
                return Err(io::Error::other("read failed"));
            }
            let n = self.step.min(buf.len());
            self.data.read(&mut buf[..n])
        }
    }

    fn calc_hex(mut data: &[u8], algorithms: &[HashAlgorithm]) -> Vec<String> {
        let hashes = calc_reader(&mut data, algorithms).unwrap();
        hashes.iter().map(HashValue::to_string).collect()
    }

    #[test]
    fn known_values() {
        assert_eq!(
            calc_hex(b"abc", &HashAlgorithm::ALL),
            [
                "900150983cd24fb0d6963f7d28e17f72",
                "a9993e364706816aba3e25717850c26c9cd0d89d",
                "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
            ]
        );
    }

    #[test]
    fn non_utf8_input_is_hashed_as_bytes() {
        assert_eq!(
            calc_hex(b"\xff\xfe\x00\x80bin", &[HashAlgorithm::Md5]),
            ["8e41fbe30f0a678cd89f55df52c1913d"]
        );
    }

    #[test]
    fn result_does_not_depend_on_chunk_size() {
        let data: Vec<u8> = (0..BUFFER_SIZE * 2 + 17).map(|i| (i % 251) as u8).collect();
        let expected: Vec<HashValue> = HashAlgorithm::ALL
            .iter()
            .map(|a| {
                let mut hasher = a.new_hasher();
                hasher.update(&data);
                finalize(hasher)
            })
            .collect();

        for step in [1009, PARALLEL_THRESHOLD, usize::MAX] {
            let mut reader = StepReader {
                data: &data,
                step,
                fail: false,
            };
            assert_eq!(
                calc_reader(&mut reader, &HashAlgorithm::ALL).unwrap(),
                expected
            );
        }
    }

    #[test]
    fn hex_length_matches_the_hash() {
        for algorithm in HashAlgorithm::ALL {
            let hashes = calc_hex(b"", &[algorithm]);
            assert_eq!(hashes[0].len(), algorithm.hex_length());
        }
    }

    #[test]
    fn read_error_is_returned() {
        let mut reader = StepReader {
            data: b"abc",
            step: 1,
            fail: true,
        };
        assert!(calc_reader(&mut reader, &HashAlgorithm::ALL).is_err());
    }
}
