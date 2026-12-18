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
                match (a.upgrade(), b.upgrade()) {
                    (Some(a), Some(b)) => match (a.as_ref(), b.as_ref()) {
                        (Source::Bytes(a), Source::Bytes(b)) => Arc::ptr_eq(a, b),
                        _ => false,
                    },
                    _ => false,
                }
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
                let start = usize::try_from(self.position)
                    .unwrap_or(usize::MAX)
                    .min(source.len());
                let count = bytes.len().min(source.len() - start);
                bytes[..count].copy_from_slice(&source[start..start + count]);
                count
            }
        };
        self.position += count as u64;
        Ok(count)
    }
}

impl Seek for StreamReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        self.position = match from {
            SeekFrom::Start(position) => position,
            SeekFrom::Current(offset) => self
                .position
                .checked_add_signed(offset)
                .ok_or_else(|| io::Error::other("invalid stream seek"))?,
            SeekFrom::End(offset) => self
                .len()?
                .checked_add_signed(offset)
                .ok_or_else(|| io::Error::other("invalid stream seek"))?,
        };
        Ok(self.position)
    }
}
