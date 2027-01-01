# rhh

Calculating and Verifying Hash Value

## Supported algorithms

* MD5
* SHA1
* SHA256

## Usage

### Calculate a hash value from stdin

```sh
./rhh
```

* Please send an EOF to decide your input.
  * Windows (e.g., Command Prompt, PowerShell, nushell, ...): Press Ctrl + Z to send EOF.
  * macOS, Linux, Unix (e.g., sh, csh, bash, zsh, fish, ...): Press Ctrl + D to send EOF.

### Calculate a hash value from file

```sh
./rhh FILE1 FILE2 ...
```

* You can specify one or more files.

### Verify the file

```sh
./rhh -c CHECKSUM [--ignore | --ignore-missing]
```

* Specify only one CHECKSUM.
* If `OK` is displayed, the verification is successful. `FAILED` indicates a hash value mismatch.
* The exit code is not 0 if any file is `FAILED` or cannot be verified.
* If the --ignore or --ignore-missing option is specified, the missing files listed in CHECKSUM are ignored.

### Initialize Hash DB

```sh
./rhh --init-db
```

* The hash value of the found by recursively searching the current directory are stored in in the hash DB.
* If the hash DB already exists, remove the DB file, and regenerate it.
* The creation time, the modification time and the type (`file` or `link`) of each file are also stored. For a symbolic link, they are those of the link itself, while the hash values are those of its target.
* The size of each file in bytes and its CRC32 are also stored. For a symbolic link, they are those of its target.
* Files are stored with their absolute paths. If the directory is moved, regenerate the hash DB.
* The hash DB itself is not stored.

### Update Hash DB

```sh
./rhh --update-db [--skip-unmodified] [--fast]
```

* The hash value of the file found by recursively searching the current directory are stored in the hash DB.
* If the hash DB does not exist, the command fails.
* The hash DB itself is not stored.
* Files that do not exist in the hash DB are stored in the hash DB.
* Files that in the hash DB and on the filesystem are stored in the DB by recalculating the hash values.
* Files that exist in the hash DB but are not on the filesystem are ignored.
* If `--skip-unmodified` is specified, files whose size and modification time are the same as those in the hash DB are skipped without being read.
  * Use this to resume an interrupted execution (including `--init-db`), or to process only the files that could not be read last time.
  * Files modified without changing the size and the modification time are overlooked.
  * Symbolic links are not skipped.
* The results are saved about every 30 seconds, so they are not lost even if the execution is interrupted.
* If `--fast` is specified, files whose size and CRC32 are the same as those of any file in the hash DB, including files at other paths, are regarded as having the same contents. The stored MD5, SHA1 and SHA256 are used instead of calculating them.
  * Files are compared with the hash DB as of the start of the command, not with files added by the same execution.
  * All files are still read. A file is read twice if only its size is the same.
  * It is not reliable: CRC32 may be the same by chance (about 1 in 4.3 billion for each pair of different files of the same size), and it can easily be forged. Do not use this to detect tampering. Different files may also be shown by `--duplicates`, so run `--update-db` without `--fast` before deleting files.
  * All hash values are calculated for files whose CRC32 is not stored yet, such as those in a hash DB converted from an older version.

### Search Hash DB

```sh
./rhh --use-db FILE1 FILE2 ...
```

* You can specify one or more files.

### Show duplicate files

```sh
./rhh --duplicates [--sort name|time] [--skip-first] [--skip-last]
```

* The paths of the files with the same contents (SHA256) in the hash DB are displayed. Groups are separated by a blank line.
* `--sort` specifies the order in each group.
  * `name` (default): order of the absolute paths
  * `time`: order of the time recorded in the hash DB, oldest first. Files with the same time are in order of `name`.
* `--skip-first` hides the first file of each group, and `--skip-last` hides the last one. If either is specified, blank lines are not displayed.
* The recorded time is kept by `--update-db` unless the contents of the file are changed. `--init-db` resets it, and files stored by the same execution have the same time.
* Files that no longer exist are not displayed. Files that cannot be checked because of an error, such as a network error, are not displayed either, but the error is displayed and the exit code is not 0. If multiple paths refer to the same file through symbolic links, only the first one is displayed.
* The hash values are not recalculated. Run `--update-db` beforehand if files may have been changed.

### Hash DB created by an older version

* If the format of the hash DB is old, `--update-db` and `--duplicates` automatically convert it to the current one. If the conversion fails, the hash DB is not changed.
* In very old formats, the paths are relative. They are converted to absolute paths based on the directory that has the hash DB. If the hash DB has been moved from the original directory, recreate it with `--init-db` instead.
* The creation time, the modification time and the type of files that are not in the old format are read from the recorded paths. They are empty for files that no longer exist. The recorded time is the time of the conversion.
* If the old format does not have the size of files, it is also read from the recorded paths. It is empty until the next `--update-db` for symbolic links and for files that no longer exist or have a different modification time from the recorded one.
* The hash values are not recalculated. Run `--update-db` if files may have been changed after they were recorded. CRC32, which is not in old formats, is empty until then.
* A converted hash DB cannot be used by older versions of rhh.

### Network errors

* If a network error occurs while accessing a file, it is retried up to 3 times (after 1, 3 and 10 seconds).
* If 20 files fail in a row in spite of retries, the network is regarded as disconnected, and the following files are not retried until one of them succeeds.

### Specify the number of threads

```sh
./rhh -j N FILE1 FILE2 ...
```

* `-j N` (`--jobs N`) can be combined with any of the above usages. N must be between 1 and 1024.
* If omitted, the number of logical CPUs is used.
* On HDDs, reading many files at the same time may be slow. In that case, try `-j 1`.

### Others

#### Version
  
```sh
./rhh --version
```

#### Help

```sh
./rhh --help
```
