//! Independent preparation views over one transition's captured namespace.
use super::*;

pub struct Capture(Arc<Mutex<Snapshot>>);

impl Snapshot {
    pub fn concurrent(self) -> Capture {
        Capture(Arc::new(Mutex::new(self)))
    }

    fn branch(&self) -> Self {
        let mut branch = self
            .library
            .snapshot_with_tables(self.message_tables.clone());
        branch.captured.common = self.captured.common.clone();
        branch
    }

    pub(super) fn with_shared_reader(
        &mut self,
        path: &StorageKey,
        request: Request,
    ) -> Result<Option<Arc<[u8]>>> {
        let source = self.source.as_ref().unwrap().clone();
        let path_lock = source
            .lock()
            .unwrap()
            .read_locks
            .entry(path.to_owned())
            .or_default()
            .clone();
        let _reading = path_lock.lock().unwrap();
        let mut reader = {
            let source = source.lock().unwrap();
            let mut reader = source.branch();
            reader.source = source.source.clone();
            reader.reused = source.reused.clone();
            reader.merge_reader_path(path, &source, 0);
            reader
        };
        // Slow storage and injected I/O delays must not hold
        // the namespace mutex. One path lock still serializes its first capture.
        // The immediate capture owns playback. A nested view still shares
        // its original stream with ancestors without extending their pins.
        let bytes = if matches!(request, Request::Pin) {
            reader.acquire(path, Request::Stream)?;
            reader.keep_stream(path);
            None
        } else {
            reader.acquire(path, request)?
        };
        // A read of common startup bytes also publishes the dependency.
        if let Some(selected) = &bytes
            && !reader.captured.local.bytes.contains_key(path)
        {
            reader.captured.record(path, selected.clone());
        }
        let disk_bytes = reader.captured.disk_bytes;
        source
            .lock()
            .unwrap()
            .merge_reader_path(path, &reader, disk_bytes);
        self.merge_reader_path(path, &reader, disk_bytes);
        Ok(bytes)
    }

    fn merge_reader_path(&mut self, path: &StorageKey, reader: &Snapshot, disk_bytes: u64) {
        self.captured.disk_bytes += disk_bytes;
        if let Some(bytes) = reader.captured.local.bytes.get(path) {
            self.captured.record(path, bytes.clone());
        }
        if let Some(stream) = reader.streams.get(path) {
            self.streams.insert(path.to_owned(), stream.clone());
        }
        if let Some(stream) = reader.captured.pinned.get(path) {
            self.captured.pinned.insert(path.to_owned(), stream.clone());
        }
        if reader.missing.contains(path) {
            self.missing.insert(path.to_owned());
        }
        self.captured
            .overrides
            .record(path.as_str(), reader.captured.overrides.get(path.as_str()));
    }
}

impl Capture {
    pub fn view(&self) -> Snapshot {
        let source = self.0.lock().unwrap();
        let mut snapshot = source.branch();
        if let Some(common) = &snapshot.captured.common {
            snapshot
                .captured
                .overrides
                .include(&source.captured.overrides, |path| {
                    common.bytes.contains_key(&StorageKey::from(path))
                        || common.bindings.contains_key(path)
                });
        }
        snapshot.source = Some(self.0.clone());
        snapshot
    }

    /// All preparation workers must have returned and dropped their views.
    /// The result owns their union, including missing paths and stream handles.
    pub fn finish(self) -> Result<Snapshot> {
        let source = Arc::try_unwrap(self.0)
            .map_err(|_| anyhow::anyhow!("preparation views are still running"))?;
        let mut snapshot = source
            .into_inner()
            .map_err(|_| anyhow::anyhow!("preparation snapshot failed"))?;
        snapshot.read_locks.clear();
        // Worker scheduling cannot change the diagnostic order. Stable sorting
        // preserves each path's original mod override chain.
        snapshot.captured.overrides.sort();
        Ok(snapshot)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::tests::{Fixture, prepare, read_all};

    crate::scenarios! {
        setup { let fixture = Fixture::new(); }

        concurrent_views_share_first_reads_and_finish_with_the_complete_union {
            fixture.write("base/first.bin", b"before");
            fixture.write("base/second.bin", b"second");
            let library = fixture.open(&[])?;
            let capture = library.snapshot().concurrent();
            let mut first = capture.view();
            let original = first.read("first.bin", 64)?;
            fixture.write("base/first.bin", b"after");
            let (same, second) = std::thread::scope(|scope| -> Result<_> {
                let mut view = capture.view();
                let left = scope.spawn(move || view.read("first.bin", 64));
                let mut view = capture.view();
                let right = scope.spawn(move || view.read("second.bin", 64));
                Ok((left.join().unwrap()?, right.join().unwrap()?))
            })?;
            assert!(Arc::ptr_eq(&original, &same));
            assert_eq!(second.as_ref(), b"second");
            assert_eq!(read_all(first.open_stream("first.bin")?)?, b"before");
            assert!(first.read("first.bin", 2).is_err());
            assert!(!first.contains_key("second.bin"));
            drop(first);
            let snapshot = capture.finish()?;
            crate::observe!("published bytes after joining";
                snapshot.captured.disk_bytes => 12;
                snapshot.captured.local.bytes.len() => 2;
                snapshot.captured.local.bytes[&StorageKey::from("first.bin")].as_ref() => b"before";
                library.snapshot().read("first.bin", 64)?.as_ref() => b"after";
            );
        }

        simultaneous_reads_capture_each_path_once_and_merge_all_workers {
            let payload = vec![7; 256 * 1024];
            fixture.write("base/shared.bin", &payload);
            for worker in 0..4 {
                fixture.write(&format!("base/worker-{worker}.bin"), &payload);
            }
            let library = fixture.open(&[])?;
            let capture = library.snapshot().concurrent();
            let barrier = std::sync::Barrier::new(4);
            let results = std::thread::scope(|scope| -> Result<Vec<_>> {
                let workers = (0..4)
                    .map(|worker| {
                        let mut view = capture.view();
                        let barrier = &barrier;
                        scope.spawn(move || -> Result<_> {
                            barrier.wait();
                            let shared = view.read("shared.bin", 256 * 1024)?;
                            let own = format!("worker-{worker}.bin");
                            view.read(&own, 256 * 1024)?;
                            assert_eq!(view.captured.local.bytes.len(), 2);
                            assert!(view.read("shared.bin", 1).is_err());
                            Ok(shared)
                        })
                    })
                    .collect::<Vec<_>>();
                workers
                    .into_iter()
                    .map(|worker| worker.join().unwrap())
                    .collect()
            })?;
            assert!(results.iter().all(|bytes| Arc::ptr_eq(bytes, &results[0])));
            let mut snapshot = capture.finish()?;
            assert_eq!(snapshot.captured.local.bytes.len(), 5);
            assert_eq!(snapshot.captured.disk_bytes, 5 * payload.len() as u64);
            assert!(snapshot.read_locks.is_empty());
            fixture.write("base/shared.bin", b"changed");
            crate::observe!("in-flight replacement";
                snapshot.read("shared.bin", payload.len())?.as_ref() => payload;
                library.snapshot().read("shared.bin", 64)?.as_ref() => b"changed";
            );
        }

        missing_optional_paths_and_stream_selection_are_consistent_between_workers {
            fixture.write("base/stream.bin", b"original");
            let library = fixture.open(&[])?;
            let capture = library.snapshot().concurrent();
            let mut first = capture.view();
            assert!(first.read_optional("optional.bin", 64)?.is_none());
            let first_stream = first.open_stream("stream.bin")?;
            fixture.write("base/optional.bin", b"new");
            fixture.write("base/replacement.bin", b"replacement");
            fs::rename(
                fixture.path("base/replacement.bin"),
                fixture.path("base/stream.bin"),
            )?;
            let mut second = capture.view();
            assert!(second.read_optional("optional.bin", 64)?.is_none());
            assert!(second.read("optional.bin", 64).is_err());
            let second_stream = second.open_stream("stream.bin")?;
            for stream in [first_stream, second_stream] {
                assert_eq!(read_all(stream)?, b"original");
            }
            second.verify("stream.bin", 64, b"original")?;
            drop(first);
            drop(second);
            let snapshot = capture.finish()?;
            crate::observe!("joined optional reads and streams";
                snapshot.missing.contains(&StorageKey::from("optional.bin"));
                snapshot.streams.contains_key(&StorageKey::from("stream.bin"));
            );
            let mut fresh = fixture.snapshot(&[])?;
        } => [
            fresh.read_optional("optional.bin", 64)?.as_deref() => Some(b"new".as_slice()),
        ];

        workers_reuse_the_same_requested_seed_bytes_without_retaining_its_owner {
            fixture.write("base/shared.bin", b"original");
            let library = fixture.open(&[])?;
            let mut seed = library.snapshot();
            let bytes = seed.read("shared.bin", 64)?;
            let seed = Arc::new(prepare(seed, false)?);
            let owner = Arc::downgrade(&seed);
            let mut snapshot = library.snapshot();
            snapshot.reuse(seed.clone())?;
            let capture = snapshot.concurrent();
            fixture.write("base/shared.bin", b"edited");
            let mut view = capture.view();
            assert_eq!(read_all(view.open_stream("shared.bin")?)?, b"original");
            view.verify_shared("shared.bin", 64, &bytes)?;
            assert!(
                view.reuse(seed.clone()).is_err(),
                "a view cannot choose its own seed"
            );
            drop(view);
            let output = prepare(capture.finish()?, false)?;
            drop(seed);
        } => [
            owner.upgrade().is_none(),
            &*output.read("shared.bin")? => b"original",
        ];
    }
}
