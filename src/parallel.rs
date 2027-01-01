use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
};

use rayon::{ThreadPoolBuildError, ThreadPoolBuilder};

/// Set the number of threads used by both rayon and the functions below.
/// This must be called before any parallel processing.
pub fn set_thread_count(count: usize) -> Result<(), ThreadPoolBuildError> {
    ThreadPoolBuilder::new().num_threads(count).build_global()
}

/// Apply `f` to the items on multiple threads and return the results in the order of `items`.
/// Each result is available as soon as it and all the previous ones are calculated.
/// If the iterator is dropped, the items that are not started yet are skipped.
pub fn map_ordered<T, R, F>(items: Vec<T>, f: F) -> impl Iterator<Item = R>
where
    T: Send + 'static,
    R: Send + 'static,
    F: Fn(T) -> R + Send + Sync + 'static,
{
    let (tasks, receivers): (Vec<_>, Vec<_>) = items
        .into_iter()
        .map(|item| {
            let (sender, receiver) = mpsc::channel();
            ((item, sender), receiver)
        })
        .unzip();
    spawn_workers(tasks, f);

    receivers
        .into_iter()
        .map(|receiver| receiver.recv().expect("worker thread panicked"))
}

/// Apply `f` to the items on multiple threads and return the results in the order of completion.
/// If the receiver is dropped, the items that are not started yet are skipped.
pub fn map_unordered<T, R, F>(items: Vec<T>, f: F) -> mpsc::Receiver<R>
where
    T: Send + 'static,
    R: Send + 'static,
    F: Fn(T) -> R + Send + Sync + 'static,
{
    let (sender, receiver) = mpsc::channel();
    let tasks = items
        .into_iter()
        .map(|item| (item, sender.clone()))
        .collect();
    spawn_workers(tasks, f);
    receiver
}

/// Start threads that apply `f` to the items and send each result to the sender of the item.
fn spawn_workers<T, R, F>(tasks: Vec<(T, mpsc::Sender<R>)>, f: F)
where
    T: Send + 'static,
    R: Send + 'static,
    F: Fn(T) -> R + Send + Sync + 'static,
{
    let thread_count = rayon::current_num_threads().min(tasks.len());
    let queue = Arc::new(Mutex::new(tasks.into_iter()));
    let f = Arc::new(f);

    for _ in 0..thread_count {
        let queue = Arc::clone(&queue);
        let f = Arc::clone(&f);
        thread::spawn(move || {
            loop {
                // the lock must be released before calling `f`
                let task = queue.lock().unwrap().next();
                let Some((item, sender)) = task else { break };
                if sender.send(f(item)).is_err() {
                    break;
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn results_are_in_the_order_of_items() {
        let results = map_ordered((0..100u64).collect(), |i| {
            // finish the earlier items later
            thread::sleep(Duration::from_millis((100 - i) / 10));
            i * 2
        });
        assert!(results.eq((0..100).map(|i| i * 2)));
    }

    #[test]
    fn unordered_results_are_complete() {
        let mut results: Vec<_> = map_unordered((0..100).collect(), |i| i * 2)
            .iter()
            .collect();
        results.sort();
        assert!(results.into_iter().eq((0..100).map(|i| i * 2)));
    }

    #[test]
    fn no_items() {
        assert_eq!(map_unordered(vec![], |i: i32| i).iter().count(), 0);
        assert_eq!(map_ordered(vec![], |i: i32| i).count(), 0);
    }
}
