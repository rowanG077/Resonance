//! Independent cursors over retained source data for music and movie decoders.
use std::{
    fs::{File, Metadata},
    io::{self, Read, Seek, SeekFrom},
    sync::{Arc, Weak},
    time::SystemTime,
};

enum Source {
    File(File),
    Bytes(Arc<[u8]>),
}

#[derive(Clone)]
pub struct StreamReader {
    source: Arc<Source>,
    position: u64,
}

#[derive(PartialEq, Eq)]
struct FileIdentity {
    length: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
    #[cfg(unix)]
    file: (u64, u64),
}

/// A weak identity never keeps a retired source alive for a decoder cache.
pub struct StreamIdentity(Identity);
enum Identity {
    File(FileIdentity),
    Bytes(Weak<Source>),
}
impl PartialEq for StreamIdentity {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (Identity::File(a), Identity::File(b)) => a == b,
            (Identity::Bytes(a), Identity::Bytes(b)) => {
                if Weak::ptr_eq(a, b) {
                    return true;
                }
                matches!((a.upgrade().as_deref(), b.upgrade().as_deref()),
                    (Some(Source::Bytes(a)), Some(Source::Bytes(b))) if Arc::ptr_eq(a,b))
            }
            _ => false,
        }
    }
}
impl Eq for StreamIdentity {}

impl FileIdentity {
    fn new(metadata: &Metadata) -> Option<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt;
        let created = metadata.created().ok();
        #[cfg(not(unix))]
        if created.is_none() {
            return None;
        }
        Some(Self {
            length: metadata.len(),
            modified: metadata.modified().ok()?,
            created,
            #[cfg(unix)]
            file: (metadata.dev(), metadata.ino()),
        })
    }
}

impl StreamReader {
    pub fn new(file: File) -> io::Result<Self> {
        if !file.metadata()?.is_file() {
            return Err(io::Error::other(
                "stream input must be a regular local file",
            ));
        }
        Ok(Self {
            source: Arc::new(Source::File(file)),
            position: 0,
        })
    }

    pub fn from_bytes(bytes: Arc<[u8]>) -> Self {
        Self {
            source: Arc::new(Source::Bytes(bytes)),
            position: 0,
        }
    }

    pub fn len(&self) -> io::Result<u64> {
        match self.source.as_ref() {
            Source::File(file) => Ok(file.metadata()?.len()),
            Source::Bytes(bytes) => Ok(bytes.len() as u64),
        }
    }

    pub fn is_empty(&self) -> io::Result<bool> {
        Ok(self.len()? == 0)
    }

    pub fn identity(&self) -> io::Result<Option<StreamIdentity>> {
        Ok(match self.source.as_ref() {
            Source::File(file) => FileIdentity::new(&file.metadata()?)
                .map(|identity| StreamIdentity(Identity::File(identity))),
            Source::Bytes(_) => Some(StreamIdentity(Identity::Bytes(Arc::downgrade(
                &self.source,
            )))),
        })
    }
}

impl Read for StreamReader {
    fn read(&mut self, bytes: &mut [u8]) -> io::Result<usize> {
        let count = match self.source.as_ref() {
            Source::File(file) => {
                #[cfg(unix)]
                {
                    use std::os::unix::fs::FileExt;
                    file.read_at(bytes, self.position)?
                }
                #[cfg(windows)]
                {
                    use std::os::windows::fs::FileExt;
                    file.seek_read(bytes, self.position)?
                }
            }
            Source::Bytes(source) => {
                let start = usize::try_from(self.position).unwrap_or(usize::MAX);
                source.get(start..).unwrap_or_default().read(bytes)?
            }
        };
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let (base, offset) = match from {
            SeekFrom::Start(position) => (position, 0),
            SeekFrom::Current(offset) => (self.position, offset),
            SeekFrom::End(offset) => (self.len()?, offset),
        };
        self.position = base
            .checked_add_signed(offset)
            .ok_or_else(|| io::Error::other("invalid stream seek"))?;
        Ok(self.position)
    }
}
