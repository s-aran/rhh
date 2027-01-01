use std::{
    collections::HashMap,
    fs,
    io::{self, ErrorKind},
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use clap::ValueEnum;
use rusqlite::{Connection, OpenFlags, Result, Row};

use crate::hashes::HashValue;

mod migration;

use migration::SCHEMA_VERSION;

pub const HASH_TABLE_FILENAME: &str = "rhh_hash_table.db";

/// The current table structure. A migration is also necessary to change this.
///
/// The times are in milliseconds since the Unix epoch.
/// `created_at` and `modified_at` are those of the file, and `recorded_at` is that of the record.
/// `file_type` is NULL if the file did not exist when the record was converted from an older version.
/// `size` is the number of the hashed bytes. It is NULL if the record was converted from an older
/// version and the size at the time of the calculation is unknown. `crc32` is also NULL if the
/// record was converted and is not updated yet.
const CREATE_TABLE_SQL: &str = "
    CREATE TABLE files (
        id INTEGER PRIMARY KEY,
        full_path TEXT NOT NULL UNIQUE,
        md5 BLOB NOT NULL,
        sha1 BLOB NOT NULL,
        sha256 BLOB NOT NULL,
        file_type TEXT CHECK (file_type IN ('file', 'link')),
        created_at INTEGER,
        modified_at INTEGER,
        recorded_at INTEGER NOT NULL,
        size INTEGER,
        crc32 INTEGER
    )
";

/// `recorded_at` is kept unless the contents of the file are changed.
const UPSERT_FILE_SQL: &str = "
    INSERT INTO files
        (full_path, md5, sha1, sha256, file_type, created_at, modified_at, recorded_at, size,
         crc32)
    VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)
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
        END,
        size = excluded.size,
        crc32 = excluded.crc32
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

/// A file is regarded as unmodified if this is not changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileState {
    size: u64,
    /// in milliseconds since the Unix epoch
    modified_at: i64,
}

pub struct FileAttributes {
    pub file_type: FileType,
    /// `None` if the file system does not support it.
    pub created_at: Option<SystemTime>,
    pub modified_at: Option<SystemTime>,
    /// If the path is a link, this is not the size of the target.
    pub size: u64,
}

impl FileAttributes {
    /// Read the attributes of the file. If the path is a link, they are those of the link itself.
    pub fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::symlink_metadata(path)?;
        if metadata.is_dir() {
            return Err(ErrorKind::IsADirectory.into());
        }
        Ok(Self {
            file_type: if metadata.is_symlink() {
                FileType::Link
            } else {
                FileType::File
            },
            created_at: metadata.created().ok(),
            modified_at: metadata.modified().ok(),
            size: metadata.len(),
        })
    }

    /// `None` if it is impossible to know whether the contents are modified. This is always the case
    /// with links because the attributes are not those of the target.
    pub fn state(&self) -> Option<FileState> {
        if self.file_type == FileType::Link {
            return None;
        }
        Some(FileState {
            size: self.size,
            modified_at: to_unix_millis(self.modified_at?),
        })
    }

    /// The values of the columns `file_type`, `created_at` and `modified_at`.
    fn to_columns(&self) -> (&'static str, Option<i64>, Option<i64>) {
        (
            self.file_type.as_str(),
            self.created_at.map(to_unix_millis),
            self.modified_at.map(to_unix_millis),
        )
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct FileHashes {
    pub md5: HashValue,
    pub sha1: HashValue,
    pub sha256: HashValue,
    /// Size of the hashed contents in bytes. If the path is a link, it is that of the target.
    pub size: u64,
    pub crc32: u32,
}

pub struct FileRecord {
    /// Absolute path, so that the file can be identified even if the database is moved.
    pub full_path: PathBuf,
    pub hashes: FileHashes,
    pub attributes: FileAttributes,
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

    /// Open the existing database. It is converted if it was created by an older version.
    pub fn open(path: &Path) -> Result<Self, String> {
        if !path.exists() {
            return Err("the database does not exist. Create it with --init-db".to_owned());
        }
        let mut connection = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_WRITE)
            .map_err(|e| e.to_string())?;
        let directory = path
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let directory = dunce::canonicalize(directory).map_err(|e| e.to_string())?;
        if let Some(version) = migration::migrate(&mut connection, &directory)? {
            eprintln!(
                "{}: converted from version {} to {}",
                path.display(),
                version,
                SCHEMA_VERSION
            );
            // The space used by the old tables is not released automatically. The database is usable
            // even if this fails, e.g. because another process is reading it.
            if let Err(e) = connection.execute_batch("VACUUM") {
                eprintln!("{}: cannot shrink the database: {}", path.display(), e);
            }
        }
        Ok(Self { connection })
    }

    fn initialize(mut connection: Connection) -> Result<Self> {
        let tx = connection.transaction()?;
        tx.execute(CREATE_TABLE_SQL, [])?;
        tx.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        tx.commit()?;
        Ok(Self { connection })
    }

    /// Store the hashes. The hashes of files that are already stored are replaced.
    /// Nothing is stored if an error occurs.
    pub fn store(&mut self, files: &[FileRecord], recorded_at: SystemTime) -> Result<()> {
        self.store_at(files, to_unix_millis(recorded_at))
    }

    fn store_at(&mut self, files: &[FileRecord], recorded_at: i64) -> Result<()> {
        let tx = self.connection.transaction()?;
        {
            let mut statement = tx.prepare(UPSERT_FILE_SQL)?;
            for file in files {
                let (file_type, created_at, modified_at) = file.attributes.to_columns();
                statement.execute((
                    file.full_path.to_string_lossy(),
                    file.hashes.md5.as_bytes(),
                    file.hashes.sha1.as_bytes(),
                    file.hashes.sha256.as_bytes(),
                    file_type,
                    created_at,
                    modified_at,
                    recorded_at,
                    file.hashes.size as i64,
                    file.hashes.crc32,
                ))?;
            }
        }
        tx.commit()
    }

    /// Load the states of all files except links. The key is the absolute path.
    pub fn load_states(&self) -> Result<HashMap<String, FileState>> {
        let mut statement = self.connection.prepare(
            "SELECT full_path, size, modified_at FROM files
             WHERE file_type = 'file' AND size IS NOT NULL AND modified_at IS NOT NULL",
        )?;
        statement
            .query_map([], |row| {
                let state = FileState {
                    size: row.get::<_, i64>(1)? as u64,
                    modified_at: row.get(2)?,
                };
                Ok((row.get(0)?, state))
            })?
            .collect()
    }

    /// Load the distinct hashes of the files whose size and CRC32 are known.
    pub fn load_hashes(&self) -> Result<Vec<FileHashes>> {
        let mut statement = self.connection.prepare(
            "SELECT DISTINCT md5, sha1, sha256, size, crc32 FROM files
             WHERE size IS NOT NULL AND crc32 IS NOT NULL",
        )?;
        let hash = |row: &Row, index| -> Result<HashValue> {
            Ok(HashValue::new(
                row.get::<_, Vec<u8>>(index)?.into_boxed_slice(),
            ))
        };
        statement
            .query_map([], |row| {
                Ok(FileHashes {
                    md5: hash(row, 0)?,
                    sha1: hash(row, 1)?,
                    sha256: hash(row, 2)?,
                    size: row.get::<_, i64>(3)? as u64,
                    crc32: row.get(4)?,
                })
            })?
            .collect()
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
            hashes: FileHashes {
                md5: hash(16),
                sha1: hash(20),
                sha256: hash(32),
                size: value.into(),
                crc32: u32::MAX - u32::from(value),
            },
            attributes: FileAttributes {
                file_type: FileType::File,
                created_at: None,
                modified_at: None,
                size: value.into(),
            },
        }
    }

    #[test]
    fn stored_hashes_are_replaced() {
        let mut db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();
        db.store_at(&[file("dir/a", 1), file("b", 2)], 0).unwrap();
        db.store_at(&[file("dir/a", 3)], 0).unwrap();

        type StoredRow = (String, Vec<u8>, Vec<u8>, Vec<u8>);
        let stored: Vec<StoredRow> = db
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
        let find = |db: &HashDatabase| -> (String, Option<i64>, Option<i64>, i64, i64) {
            let sql = "SELECT file_type, created_at, modified_at, recorded_at, size FROM files";
            db.connection
                .query_row(sql, [], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
                })
                .unwrap()
        };
        db.store_at(&[file("a", 1)], 100).unwrap();
        assert_eq!(find(&db), ("file".to_owned(), None, None, 100, 1));

        let changed = FileRecord {
            attributes: FileAttributes {
                file_type: FileType::Link,
                created_at: Some(UNIX_EPOCH - Duration::from_millis(5)),
                modified_at: Some(UNIX_EPOCH + Duration::from_millis(7)),
                size: 1,
            },
            ..file("a", 1)
        };
        db.store_at(&[changed], 200).unwrap();
        assert_eq!(find(&db), ("link".to_owned(), Some(-5), Some(7), 100, 1));
    }

    #[test]
    fn hashes_are_loaded_if_crc32_is_known() {
        let mut db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();
        db.store_at(&[file("a", 1), file("b", 2)], 0).unwrap();
        db.connection
            .execute("UPDATE files SET crc32 = NULL WHERE full_path = 'b'", [])
            .unwrap();
        let expected = vec![file("a", 1).hashes];
        assert_eq!(db.load_hashes().unwrap(), expected);
    }

    #[test]
    fn stored_state_is_the_same_unless_the_file_is_modified() {
        let record = |attributes| FileRecord {
            attributes,
            ..file("a", 1)
        };
        let attributes = |file_type, modified_at| FileAttributes {
            file_type,
            created_at: None,
            modified_at: Some(UNIX_EPOCH + Duration::from_micros(modified_at)),
            size: 1,
        };
        let mut db = HashDatabase::initialize(Connection::open_in_memory().unwrap()).unwrap();

        db.store_at(&[record(attributes(FileType::File, 1500))], 0)
            .unwrap();
        let states = db.load_states().unwrap();
        assert_eq!(
            states.get("a").cloned(),
            attributes(FileType::File, 1500).state()
        );
        assert_ne!(
            states.get("a").cloned(),
            attributes(FileType::File, 2500).state()
        );

        let link = attributes(FileType::Link, 1500);
        assert_eq!(link.state(), None);
        db.store_at(&[record(link)], 0).unwrap();
        assert!(db.load_states().unwrap().is_empty());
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
}
