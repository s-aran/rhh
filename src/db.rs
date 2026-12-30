use std::{
    fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, OpenFlags, Result};

use crate::hashes::HashValue;

pub const HASH_TABLE_FILENAME: &str = "hash_table.db";

/// Increment this when the table structure is changed.
/// Databases without a version (0) were created before the version was introduced.
const SCHEMA_VERSION: i64 = 2;

const CREATE_TABLE_SQL: &str = "
    CREATE TABLE files (
        id INTEGER PRIMARY KEY,
        full_path TEXT NOT NULL UNIQUE,
        md5 BLOB NOT NULL,
        sha1 BLOB NOT NULL,
        sha256 BLOB NOT NULL
    )
";

const UPSERT_FILE_SQL: &str = "
    INSERT INTO files (full_path, md5, sha1, sha256) VALUES (?1, ?2, ?3, ?4)
    ON CONFLICT (full_path) DO UPDATE SET
        md5 = excluded.md5,
        sha1 = excluded.sha1,
        sha256 = excluded.sha256
";

pub struct FileHashes {
    /// Absolute path, so that the file can be identified even if the database is moved.
    pub full_path: PathBuf,
    pub md5: HashValue,
    pub sha1: HashValue,
    pub sha256: HashValue,
}

pub struct HashDatabase {
    connection: Connection,
}

impl HashDatabase {
    /// Create an empty database. The existing one is removed.
    pub fn create(path: &Path) -> Result<Self, String> {
        if path.exists() {
            fs::remove_file(path).map_err(|e| e.to_string())?;
        }
        Connection::open(path)
            .and_then(Self::initialize)
            .map_err(|e| e.to_string())
    }

    /// Open the existing database.
    pub fn open(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Err("the database does not exist. Create it with --init-db".to_owned());
        }
        let connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| e.to_string())?;
        Self::check_version(&connection)?;
        Ok(Self { connection })
    }

    fn initialize(mut connection: Connection) -> Result<Self> {
        let tx = connection.transaction()?;
        tx.execute(CREATE_TABLE_SQL, [])?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(Self { connection })
    }

    fn check_version(connection: &Connection) -> Result<(), String> {
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(|e| e.to_string())?;
        if version != SCHEMA_VERSION {
            return Err(format!(
                "unsupported database format (version {version}, expected {SCHEMA_VERSION}). \
                 Recreate it with --init-db"
            ));
        }
        Ok(())
    }

    /// Store the hashes. The hashes of files that are already stored are replaced.
    /// Nothing is stored if an error occurs.
    pub fn store(&mut self, files: &[FileHashes]) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(UPSERT_FILE_SQL)?;
            for file in files {
                statement.execute((
                    file.full_path.to_string_lossy(),
                    file.md5.as_bytes(),
                    file.sha1.as_bytes(),
                    file.sha256.as_bytes(),
                ))?;
            }
        }
        tx.commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, value: u8) -> FileHashes {
        let hash = |length| HashValue::new(vec![value; length].into());
        FileHashes {
            full_path: PathBuf::from(path),
            md5: hash(16),
            sha1: hash(20),
            sha256: hash(32),
        }
    }

    #[test]
    fn stored_hashes_are_replaced() {
        let mut db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();
        db.store(&[file("dir/a", 1), file("b", 2)]).unwrap();
        db.store(&[file("dir/a", 3)]).unwrap();

        type Row = (String, Vec<u8>, Vec<u8>, Vec<u8>);
        let stored: Vec<Row> = db
            .connection
            .prepare("SELECT full_path, md5, sha1, sha256 FROM files ORDER BY full_path")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<Result<_>>()
            .unwrap();
        assert_eq!(
            stored,
            [
                ("b".to_owned(), vec![2; 16], vec![2; 20], vec![2; 32]),
                ("dir/a".to_owned(), vec![3; 16], vec![3; 20], vec![3; 32]),
            ]
        );
    }

    #[test]
    fn only_current_version_is_accepted() {
        let db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();
        assert!(HashDatabase::check_version(&db.connection).is_ok());

        for version in [0, SCHEMA_VERSION + 1] {
            db.connection
                .pragma_update(None, "user_version", version)
                .unwrap();
            let error = HashDatabase::check_version(&db.connection).unwrap_err();
            assert!(error.contains("--init-db"));
        }
    }
}
