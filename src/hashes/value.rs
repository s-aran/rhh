use std::fmt;

/// A calculated hash. It is displayed in lowercase hexadecimal notation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashValue(Box<[u8]>);

impl HashValue {
    pub fn new(bytes: Box<[u8]>) -> Self {
        Self(bytes)
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

impl fmt::Display for HashValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{:02x}", byte))
    }
}
