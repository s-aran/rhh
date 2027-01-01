mod algorithm;
mod calculator;
mod crc32;
mod value;

pub use algorithm::HashAlgorithm;
pub use calculator::{calc_file, calc_reader};
pub use crc32::Crc32Reader;
pub use value::HashValue;
