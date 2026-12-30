use sha2::digest::{Digest, DynDigest};

pub type Hasher = Box<dyn DynDigest + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HashAlgorithm {
    Md5,
    Sha1,
    Sha256,
}

impl HashAlgorithm {
    pub const ALL: [Self; 3] = [Self::Md5, Self::Sha1, Self::Sha256];

    pub fn new_hasher(self) -> Hasher {
        match self {
            Self::Md5 => Box::new(md5::Md5::new()),
            Self::Sha1 => Box::new(sha1::Sha1::new()),
            Self::Sha256 => Box::new(sha2::Sha256::new()),
        }
    }

    /// Length of the hash value in hexadecimal notation.
    pub fn hex_length(self) -> usize {
        match self {
            Self::Md5 => 32,
            Self::Sha1 => 40,
            Self::Sha256 => 64,
        }
    }

    pub fn from_hex_length(length: usize) -> Option<Self> {
        Self::ALL.into_iter().find(|a| a.hex_length() == length)
    }
}
