use crate::hashes::hash::Hash;

pub struct Md5Hash {}

impl Hash for Md5Hash {
    type Hasher = md5::Md5;

    fn get_hash_length() -> usize {
        32
    }
}
