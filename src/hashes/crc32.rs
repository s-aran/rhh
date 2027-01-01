use std::io::{self, Read};

/// Calculates the CRC32 and the size of the contents read through this.
pub struct Crc32Reader<R> {
    inner: R,
    hasher: crc32fast::Hasher,
    size: u64,
}

impl<R: Read> Crc32Reader<R> {
    pub fn new(inner: R) -> Self {
        Self {
            inner,
            hasher: crc32fast::Hasher::new(),
            size: 0,
        }
    }

    /// Returns the CRC32 and the size in bytes.
    pub fn finish(self) -> (u32, u64) {
        (self.hasher.finalize(), self.size)
    }
}

impl<R: Read> Read for Crc32Reader<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        let n = self.inner.read(buf)?;
        self.hasher.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_value() {
        let mut reader = Crc32Reader::new(&b"123456789"[..]);
        let mut buffer = [0; 4];
        while reader.read(&mut buffer).unwrap() > 0 {}
        assert_eq!(reader.finish(), (0xcbf43926, 9));
    }
}
