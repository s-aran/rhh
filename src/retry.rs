//! Retry of file operations that fail because of temporary network errors.

use std::{
    io::{self, ErrorKind},
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::Duration,
};

const DELAYS: [Duration; 3] = [
    Duration::from_secs(1),
    Duration::from_secs(3),
    Duration::from_secs(10),
];

/// If this number of operations have failed in a row in spite of retries, the network is regarded
/// as disconnected, and the following ones are not retried until one of them succeeds. Otherwise
/// it would take a very long time to finish when there are many files.
const MAX_FAILURES: usize = 20;

static FAILURES: AtomicUsize = AtomicUsize::new(0);

/// Execute the operation on the file, and retry it if a network error occurs.
pub fn retry<T>(path: &Path, operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retry_with(&DELAYS, &FAILURES, path, operation)
}

fn retry_with<T>(
    delays: &[Duration],
    failures: &AtomicUsize,
    path: &Path,
    mut operation: impl FnMut() -> io::Result<T>,
) -> io::Result<T> {
    let mut delays = delays.iter();
    loop {
        let error = match operation() {
            Ok(value) => {
                failures.store(0, Ordering::Relaxed);
                return Ok(value);
            }
            Err(e) if is_network_error(&e) => e,
            Err(e) => return Err(e),
        };

        let is_disconnected = failures.load(Ordering::Relaxed) >= MAX_FAILURES;
        let Some(delay) = delays.next().filter(|_| !is_disconnected) else {
            failures.fetch_add(1, Ordering::Relaxed);
            return Err(error);
        };
        eprintln!(
            "{}: {} - retrying in {} s",
            path.display(),
            error,
            delay.as_secs()
        );
        thread::sleep(*delay);
    }
}

/// Returns whether the file exists. Unlike `Path::exists`, it is an error if that is unknown.
pub fn exists(path: &Path) -> io::Result<bool> {
    match retry(path, || path.metadata()) {
        Ok(_) => Ok(true),
        Err(e) if is_not_found(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Returns whether the error means that the file certainly does not exist.
pub fn is_not_found(error: &io::Error) -> bool {
    // some network errors are also classified as `NotFound`
    matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory)
        && !is_network_error(error)
}

fn is_network_error(error: &io::Error) -> bool {
    /// The system error codes of Windows, many of which do not have a specific `ErrorKind`.
    const WINDOWS_ERRORS: [i32; 17] = [
        51,   // ERROR_REM_NOT_LIST
        53,   // ERROR_BAD_NETPATH
        54,   // ERROR_NETWORK_BUSY
        55,   // ERROR_DEV_NOT_EXIST
        58,   // ERROR_BAD_NET_RESP
        59,   // ERROR_UNEXP_NET_ERR
        64,   // ERROR_NETNAME_DELETED
        67,   // ERROR_BAD_NET_NAME
        71,   // ERROR_REQ_NOT_ACCEP
        121,  // ERROR_SEM_TIMEOUT
        1222, // ERROR_NO_NETWORK
        1225, // ERROR_CONNECTION_REFUSED
        1231, // ERROR_NETWORK_UNREACHABLE
        1232, // ERROR_HOST_UNREACHABLE
        1235, // ERROR_REQUEST_ABORTED
        1236, // ERROR_CONNECTION_ABORTED
        1256, // ERROR_HOST_DOWN
    ];

    let is_windows_error = cfg!(windows)
        && error
            .raw_os_error()
            .is_some_and(|code| WINDOWS_ERRORS.contains(&code));
    is_windows_error
        || matches!(
            error.kind(),
            ErrorKind::TimedOut
                | ErrorKind::NetworkDown
                | ErrorKind::NetworkUnreachable
                | ErrorKind::HostUnreachable
                | ErrorKind::ConnectionReset
                | ErrorKind::ConnectionAborted
                | ErrorKind::ConnectionRefused
                | ErrorKind::NotConnected
                | ErrorKind::StaleNetworkFileHandle
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Fails `failure_count` times with `kind`. Returns the result and the number of executions.
    fn execute(
        failures: &AtomicUsize,
        kind: ErrorKind,
        failure_count: usize,
    ) -> (io::Result<()>, usize) {
        let mut count = 0;
        let result = retry_with(&[Duration::ZERO; 3], failures, Path::new("a"), || {
            count += 1;
            if count <= failure_count {
                Err(kind.into())
            } else {
                Ok(())
            }
        });
        (result, count)
    }

    #[test]
    fn only_network_errors_are_retried() {
        let failures = AtomicUsize::new(0);
        let (result, count) = execute(&failures, ErrorKind::TimedOut, 3);
        assert!(result.is_ok());
        assert_eq!(count, 4);

        let (result, count) = execute(&failures, ErrorKind::TimedOut, 4);
        assert!(result.is_err());
        assert_eq!(count, 4);

        let (result, count) = execute(&failures, ErrorKind::PermissionDenied, 1);
        assert!(result.is_err());
        assert_eq!(count, 1);
    }

    #[test]
    fn retry_is_suspended_while_disconnected() {
        let failures = AtomicUsize::new(MAX_FAILURES);
        assert_eq!(execute(&failures, ErrorKind::TimedOut, 1).1, 1);
        assert!(execute(&failures, ErrorKind::TimedOut, 0).0.is_ok());
        assert_eq!(execute(&failures, ErrorKind::TimedOut, 1).1, 2);
    }

    #[test]
    fn missing_files_are_distinguished_from_network_errors() {
        assert!(exists(Path::new("Cargo.toml")).unwrap());
        assert!(!exists(Path::new("missing")).unwrap());
        if cfg!(windows) {
            assert!(is_not_found(&io::Error::from_raw_os_error(2)));
            assert!(!is_not_found(&io::Error::from_raw_os_error(53)));
            assert!(is_network_error(&io::Error::from_raw_os_error(53)));
        }
    }
}
