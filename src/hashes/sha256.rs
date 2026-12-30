use crate::hashes::hash::Hash;

pub struct Sha256Hash {}

impl Hash for Sha256Hash {
    type Hasher = sha2::Sha256;

    fn get_hash_length() -> usize {
        64
    }
}
