//! Conversion of databases created by older versions.
//!
//! To change the table structure, update `CREATE_TABLE_SQL` and append a function to
//! `MIGRATIONS`. The existing functions must not be changed, because each of them has to work with
//! the structure at that time.
//!
//! To recreate a table, create the new one with a temporary name, copy the records, drop the old
//! one and then rename the new one. This is the order recommended by SQLite: if the old one were
//! renamed first, references to it from other tables, views and so on would also be changed.
//! <https://www.sqlite.org/lang_altertable.html#otheralter>

use std::{fs, path::Path};

use rusqlite::{Connection, Result, Transaction, TransactionBehavior};

use super::{FileAttributes, to_unix_millis};

/// Converts the database to the next version. The second argument is the directory that has the
/// database.
type Migration = fn(&Transaction, &Path) -> Result<()>;

/// The migration from version N is at index N.
const MIGRATIONS: [Migration; 6] = [
    merge_tables,
    make_paths_absolute,
    add_attributes,
    allow_unknown_file_type,
    add_size,
    add_crc32,
];

/// Databases without a version (0) were created before the version was introduced.
pub const SCHEMA_VERSION: i64 = MIGRATIONS.len() as i64;

/// Convert the database to the current version if it is older. Nothing is changed if an error
/// occurs. Returns the original version if it is converted.
pub fn migrate(connection: &mut Connection, directory: &Path) -> Result<Option<i64>, String> {
    if read_version(connection)? == SCHEMA_VERSION {
        return Ok(None);
    }

    // read the version again after locking because another process may have converted it
    let tx = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(|e| e.to_string())?;
    let version = read_version(&tx)?;
    if version == SCHEMA_VERSION {
        return Ok(None);
    }
    let migrations = usize::try_from(version)
        .ok()
        .and_then(|version| MIGRATIONS.get(version..))
        .ok_or_else(|| {
            format!(
                "unsupported database format (version {version}, expected {SCHEMA_VERSION} or \
                 older). It may have been created by a newer version of rhh"
            )
        })?;
    if version == 0 && tx.prepare("SELECT hash FROM md5_hash_table").is_err() {
        return Err("not a hash database".to_owned());
    }

    migrations
        .iter()
        .try_for_each(|migration| migration(&tx, directory))
        .and_then(|_| tx.pragma_update(None, "user_version", SCHEMA_VERSION))
        .and_then(|_| tx.commit())
        .map_err(|e| {
            format!(
                "cannot convert the database from version {version} to {SCHEMA_VERSION}: {e}. \
                 Recreate it with --init-db"
            )
        })?;
    Ok(Some(version))
}

fn read_version(connection: &Connection) -> Result<i64, String> {
    connection
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|e| e.to_string())
}

/// Version 0 to 1: store the hashes in the same table as files, and as bytes instead of text.
/// The database itself, which was stored by old versions, is excluded.
fn merge_tables(tx: &Transaction, _: &Path) -> Result<()> {
    tx.execute_batch(
        "
        CREATE TABLE new_files (
            id INTEGER PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            md5 BLOB NOT NULL,
            sha1 BLOB NOT NULL,
            sha256 BLOB NOT NULL
        );
        INSERT INTO new_files (id, path, md5, sha1, sha256)
            SELECT f.id, f.full_path, unhex(m.hash), unhex(s1.hash), unhex(s2.hash)
            FROM files f
            JOIN md5_hash_table m ON m.file_id = f.id
            JOIN sha1_hash_table s1 ON s1.file_id = f.id
            JOIN sha256_hash_table s2 ON s2.file_id = f.id
            WHERE f.full_path <> 'hash_table.db';
        DROP TABLE md5_hash_table;
        DROP TABLE sha1_hash_table;
        DROP TABLE sha256_hash_table;
        DROP TABLE files;
        ALTER TABLE new_files RENAME TO files;
        ",
    )
}

/// Version 1 to 2: the paths were relative to the directory that has the database.
fn make_paths_absolute(tx: &Transaction, directory: &Path) -> Result<()> {
    // joining an empty path appends a separator if necessary
    let prefix = directory.join("");
    tx.execute("ALTER TABLE files RENAME COLUMN path TO full_path", [])?;
    tx.execute(
        "UPDATE files SET full_path = ?1 || full_path",
        [prefix.to_string_lossy()],
    )?;
    Ok(())
}

/// Version 2 to 3: add the attributes of files and the recorded time.
/// The attributes are read from the recorded paths. Those of files that no longer exist are unknown.
/// The recorded time is the time of the conversion.
/// `file_type` was actually NOT NULL in version 3, but NULL is necessary here and is allowed by the
/// next migration.
fn add_attributes(tx: &Transaction, _: &Path) -> Result<()> {
    tx.execute_batch(
        "
        CREATE TABLE new_files (
            id INTEGER PRIMARY KEY,
            full_path TEXT NOT NULL UNIQUE,
            md5 BLOB NOT NULL,
            sha1 BLOB NOT NULL,
            sha256 BLOB NOT NULL,
            file_type TEXT CHECK (file_type IN ('file', 'link')),
            created_at INTEGER,
            modified_at INTEGER,
            recorded_at INTEGER NOT NULL
        );
        INSERT INTO new_files (id, full_path, md5, sha1, sha256, recorded_at)
            SELECT id, full_path, md5, sha1, sha256, unixepoch() * 1000 FROM files;
        DROP TABLE files;
        ALTER TABLE new_files RENAME TO files;
        ",
    )?;

    let files: Vec<(i64, String)> = tx
        .prepare("SELECT id, full_path FROM files")?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
        .collect::<Result<_>>()?;
    let mut statement = tx.prepare(
        "UPDATE files SET file_type = ?1, created_at = ?2, modified_at = ?3 WHERE id = ?4",
    )?;
    for (id, path) in files {
        if let Ok(attributes) = FileAttributes::read(Path::new(&path)) {
            let (file_type, created_at, modified_at) = attributes.to_columns();
            statement.execute((file_type, created_at, modified_at, id))?;
        }
    }
    Ok(())
}

/// Version 3 to 4: allow NULL as `file_type`, which means unknown.
fn allow_unknown_file_type(tx: &Transaction, _: &Path) -> Result<()> {
    tx.execute_batch(
        "
        CREATE TABLE new_files (
            id INTEGER PRIMARY KEY,
            full_path TEXT NOT NULL UNIQUE,
            md5 BLOB NOT NULL,
            sha1 BLOB NOT NULL,
            sha256 BLOB NOT NULL,
            file_type TEXT CHECK (file_type IN ('file', 'link')),
            created_at INTEGER,
            modified_at INTEGER,
            recorded_at INTEGER NOT NULL
        );
        INSERT INTO new_files
            (id, full_path, md5, sha1, sha256, file_type, created_at, modified_at, recorded_at)
            SELECT
                id, full_path, md5, sha1, sha256, file_type, created_at, modified_at, recorded_at
            FROM files;
        DROP TABLE files;
        ALTER TABLE new_files RENAME TO files;
        ",
    )
}

/// Version 4 to 5: add the size of files.
/// It is read from the recorded path only if the file has not been modified since it was recorded.
/// That of links is left unknown, because the modification time of the target is not recorded.
fn add_size(tx: &Transaction, _: &Path) -> Result<()> {
    tx.execute("ALTER TABLE files ADD COLUMN size INTEGER", [])?;

    let files: Vec<(i64, String, i64)> = tx
        .prepare(
            "SELECT id, full_path, modified_at FROM files
             WHERE file_type = 'file' AND modified_at IS NOT NULL",
        )?
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<Result<_>>()?;
    let mut statement = tx.prepare("UPDATE files SET size = ?1 WHERE id = ?2")?;
    for (id, path, recorded_modified_at) in files {
        if let Ok(metadata) = fs::symlink_metadata(path)
            && metadata.is_file()
            && let Ok(modified_at) = metadata.modified()
            && to_unix_millis(modified_at) == recorded_modified_at
        {
            statement.execute((metadata.len() as i64, id))?;
        }
    }
    Ok(())
}

/// Version 5 to 6: add the CRC32 of files. It is left unknown because reading all the contents
/// takes a long time.
fn add_crc32(tx: &Transaction, _: &Path) -> Result<()> {
    tx.execute("ALTER TABLE files ADD COLUMN crc32 INTEGER", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::CREATE_TABLE_SQL;

    const VERSION_0_SQL: &str = "
        CREATE TABLE files (
            id INTEGER PRIMARY KEY,
            full_path TEXT NOT NULL UNIQUE,
            file_name TEXT NOT NULL
        );
        CREATE TABLE md5_hash_table (
            id INTEGER PRIMARY KEY,
            file_id INTEGER NOT NULL UNIQUE,
            hash BLOB NOT NULL,
            FOREIGN KEY (file_id) REFERENCES files (id)
            UNIQUE(file_id, hash)
        );
        CREATE TABLE sha1_hash_table (
            id INTEGER PRIMARY KEY,
            file_id INTEGER NOT NULL UNIQUE,
            hash BLOB NOT NULL,
            FOREIGN KEY (file_id) REFERENCES files (id)
        );
        CREATE TABLE sha256_hash_table (
            id INTEGER PRIMARY KEY,
            file_id INTEGER NOT NULL UNIQUE,
            hash BLOB NOT NULL,
            FOREIGN KEY (file_id) REFERENCES files (id)
        );
        INSERT INTO files VALUES (1, 'a', 'a'), (2, 'hash_table.db', 'hash_table.db');
        INSERT INTO md5_hash_table (file_id, hash) VALUES (1, '0a'), (2, '00');
        INSERT INTO sha1_hash_table (file_id, hash) VALUES (1, '0b'), (2, '00');
        INSERT INTO sha256_hash_table (file_id, hash) VALUES (1, 'ff'), (2, '00');
    ";
    const VERSION_1_SQL: &str = "
        CREATE TABLE files (
            id INTEGER PRIMARY KEY,
            path TEXT NOT NULL UNIQUE,
            md5 BLOB NOT NULL,
            sha1 BLOB NOT NULL,
            sha256 BLOB NOT NULL
        );
        INSERT INTO files VALUES (1, 'a', x'0a', x'0b', x'ff');
        PRAGMA user_version = 1;
    ";
    const VERSION_2_SQL: &str = "
        CREATE TABLE files (
            id INTEGER PRIMARY KEY,
            full_path TEXT NOT NULL UNIQUE,
            md5 BLOB NOT NULL,
            sha1 BLOB NOT NULL,
            sha256 BLOB NOT NULL
        );
        INSERT INTO files VALUES (1, 'dir/a', x'0a', x'0b', x'ff');
        PRAGMA user_version = 2;
    ";
    const VERSION_3_SQL: &str = "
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
        );
        INSERT INTO files VALUES (1, 'dir/a', x'0a', x'0b', x'ff', 'link', 5, 6, 7);
        PRAGMA user_version = 3;
    ";
    const VERSION_4_SQL: &str = "
        CREATE TABLE files (
            id INTEGER PRIMARY KEY,
            full_path TEXT NOT NULL UNIQUE,
            md5 BLOB NOT NULL,
            sha1 BLOB NOT NULL,
            sha256 BLOB NOT NULL,
            file_type TEXT CHECK (file_type IN ('file', 'link')),
            created_at INTEGER,
            modified_at INTEGER,
            recorded_at INTEGER NOT NULL
        );
        INSERT INTO files VALUES (1, 'dir/a', x'0a', x'0b', x'ff', 'file', 5, 6, 7);
        PRAGMA user_version = 4;
    ";
    const VERSION_5_SQL: &str = "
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
            size INTEGER
        );
        INSERT INTO files VALUES (1, 'dir/a', x'0a', x'0b', x'ff', 'file', 5, 6, 7, 8);
        PRAGMA user_version = 5;
    ";

    fn database(sql: &str) -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(sql).unwrap();
        connection
    }

    /// The names and the definitions of all tables and indexes, regardless of white spaces and
    /// the quotation marks added by renaming.
    fn schema(connection: &Connection) -> Vec<(String, String)> {
        connection
            .prepare("SELECT name, ifnull(sql, '') FROM sqlite_master ORDER BY name")
            .unwrap()
            .query_map([], |row| {
                let sql: String = row.get(1)?;
                let sql = sql.replace("\"files\"", "files");
                let words: Vec<_> = sql.split_whitespace().collect();
                Ok((row.get(0)?, words.concat()))
            })
            .unwrap()
            .collect::<Result<_>>()
            .unwrap()
    }

    #[test]
    fn all_old_versions_are_converted() {
        let old_versions = [
            VERSION_0_SQL,
            VERSION_1_SQL,
            VERSION_2_SQL,
            VERSION_3_SQL,
            VERSION_4_SQL,
            VERSION_5_SQL,
        ];
        assert_eq!(old_versions.len(), MIGRATIONS.len());

        for (version, sql) in (0..).zip(old_versions) {
            let mut db = database(sql);
            assert_eq!(migrate(&mut db, Path::new("dir")).unwrap(), Some(version));
            assert_eq!(read_version(&db).unwrap(), SCHEMA_VERSION);
            assert_eq!(schema(&db), schema(&database(CREATE_TABLE_SQL)));

            type Row = (String, Vec<u8>, Vec<u8>, Vec<u8>);
            let row: Row = db
                .query_row("SELECT full_path, md5, sha1, sha256 FROM files", [], |r| {
                    Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                })
                .unwrap();
            let count: i64 = db
                .query_row("SELECT COUNT(*) FROM files", [], |r| r.get(0))
                .unwrap();
            assert_eq!(count, 1);
            let path = row.0.replace('\\', "/");
            assert_eq!(
                (path.as_str(), row.1, row.2, row.3),
                ("dir/a", vec![0x0a], vec![0x0b], vec![0xff])
            );

            assert_eq!(migrate(&mut db, Path::new("dir")).unwrap(), None);
        }
    }

    #[test]
    fn attributes_are_kept_or_read_from_recorded_paths() {
        type Row = (Option<String>, Option<i64>, Option<i64>, i64);
        let convert = |sql: &str| -> Row {
            let mut db = database(sql);
            migrate(&mut db, Path::new("dir")).unwrap();
            let sql = "SELECT file_type, created_at, modified_at, recorded_at FROM files";
            db.query_row(sql, [], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap()
        };
        let (file_type, created_at, modified_at, recorded_at) = convert(VERSION_2_SQL);
        assert_eq!((file_type, created_at, modified_at), (None, None, None));
        assert!(recorded_at > 0);

        let existing_file = VERSION_2_SQL.replace("dir/a", "Cargo.toml");
        let (file_type, _, modified_at, _) = convert(&existing_file);
        assert_eq!(file_type.as_deref(), Some("file"));
        assert!(modified_at.is_some());

        let directory = VERSION_2_SQL.replace("dir/a", "src");
        assert_eq!(convert(&directory).0, None);

        assert_eq!(
            convert(VERSION_3_SQL),
            (Some("link".to_owned()), Some(5), Some(6), 7)
        );
    }

    #[test]
    fn size_is_read_only_from_unmodified_files() {
        let metadata = fs::metadata("Cargo.toml").unwrap();
        let modified_at = to_unix_millis(metadata.modified().unwrap());
        let convert = |path: &str, file_type: &str, modified_at: i64| -> Option<u64> {
            let mut db = database(VERSION_4_SQL);
            db.execute(
                "UPDATE files SET full_path = ?1, file_type = ?2, modified_at = ?3",
                (path, file_type, modified_at),
            )
            .unwrap();
            migrate(&mut db, Path::new("dir")).unwrap();
            db.query_row("SELECT size FROM files", [], |r| r.get(0))
                .unwrap()
        };
        assert_eq!(
            convert("Cargo.toml", "file", modified_at),
            Some(metadata.len())
        );
        assert_eq!(convert("Cargo.toml", "file", modified_at - 1), None);
        assert_eq!(convert("Cargo.toml", "link", modified_at), None);
        assert_eq!(convert("missing", "file", modified_at), None);
    }

    #[test]
    fn nothing_is_changed_if_the_conversion_fails() {
        let mut db = database(VERSION_0_SQL);
        db.execute("UPDATE sha256_hash_table SET hash = 'invalid'", [])
            .unwrap();
        let before = schema(&db);

        assert!(migrate(&mut db, Path::new("dir")).is_err());
        assert_eq!(read_version(&db).unwrap(), 0);
        assert_eq!(schema(&db), before);
    }

    #[test]
    fn unknown_databases_are_rejected() {
        for version in [-1, SCHEMA_VERSION + 1] {
            let mut db = database(&format!("PRAGMA user_version = {version}"));
            let error = migrate(&mut db, Path::new("dir")).unwrap_err();
            assert!(error.contains("unsupported database format"));
        }

        let mut other = database("CREATE TABLE files (name TEXT)");
        assert!(migrate(&mut other, Path::new("dir")).is_err());
        assert_eq!(schema(&other).len(), 1);
    }
}
