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
///
/// The archive is a file, or a member stored in another archive
/// ([`embedded`](Self::embedded)), which is read in place all the same.
pub struct Archive {
    /// The real path of the file.
    path: PathBuf,
    /// The path in the file of the member this archive is, each archive it
    /// lies in followed by `:`, or empty for an archive that is the file.
    member: String,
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
        let index = read_index(&map, 0, map.len())?;

        Ok(Archive {
            path,
            member: String::new(),
            file,
            map,
            index,
            stamp,
        })
    }

    // [spec:drt:req:bundle.archive.embedded]
    /// The archive stored in this one at `member`, read from this one's map
    /// of the file: nothing is copied out. Fails, as an error in `member`,
    /// if there is no file there, if it is compressed, or if it is not a box
    /// archive.
    pub fn embedded(self, member: &str) -> Result<Archive, Error> {
        let refused = |why: &str| {
            Error::msg(format!(
                "cannot open the archive in `{}` ({why})",
                self.path.display()
            ))
            .at_file(member)
        };
        let path = crate::util::asset_path::normalise(member).map_err(refused)?;
        let record = self
            .file(Path::new(&path))?
            .ok_or_else(|| refused("there is no such file in it"))?;
        if record.compression != Compression::Stored {
            return Err(refused("it is compressed, and is read in place"));
        }
        let (offset, length) = self
            .index
            .file_location(record)
            .map_err(|e| Error::wrap(e).at_file(member))?;
        let index =
            read_index(&self.map, offset, length).map_err(|e| Error::wrap(e).at_file(member))?;

        Ok(Archive {
            member: format!("{}{path}:", self.member),
            index,
            ..self
        })
    }

    /// The real path of the file the archive is, or lies in.
    pub fn path(&self) -> &Path {
        &self.path
    }

    // [spec:drt:req:bundle.archive.held]
    // [spec:drt:req:bundle.archive.changed]
    // [spec:drt:sem:bundle.assets.identity+2]
    /// The identity of the member at `asset`: `<path>:<length>:<mtime>` of
    /// the file as it was opened, then the path in it, `<asset>`, or
    /// `<member>:<asset>` for an archive embedded at `<member>`. Fails, as
    /// the asset at `asset`'s, if the file has changed since.
    #[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
    pub(crate) fn identity(&self, asset: &str) -> Result<String, Error> {
        self.check(asset)?;
        Ok(format!(
            "{}:{}:{}:{}{asset}",
            self.path.display(),
            self.stamp.length,
            self.stamp.nanos(),
            self.member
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

// [spec:drt:req:bundle.archive.embedded]
/// The index of the archive that lies in `map` at `base` and is `length`
/// bytes long. Its trailer ends where the archive does, so what follows an
/// embedded archive in the file is never read as part of it.
fn read_index(
    map: &Arc<MemoryMappedFile>,
    base: u64,
    length: u64,
) -> Result<ArchiveReader<'static>, OpenError> {
    let archive = Segment::new(Arc::clone(map), base, length)
        .map_err(|e| OpenError::MissingHeader(std::io::Error::other(e)))?;
    let bytes = archive
        .as_slice()
        .map_err(|e| OpenError::MissingHeader(std::io::Error::other(e)))?;
    let header =
        ArchiveReader::parse_header(&bytes).map_err(|e| OpenError::MissingHeader(e.into()))?;
    let start = header.trailer.ok_or(OpenError::MissingTrailer)?.get();
    let trailer = usize::try_from(start)
        .ok()
        .and_then(|start| bytes.get(start..))
        .ok_or_else(|| {
            OpenError::InvalidTrailer(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                format!("the metadata trailer starts at byte {start}, past the end of the archive at byte {length}"),
            ))
        })?;
    let meta = ArchiveReader::parse_metadata(trailer, header.version)
        .map_err(OpenError::InvalidTrailer)?;
    Ok(ArchiveReader::new(header, meta, base).into_owned())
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
        let (offset, _) = self.0.index.file_location(record)?;
        let segment = self.0.segment(record).map_err(std::io::Error::other)?;
        Ok(Member {
            file: self.0.file.try_clone()?,
            offset,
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
    /// Where the member's data starts in the file.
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
