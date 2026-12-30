use crate::hashes::hash::Hash;

pub struct Sha1Hash {}

impl Hash for Sha1Hash {
    type Hasher = sha1::Sha1;

    fn get_hash_length() -> usize {
        40
    }
}
