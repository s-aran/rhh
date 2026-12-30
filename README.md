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
* Files are stored with their absolute paths. If the directory is moved, regenerate the hash DB.
* The hash DB itself is not stored.

### Update Hash DB

```sh
./rhh --update-db
```

* The hash value of the file found by recursively searching the current directory are stored in the hash DB.
* If the hash DB does not exist, the command fails.
* If the hash DB was created by an older version with a different format, the command fails. Recreate it with `--init-db`.
* The hash DB itself is not stored.
* Files that do not exist in the hash DB are stored in the hash DB.
* Files that in the hash DB and on the filesystem are stored in the DB by recalculating the hash values.
* Files that exist in the hash DB but are not on the filesystem are ignored.

### Search Hash DB

```sh
./rhh --use-db FILE1 FILE2 ...
```

* You can specify one or more files.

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
