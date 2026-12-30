use std::path::{Path, PathBuf};

use rusqlite::{Connection, Result};

use crate::hashes::HashAlgorithm;

pub const HASH_TABLE_FILENAME: &str = "hash_table.db";

const CREATE_TABLES_SQL: &str = "
    CREATE TABLE IF NOT EXISTS files (
        id INTEGER PRIMARY KEY,
        full_path TEXT NOT NULL UNIQUE,
        file_name TEXT NOT NULL
    );
    CREATE TABLE IF NOT EXISTS md5_hash_table (
        id INTEGER PRIMARY KEY,
        file_id INTEGER NOT NULL UNIQUE,
        hash BLOB NOT NULL,
        FOREIGN KEY (file_id) REFERENCES files (id)
    );
    CREATE TABLE IF NOT EXISTS sha1_hash_table (
        id INTEGER PRIMARY KEY,
        file_id INTEGER NOT NULL UNIQUE,
        hash BLOB NOT NULL,
        FOREIGN KEY (file_id) REFERENCES files (id)
    );
    CREATE TABLE IF NOT EXISTS sha256_hash_table (
        id INTEGER PRIMARY KEY,
        file_id INTEGER NOT NULL UNIQUE,
        hash BLOB NOT NULL,
        FOREIGN KEY (file_id) REFERENCES files (id)
    );
";

const UPSERT_FILE_SQL: &str = "
    INSERT INTO files (full_path, file_name) VALUES (?1, ?2)
    ON CONFLICT DO UPDATE SET file_name = excluded.file_name
    RETURNING id
";

/// The hashes of a file, in the order of `HashAlgorithm::ALL`.
pub struct FileHashes {
    pub path: PathBuf,
    pub hashes: Vec<String>,
}

pub struct HashDatabase {
    connection: Connection,
}

impl HashDatabase {
    /// Open the database. It is created if it does not exist.
    pub fn open(path: &Path) -> Result<Self> {
        Self::new(Connection::open(path)?)
    }

    fn new(mut connection: Connection) -> Result<Self> {
        connection.pragma_update(None, "foreign_keys", true)?;

        // without a transaction, every CREATE TABLE is synced to the disk separately
        let tx = connection.transaction()?;
        tx.execute_batch(CREATE_TABLES_SQL)?;
        tx.commit()?;

        Ok(Self { connection })
    }

    /// Store the hashes. The hashes of files that are already stored are replaced.
    /// Nothing is stored if an error occurs.
    pub fn store(&mut self, files: &[FileHashes]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut upsert_file = tx.prepare(UPSERT_FILE_SQL)?;
            let mut upsert_hashes = HashAlgorithm::ALL
                .iter()
                .map(|a| tx.prepare(&upsert_hash_sql(*a)))
                .collect::<Result<Vec<_>>>()?;

            for file in files {
                let full_path = file.path.to_string_lossy();
                let file_name = file.path.file_name().unwrap_or_default().to_string_lossy();
                let file_id: i64 =
                    upsert_file.query_row((&full_path, &file_name), |row| row.get(0))?;

                for (statement, hash) in upsert_hashes.iter_mut().zip(&file.hashes) {
                    statement.execute((file_id, hash))?;
                }
            }
        }
        tx.commit()
    }
}

fn upsert_hash_sql(algorithm: HashAlgorithm) -> String {
    let table = match algorithm {
        HashAlgorithm::Md5 => "md5_hash_table",
        HashAlgorithm::Sha1 => "sha1_hash_table",
        HashAlgorithm::Sha256 => "sha256_hash_table",
    };
    format!(
        "INSERT INTO {table} (file_id, hash) VALUES (?1, ?2)
         ON CONFLICT DO UPDATE SET hash = excluded.hash"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, hashes: [&str; 3]) -> FileHashes {
        FileHashes {
            path: PathBuf::from(path),
            hashes: hashes.map(String::from).to_vec(),
        }
    }

    fn stored(db: &HashDatabase) -> Vec<(String, String, String, String, String)> {
        db.connection
            .prepare(
                "SELECT full_path, file_name, m.hash, s1.hash, s2.hash FROM files f
                 JOIN md5_hash_table m ON m.file_id = f.id
                 JOIN sha1_hash_table s1 ON s1.file_id = f.id
                 JOIN sha256_hash_table s2 ON s2.file_id = f.id
                 ORDER BY full_path",
            )
            .unwrap()
            .query_map([], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    fn row(values: [&str; 5]) -> (String, String, String, String, String) {
        values.map(String::from).into()
    }

    #[test]
    fn stored_hashes_are_replaced() {
        let mut db = HashDatabase::new(Connection::open_in_memory().unwrap()).unwrap();
        db.store(&[
            file("dir/a", ["m1", "s1", "h1"]),
            file("b", ["m2", "s2", "h2"]),
        ])
        .unwrap();
        db.store(&[file("dir/a", ["m3", "s3", "h3"])]).unwrap();

        assert_eq!(
            stored(&db),
            [
                row(["b", "b", "m2", "s2", "h2"]),
                row(["dir/a", "a", "m3", "s3", "h3"]),
            ]
        );
    }

    /// Databases created by older versions have an additional constraint.
    #[test]
    fn older_schema_is_supported() {
        let connection = Connection::open_in_memory().unwrap();
        connection
            .execute_batch(
                "CREATE TABLE md5_hash_table (
                    id INTEGER PRIMARY KEY,
                    file_id INTEGER NOT NULL UNIQUE,
                    hash BLOB NOT NULL,
                    UNIQUE(file_id, hash)
                )",
            )
            .unwrap();
        let mut db = HashDatabase::new(connection).unwrap();
        for hashes in [["m1", "s1", "h1"], ["m1", "s1", "h1"], ["m2", "s2", "h2"]] {
            db.store(&[file("a", hashes)]).unwrap();
        }

        assert_eq!(stored(&db), [row(["a", "a", "m2", "s2", "h2"])]);
    }
}
