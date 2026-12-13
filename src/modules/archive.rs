//! A bundle archive file, held open while a context reads it.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

use box_format::core::ArchiveReader;
use box_format::{BoxMetadata, BoxPath, Compression, ExtractError, FileRecord, OpenError};
use mmap_io::{MemoryMappedFile, MmapMode, segment::Segment};

use super::{AssetBytes, Error};

/// What tells one state of an archive's file from another: a file rewritten
/// in place changes at least one of them.
#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    length: u64,
    modified: Option<SystemTime>,
}

impl Stamp {
    fn of(file: &std::fs::File) -> std::io::Result<Stamp> {
        let metadata = file.metadata()?;
        Ok(Stamp {
            length: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }

    /// Nanoseconds since the epoch, or 0 for a time before it or none.
    #[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
    fn nanos(&self) -> u128 {
        self.modified
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| d.as_nanos())
    }
}

// [spec:drt:req:bundle.archive.held]
// [spec:drt:req:bundle.archive.changed]
/// A bundle archive (`.drb`) on the host, open for as long as this lives. Its
/// index and its members are read through the one handle it opened, from one
/// memory map of it, so an archive renamed over its path leaves this reading
/// its own. Every read first checks that the file's length and modification
/// time are those it was opened with, and fails if not, since in a file
/// rewritten in place the index's offsets point at other bytes.
pub struct Archive {
    /// The archive's real path.
    path: PathBuf,
    /// The handle the archive was opened through. The map holds a clone of
    /// it; this one is what [`Stamp::of`] asks, and what models are mapped
    /// from.
    file: std::fs::File,
    map: Arc<MemoryMappedFile>,
    index: ArchiveReader<'static>,
    stamp: Stamp,
}

impl Archive {
    /// Opens the box archive at `path`, failing as `BoxFileReader::open`
    /// does for one that is not a box archive.
    pub fn open(path: impl AsRef<Path>) -> Result<Archive, OpenError> {
        let path = path.as_ref();
        let path =
            std::fs::canonicalize(path).map_err(|e| OpenError::InvalidPath(e, path.into()))?;
        let failed = |e| OpenError::ReadFailed(e, path.clone());
        let file = std::fs::File::open(&path).map_err(failed)?;
        let stamp = Stamp::of(&file).map_err(failed)?;
        // SAFETY: nothing in this process writes to or truncates the archive.
        // Another process that rewrites it in place changes its stamp, which
        // every read checks before it touches the map; one that truncates it
        // in the middle of a read can still fault that read, as it can any
        // map of a file.
        let map = unsafe {
            MemoryMappedFile::from_file(
                file.try_clone().map_err(failed)?,
                MmapMode::ReadOnly,
                &path,
            )
        }
        .map_err(|e| failed(std::io::Error::other(e)))?;
        let map = Arc::new(map);
        let length = map.len();

        let head = Segment::new(Arc::clone(&map), 0, length.min(32))
            .and_then(|head| head.as_slice().map(|s| s.to_vec()))
            .map_err(|e| OpenError::MissingHeader(std::io::Error::other(e)))?;
        let header =
            ArchiveReader::parse_header(&head).map_err(|e| OpenError::MissingHeader(e.into()))?;
        let trailer = header.trailer.ok_or(OpenError::MissingTrailer)?.get();
        let trailer = length
            .checked_sub(trailer)
            .ok_or_else(|| {
                OpenError::InvalidTrailer(std::io::Error::new(
                    std::io::ErrorKind::UnexpectedEof,
                    format!("the metadata trailer starts at byte {trailer}, past the end of the archive at byte {length}"),
                ))
            })
            .and_then(|len| {
                Segment::new(Arc::clone(&map), trailer, len)
                    .map_err(|e| OpenError::InvalidTrailer(std::io::Error::other(e)))
            })?;
        let trailer = trailer
            .as_slice()
            .map_err(|e| OpenError::InvalidTrailer(std::io::Error::other(e)))?;
        let meta = ArchiveReader::parse_metadata(&trailer, header.version)
            .map_err(OpenError::InvalidTrailer)?;
        let index = ArchiveReader::new(header, meta, 0).into_owned();

        Ok(Archive {
            path,
            file,
            map,
            index,
            stamp,
        })
    }

    /// The archive's real path.
    pub fn path(&self) -> &Path {
        &self.path
    }

    // [spec:drt:req:bundle.archive.held]
    // [spec:drt:req:bundle.archive.changed]
    /// `<path>:<length>:<mtime>` of the archive as it was opened, which
    /// [`Context::file_identity`](super::Context::file_identity) gives its
    /// members' identities from. Fails, as the asset at `asset`'s, if the
    /// archive has changed since.
    #[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
    pub(crate) fn identity(&self, asset: &str) -> Result<String, Error> {
        self.check(asset)?;
        Ok(format!(
            "{}:{}:{}",
            self.path.display(),
            self.stamp.length,
            self.stamp.nanos()
        ))
    }

    /// Fails, as the asset at `asset`'s, if the archive's file has another
    /// length or modification time than it was opened with.
    pub(crate) fn check(&self, asset: &str) -> Result<(), Error> {
        match Stamp::of(&self.file) {
            Ok(stamp) if stamp == self.stamp => Ok(()),
            Ok(_) => Err(Error::msg(format!(
                "the bundle archive `{}` changed while it was open",
                self.path.display()
            ))
            .at_file(asset)),
            Err(e) => Err(Error::wrap(e).at_file(asset)),
        }
    }

    /// The archive's index, after checking it still describes the file.
    pub(crate) fn metadata(&self, asset: &str) -> Result<&BoxMetadata<'static>, Error> {
        self.check(asset)?;
        Ok(self.index.metadata())
    }

    /// The record of the file at `path`, or `None` if the archive has none
    /// there. Fails for anything else at `path`.
    pub(crate) fn file(&self, path: &Path) -> Result<Option<&FileRecord<'static>>, Error> {
        let shown = path.display().to_string();
        self.check(&shown)?;
        let at = BoxPath::new(path).map_err(|e| Error::wrap(e).at_file(&shown))?;
        match self.index.find(&at) {
            None => Ok(None),
            Some(record) => record
                .as_file()
                .map(Some)
                .ok_or_else(|| Error::msg("Not a file").at_file(&shown)),
        }
    }

    /// The bytes of the file at `path`, or `None` if the archive has none
    /// there: mapped in place if it is stored, or decompressed.
    pub(crate) fn get(&self, path: &Path) -> Result<Option<AssetBytes>, Error> {
        let Some(record) = self.file(path)? else {
            return Ok(None);
        };
        let shown = path.display().to_string();
        let segment = self.segment(record).map_err(|e| e.at_file(&shown))?;
        if record.compression == Compression::Stored {
            return Ok(Some(AssetBytes::Mapped(segment)));
        }
        let data = segment
            .as_slice()
            .map_err(|e| Error::wrap(e).at_file(&shown))?;
        let bytes = self
            .index
            .decompress(record, &data)
            .map_err(|e| Error::wrap(e).at_file(&shown))?;
        Ok(Some(AssetBytes::Memory(bytes.into())))
    }

    /// The bytes of the file at `path`, as [`get`](Self::get) gives them.
    /// Fails if the archive has none there.
    pub(crate) fn read(&self, path: &Path) -> Result<AssetBytes, Error> {
        self.get(path)?.ok_or_else(|| {
            Error::wrap(ExtractError::NotFoundInArchive(path.into()))
                .at_file(path.display().to_string())
        })
    }

    /// The span of the map that holds `record`'s data.
    fn segment(&self, record: &FileRecord<'_>) -> Result<Segment, Error> {
        let (offset, length) = self.index.file_location(record).map_err(Error::wrap)?;
        Segment::new(Arc::clone(&self.map), offset, length).map_err(Error::wrap)
    }
}

/// The archive as a file system the transducer loaders read, each file a
/// member, mapped from the archive's handle.
pub(crate) struct Members<'a>(pub(crate) &'a Archive);

impl divvun_fst::vfs::Filesystem for Members<'_> {
    type File = Member;

    // [spec:drt:req:bundle.archive.held]
    // [spec:drt:req:bundle.archive.changed]
    fn open_file<P: AsRef<Path>>(&self, path: P) -> std::io::Result<Member> {
        let path = path.as_ref();
        let record = self
            .0
            .file(path)
            .map_err(std::io::Error::other)?
            .filter(|record| record.compression == Compression::Stored)
            .ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("no file stored uncompressed at {}", path.display()),
                )
            })?;
        let segment = self.0.segment(record).map_err(std::io::Error::other)?;
        Ok(Member {
            file: self.0.file.try_clone()?,
            offset: record.data.get(),
            segment,
            read_pos: 0,
        })
    }

    fn copy_to_temp_dir<P: AsRef<Path>>(&self, path: P) -> std::io::Result<tempfile::TempDir> {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!(
                "{} is in a bundle archive, which is read in place, not copied out",
                path.as_ref().display()
            ),
        ))
    }
}

/// A member of an [`Archive`], read through the archive's handle.
#[derive(Debug)]
pub(crate) struct Member {
    file: std::fs::File,
    /// Where the member's data starts in the archive.
    offset: u64,
    segment: Segment,
    /// Where the `Read` impl reads next.
    read_pos: usize,
}

impl Member {
    fn slice(&self) -> std::io::Result<mmap_io::MappedSlice<'_>> {
        self.segment.as_slice().map_err(std::io::Error::other)
    }

    fn mapped(&self, offset: u64, len: usize) -> std::io::Result<memmap2::Mmap> {
        // SAFETY: as for the archive's own map in `Archive::open`: the
        // archive was checked unchanged when the member was opened.
        unsafe {
            memmap2::MmapOptions::new()
                .offset(self.offset + offset)
                .len(len)
                .map(&self.file)
        }
    }
}

impl Read for Member {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let bytes = self.slice()?;
        let rest = bytes.get(self.read_pos..).unwrap_or_default();
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        drop(bytes);
        self.read_pos += n;
        Ok(n)
    }
}

impl divvun_fst::vfs::File for Member {
    fn len(&self) -> std::io::Result<u64> {
        Ok(self.segment.len())
    }

    fn is_empty(&self) -> std::io::Result<bool> {
        Ok(self.segment.is_empty())
    }

    #[cfg(unix)]
    fn read_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<usize> {
        let bytes = self.slice()?;
        let rest = usize::try_from(offset)
            .ok()
            .and_then(|start| bytes.get(start..))
            .unwrap_or_default();
        let n = rest.len().min(buf.len());
        buf[..n].copy_from_slice(&rest[..n]);
        Ok(n)
    }

    #[cfg(unix)]
    fn read_exact_at(&self, buf: &mut [u8], offset: u64) -> std::io::Result<()> {
        if self.read_at(buf, offset)? < buf.len() {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        Ok(())
    }

    fn contents(&self) -> std::io::Result<divvun_fst::vfs::Bytes> {
        Ok(divvun_fst::vfs::Bytes::from(&*self.slice()?))
    }

    unsafe fn memory_map(&self) -> std::io::Result<memmap2::Mmap> {
        self.mapped(0, self.segment.len() as usize)
    }

    unsafe fn partial_memory_map(&self, offset: u64, len: usize) -> std::io::Result<memmap2::Mmap> {
        let available = self.segment.len().saturating_sub(offset) as usize;
        self.mapped(offset, len.min(available))
    }
}

#[cfg(test)]
pub(crate) mod tests;
