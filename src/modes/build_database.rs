use std::{
    collections::HashMap,
    fs::File,
    io::{self, Seek},
    path::Path,
    process::ExitCode,
    sync::mpsc::RecvTimeoutError,
    thread,
    time::{Duration, Instant, SystemTime},
};

use super::Mode;
use crate::{
    db::{FileAttributes, FileHashes, FileRecord, FileState, HASH_TABLE_FILENAME, HashDatabase},
    files::list_files,
    hashes::{Crc32Reader, HashAlgorithm, calc_reader},
    parallel::map_unordered,
    retry::retry,
};

/// The results are saved at this interval so that they are not lost if the process is stopped.
const SAVE_INTERVAL: Duration = Duration::from_secs(30);

/// Delays before retrying to save the last results.
const SAVE_RETRY_DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(5),
    Duration::from_secs(20),
];

/// Store the hashes of all files under the current directory in the database.
pub struct BuildDatabaseMode {
    /// Recreate the database instead of updating the existing one.
    pub initialize: bool,
    /// Regard the files whose size and CRC32 are the same as those of any file in the database as
    /// having the same contents, without calculating the other hashes. This is wrong if they are the
    /// same by chance or on purpose.
    pub fast: bool,
    /// Skip the files whose size and modification time are not changed, without reading them.
    pub skip_unmodified: bool,
}

/// Known information of the files, which is used to omit the calculation.
#[derive(Default)]
struct KnownFiles {
    contents: KnownContents,
    /// The keys are absolute paths.
    states: HashMap<String, FileState>,
}

/// The hashes of the known contents by size and CRC32.
/// It is `None` if different contents have the same size and CRC32.
#[derive(Default)]
struct KnownContents(HashMap<u64, HashMap<u32, Option<FileHashes>>>);

impl KnownContents {
    fn new(hashes: Vec<FileHashes>) -> Self {
        let mut contents = Self::default();
        for hashes in hashes {
            contents
                .0
                .entry(hashes.size)
                .or_default()
                .entry(hashes.crc32)
                .and_modify(|known| {
                    if known.as_ref() != Some(&hashes) {
                        *known = None;
                    }
                })
                .or_insert(Some(hashes));
        }
        contents
    }

    /// Find the hashes of the contents that have the same size and CRC32 as the file.
    /// The file is not read if there are no contents of the same size.
    fn find(&self, file: &mut File) -> io::Result<Option<FileHashes>> {
        let Some(candidates) = self.0.get(&file.metadata()?.len()) else {
            return Ok(None);
        };
        let mut reader = Crc32Reader::new(&mut *file);
        calc_reader(&mut reader, &[])?;
        let (crc32, size) = reader.finish();
        file.rewind()?;
        // the size is different if the file has been changed while it was read
        Ok(candidates
            .get(&crc32)
            .cloned()
            .flatten()
            .filter(|known| known.size == size))
    }
}

enum Outcome {
    Calculated(FileRecord),
    Skipped,
    Failed,
}

impl Mode for BuildDatabaseMode {
    fn run(&self) -> ExitCode {
        let db_path = Path::new(HASH_TABLE_FILENAME);
        match self.build(db_path) {
            Ok(true) => ExitCode::SUCCESS,
            Ok(false) => ExitCode::FAILURE,
            Err(e) => {
                eprintln!("{}: {}", db_path.display(), e);
                ExitCode::FAILURE
            }
        }
    }
}

impl BuildDatabaseMode {
    /// Returns whether all the files could be read.
    fn build(&self, db_path: &Path) -> Result<bool, String> {
        // open the database first so that an unusable one is reported before the long calculation
        let db = if self.initialize {
            HashDatabase::create(db_path)?
        } else {
            HashDatabase::open(db_path)?
        };
        let known = self.load_known_files(&db).map_err(|e| e.to_string())?;

        // canonicalized so that the same directory always has the same notation (e.g. letter case)
        let current = Path::new(".");
        let root = retry(current, || dunce::canonicalize(current)).map_err(|e| e.to_string())?;
        let mut list = list_files();
        // the hash of the database itself becomes outdated as soon as it is stored
        list.files.retain(|f| f != db_path);

        let outcomes = map_unordered(list.files, move |path| process(&root, &path, &known));
        let mut saver = Saver::new(db, db_path);
        let mut skipped_count = 0;
        let mut failed_count = 0;
        loop {
            match outcomes.recv_timeout(saver.time_until_next_save()) {
                Ok(Outcome::Calculated(record)) => saver.pending.push(record),
                Ok(Outcome::Skipped) => skipped_count += 1,
                Ok(Outcome::Failed) => failed_count += 1,
                Err(RecvTimeoutError::Timeout) => saver.save_or_postpone(),
                Err(RecvTimeoutError::Disconnected) => break,
            }
        }
        saver.finish()?;

        if self.skip_unmodified {
            eprintln!("{} unmodified files were skipped", skipped_count);
        }
        if failed_count > 0 || list.error_count > 0 {
            eprintln!(
                "{} files and {} directories could not be read. \
                 Run --update-db --skip-unmodified to process only the rest",
                failed_count, list.error_count
            );
            return Ok(false);
        }
        Ok(true)
    }

    fn load_known_files(&self, db: &HashDatabase) -> rusqlite::Result<KnownFiles> {
        let mut known = KnownFiles::default();
        if self.fast {
            known.contents = KnownContents::new(db.load_hashes()?);
        }
        if self.skip_unmodified {
            known.states = db.load_states()?;
        }
        Ok(known)
    }
}

/// Saves the records in the database at intervals.
struct Saver<'a> {
    db: HashDatabase,
    db_path: &'a Path,
    /// All the records of an execution have the same time.
    recorded_at: SystemTime,
    pending: Vec<FileRecord>,
    last_saved: Instant,
}

impl<'a> Saver<'a> {
    fn new(db: HashDatabase, db_path: &'a Path) -> Self {
        Self {
            db,
            db_path,
            recorded_at: SystemTime::now(),
            pending: vec![],
            last_saved: Instant::now(),
        }
    }

    fn time_until_next_save(&self) -> Duration {
        SAVE_INTERVAL.saturating_sub(self.last_saved.elapsed())
    }

    fn save(&mut self) -> Result<(), String> {
        self.last_saved = Instant::now();
        if self.pending.is_empty() {
            return Ok(());
        }
        if let Err(e) = self.db.store(&self.pending, self.recorded_at) {
            // the connection may be unusable if the database is on a disconnected network drive
            if let Ok(db) = HashDatabase::open(self.db_path) {
                self.db = db;
            }
            return Err(e.to_string());
        }
        self.pending.clear();
        Ok(())
    }

    /// Save the records. If it fails, they are kept and saved next time.
    fn save_or_postpone(&mut self) {
        if let Err(e) = self.save() {
            eprintln!("{}: {} - saving later", self.db_path.display(), e);
        }
    }

    fn finish(mut self) -> Result<(), String> {
        for delay in SAVE_RETRY_DELAYS {
            let Err(e) = self.save() else { return Ok(()) };
            eprintln!(
                "{}: {} - retrying in {} s",
                self.db_path.display(),
                e,
                delay.as_secs()
            );
            thread::sleep(delay);
        }
        self.save()
    }
}

/// Process the file, whose path is relative to `root`. An error is reported here.
fn process(root: &Path, path: &Path, known: &KnownFiles) -> Outcome {
    let full_path = root.join(path);
    let key = full_path.to_string_lossy();
    let known_state = known.states.get(&*key);

    let result = retry(path, || {
        // The attributes are read before the contents so that a change during the calculation can
        // be detected as a newer modification time.
        let attributes = FileAttributes::read(&full_path)?;
        if known_state.is_some_and(|state| attributes.state().as_ref() == Some(state)) {
            return Ok(Outcome::Skipped);
        }
        println!("{}", path.display());
        Ok(Outcome::Calculated(FileRecord {
            full_path: full_path.clone(),
            hashes: hash_file(&full_path, &known.contents)?,
            attributes,
        }))
    });
    result.unwrap_or_else(|e| {
        eprintln!("{}: {}", path.display(), e);
        Outcome::Failed
    })
}

fn hash_file(path: &Path, known: &KnownContents) -> io::Result<FileHashes> {
    let mut file = File::open(path)?;
    match known.find(&mut file)? {
        Some(hashes) => Ok(hashes),
        None => calc_hashes(&mut file),
    }
}

fn calc_hashes(file: &mut File) -> io::Result<FileHashes> {
    const ALGORITHMS: [HashAlgorithm; 3] = [
        HashAlgorithm::Md5,
        HashAlgorithm::Sha1,
        HashAlgorithm::Sha256,
    ];
    let mut reader = Crc32Reader::new(file);
    let [md5, sha1, sha256] = calc_reader(&mut reader, &ALGORITHMS)?
        .try_into()
        .expect("the number of hashes is the same as that of algorithms");
    let (crc32, size) = reader.finish();

    Ok(FileHashes {
        md5,
        sha1,
        sha256,
        size,
        crc32,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::hashes::HashValue;

    fn hashes(value: u8, crc32: u32) -> FileHashes {
        let hash = || HashValue::new(vec![value].into_boxed_slice());
        FileHashes {
            md5: hash(),
            sha1: hash(),
            sha256: hash(),
            size: 1,
            crc32,
        }
    }

    #[test]
    fn contents_with_ambiguous_crc32_are_unknown() {
        let contents = KnownContents::new(vec![
            hashes(1, 10),
            hashes(1, 10),
            hashes(2, 20),
            hashes(3, 20),
            hashes(2, 20),
        ]);

        let known = &contents.0[&1];
        assert_eq!(known[&10], Some(hashes(1, 10)));
        assert_eq!(known[&20], None);
    }
}
