use std::{
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use clap::ValueEnum;
use rusqlite::{Connection, OpenFlags, Result};

use crate::hashes::HashValue;

pub const HASH_TABLE_FILENAME: &str = "hash_table.db";

/// Increment this when the table structure is changed.
/// Databases without a version (0) were created before the version was introduced.
const SCHEMA_VERSION: i64 = 3;

/// The times are in milliseconds since the Unix epoch.
/// `created_at` and `modified_at` are those of the file, and `recorded_at` is that of the record.
const CREATE_TABLE_SQL: &str = "
    CREATE TABLE files (
        id INTEGER PRIMARY KEY,
        full_path TEXT NOT NULL UNIQUE,
        md5 BLOB NOT NULL,
        sha1 BLOB NOT NULL,
        sha256 BLOB NOT NULL,
        file_type TEXT NOT NULL CHECK (file_type IN ('file', 'link')),
        created_at INTEGER,
        modified_at INTEGER,
        recorded_at INTEGER NOT NULL
    )
";

/// `recorded_at` is kept unless the contents of the file are changed.
const UPSERT_FILE_SQL: &str = "
    INSERT INTO files
        (full_path, md5, sha1, sha256, file_type, created_at, modified_at, recorded_at)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
    ON CONFLICT (full_path) DO UPDATE SET
        md5 = excluded.md5,
        sha1 = excluded.sha1,
        sha256 = excluded.sha256,
        file_type = excluded.file_type,
        created_at = excluded.created_at,
        modified_at = excluded.modified_at,
        recorded_at = CASE
            WHEN sha256 = excluded.sha256 THEN recorded_at
            ELSE excluded.recorded_at
        END
";

/// The order of the files that have the same contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, ValueEnum)]
pub enum SortKey {
    /// path
    Name,
    /// time when the current contents were first recorded, then path
    Time,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileType {
    File,
    /// symbolic link
    Link,
}

impl FileType {
    fn as_str(self) -> &'static str {
        match self {
            Self::File => "file",
            Self::Link => "link",
        }
    }
}

pub struct FileRecord {
    /// Absolute path, so that the file can be identified even if the database is moved.
    pub full_path: PathBuf,
    pub md5: HashValue,
    pub sha1: HashValue,
    pub sha256: HashValue,
    pub file_type: FileType,
    /// `None` if the file system does not support it.
    pub created_at: Option<SystemTime>,
    pub modified_at: Option<SystemTime>,
}

fn to_unix_millis(time: SystemTime) -> i64 {
    match time.duration_since(UNIX_EPOCH) {
        Ok(d) => d.as_millis() as i64,
        Err(e) => -(e.duration().as_millis() as i64),
    }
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
    pub fn store(&mut self, files: &[FileRecord]) -> Result<()> {
        self.store_at(files, to_unix_millis(SystemTime::now()))
    }

    fn store_at(&mut self, files: &[FileRecord], recorded_at: i64) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(UPSERT_FILE_SQL)?;
            for file in files {
                statement.execute((
                    file.full_path.to_string_lossy(),
                    file.md5.as_bytes(),
                    file.sha1.as_bytes(),
                    file.sha256.as_bytes(),
                    file.file_type.as_str(),
                    file.created_at.map(to_unix_millis),
                    file.modified_at.map(to_unix_millis),
                    recorded_at,
                ))?;
            }
        }
        tx.commit()
    }

    /// Find the files that have the same contents. Each group has two or more paths sorted by
    /// `sort_key`, and the groups are sorted by their first path.
    pub fn find_duplicates(&self, sort_key: SortKey) -> Result<Vec<Vec<PathBuf>>, String> {
        self.query_duplicates(sort_key).map_err(|e| e.to_string())
    }

    fn query_duplicates(&self, sort_key: SortKey) -> Result<Vec<Vec<PathBuf>>> {
        let order = match sort_key {
            SortKey::Name => "full_path",
            SortKey::Time => "recorded_at, full_path",
        };
        let mut statement = self.connection.prepare(&format!(
            "SELECT sha256, full_path FROM files
             WHERE sha256 IN (SELECT sha256 FROM files GROUP BY sha256 HAVING COUNT(*) > 1)
             ORDER BY sha256, {order}"
        ))?;
        let files: Vec<(Vec<u8>, String)> = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<Result<_>>()?;

        let mut groups: Vec<Vec<PathBuf>> = files
            .chunk_by(|a, b| a.0 == b.0)
            .map(|group| group.iter().map(|(_, path)| path.into()).collect())
            .collect();
        groups.sort();
        Ok(groups)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn file(path: &str, value: u8) -> FileRecord {
        let hash = |length| HashValue::new(vec![value; length].into());
        FileRecord {
            full_path: PathBuf::from(path),
            md5: hash(16),
            sha1: hash(20),
            sha256: hash(32),
            file_type: FileType::File,
            created_at: None,
            modified_at: None,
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
    fn file_attributes_are_updated_without_changing_the_recorded_time() {
        let mut db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let find = |db: &HashDatabase| -> (String, Option<i64>, Option<i64>, i64) {
            let sql = "SELECT file_type, created_at, modified_at, recorded_at FROM files";
            db.connection
                .query_row(sql, [], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .unwrap()
        };
        db.store_at(&[file("a", 1)], 100).unwrap();
        assert_eq!(find(&db), ("file".to_owned(), None, None, 100));

        let changed = FileRecord {
            file_type: FileType::Link,
            created_at: Some(UNIX_EPOCH - Duration::from_millis(5)),
            modified_at: Some(UNIX_EPOCH + Duration::from_millis(7)),
            ..file("a", 1)
        };
        db.store_at(&[changed], 200).unwrap();
        assert_eq!(find(&db), ("link".to_owned(), Some(-5), Some(7), 100));
    }

    #[test]
    fn duplicates_are_grouped_and_sorted() {
        let mut db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();
        let find = |db: &HashDatabase, key| -> Vec<String> {
            let groups = db.find_duplicates(key).unwrap();
            let join = |g: Vec<PathBuf>| g.iter().map(|p| p.display().to_string()).collect();
            groups.into_iter().map(join).collect()
        };
        db.store_at(&[file("c", 1), file("d", 9), file("e", 2)], 100)
            .unwrap();
        db.store_at(
            &[file("a", 1), file("b", 1), file("f", 2), file("g", 3)],
            200,
        )
        .unwrap();
        assert_eq!(find(&db, SortKey::Name), ["abc", "ef"]);
        assert_eq!(find(&db, SortKey::Time), ["cab", "ef"]);

        // the time is updated only if the contents are changed
        db.store_at(&[file("c", 1), file("d", 1)], 300).unwrap();
        assert_eq!(find(&db, SortKey::Time), ["cabd", "ef"]);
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
