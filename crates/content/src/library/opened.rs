//! Keep validation and reading on the same file handle. In particular, Windows
//! canonicalize opens a handle itself; do not call it before opening for data.
use super::*;

pub(super) enum Opened {
    File {
        file: File,
        path: PathBuf,
        metadata: fs::Metadata,
    },
    Bytes(Arc<[u8]>),
}

impl Opened {
    pub(super) fn file(root: &Path, logical: &str, label: &str) -> Result<Option<Self>> {
        #[cfg(not(windows))]
        let path = {
            let path = root.join(logical);
            match fs::symlink_metadata(&path) {
                Ok(metadata) => ensure_regular(metadata.file_type(), false, label, logical)?,
                Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error).with_context(|| path.display().to_string()),
            }
            path
        };
        #[cfg(windows)]
        let path = root.join(logical);
        let file = match File::open(&path) {
            Ok(file) => file,
            #[cfg(windows)]
            Err(error) if error.kind() == ErrorKind::NotFound => {
                ensure!(
                    !fs::symlink_metadata(&path).is_ok(),
                    "dangling content link: {}",
                    path.display()
                );
                return Ok(None);
            }
            Err(error) => return Err(error).with_context(|| path.display().to_string()),
        };
        super::source::reject_links(&path)?;
        #[cfg(windows)]
        let path = final_path(&file).with_context(|| format!("resolve open content {logical}"))?;
        ensure!(
            path.starts_with(root),
            "content path escapes layer {}: {logical}",
            label
        );
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file(),
            "content resource is not a file in {}: {logical}",
            label
        );
        Ok(Some(Self::File {
            file,
            path,
            metadata,
        }))
    }

    pub(super) fn read(self, limit: usize) -> Result<Arc<[u8]>> {
        match self {
            Self::Bytes(bytes) => {
                ensure!(
                    bytes.len() <= limit,
                    "content resource exceeds {limit} bytes"
                );
                Ok(bytes)
            }
            Self::File {
                file,
                path,
                metadata,
            } => Self::read_bounded(file, metadata.len(), limit)
                .with_context(|| path.display().to_string()),
        }
    }

    pub(super) fn read_bounded(reader: impl Read, length: u64, limit: usize) -> Result<Arc<[u8]>> {
        ensure!(
            length <= limit as u64,
            "content resource exceeds {limit} bytes"
        );
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length as usize)?;
        reader
            .take((limit as u64).saturating_add(1))
            .read_to_end(&mut bytes)?;
        ensure!(
            bytes.len() <= limit,
            "content resource grew beyond {limit} bytes"
        );
        Ok(bytes.into())
    }

    pub(super) fn into_stream(self) -> Result<StreamReader> {
        Ok(match self {
            Self::File { file, .. } => StreamReader::new(file)?,
            Self::Bytes(bytes) => StreamReader::from_bytes(bytes),
        })
    }
}

#[cfg(windows)]
fn final_path(file: &File) -> std::io::Result<PathBuf> {
    use std::{
        ffi::OsString,
        os::windows::{ffi::OsStringExt, io::AsRawHandle},
    };
    use windows_sys::Win32::Storage::FileSystem::{
        FILE_NAME_NORMALIZED, GetFinalPathNameByHandleW, VOLUME_NAME_DOS,
    };
    let mut buffer = vec![0u16; 256];
    loop {
        // SAFETY: the borrowed handle stays open, and the writable UTF-16
        // buffer has the declared capacity throughout this synchronous call.
        let length = unsafe {
            GetFinalPathNameByHandleW(
                file.as_raw_handle(),
                buffer.as_mut_ptr(),
                u32::try_from(buffer.len())
                    .map_err(|_| std::io::Error::other("content path too long"))?,
                FILE_NAME_NORMALIZED | VOLUME_NAME_DOS,
            )
        };
        if length == 0 {
            return Err(std::io::Error::last_os_error());
        }
        if (length as usize) < buffer.len() {
            return Ok(PathBuf::from(OsString::from_wide(
                &buffer[..length as usize],
            )));
        }
        buffer.resize(length as usize + 1, 0);
    }
}
