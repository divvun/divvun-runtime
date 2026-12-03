//! What a grammar's `INCLUDE`s read: its bundle's own assets, through the
//! bundle's [`Context`], whatever kind of bundle it is.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};

use ::cg3::embed::{IncludeResolver, Included, UnreadableInclude};
use ::cg3::grammar::GrammarCore;

use crate::modules::{Context, DataRef, Error};
use crate::util::asset_path::{Lexical, unrooted};

// [spec:drt:req:cg3.vislcg3.include+1]
/// Reads the files a grammar's `INCLUDE`s name from its bundle's assets.
///
/// A name is found relative to the directory of the grammar that includes
/// it, and the file it gives is named by its asset path, which its own
/// includes are then found relative to. A name that is absolute, starts with
/// `~` or `@`, or reaches further out of the assets than the grammar that
/// includes it is refused, before anything is read.
pub(crate) struct AssetIncludes {
    context: Arc<Context>,
    read: Read,
}

/// The asset path of each file a grammar's includes read, with its
/// [`Context::file_identity`] from just before it was read.
type Read = Arc<Mutex<Vec<(String, String)>>>;

impl AssetIncludes {
    pub(crate) fn new(context: Arc<Context>) -> AssetIncludes {
        AssetIncludes {
            context,
            read: Read::default(),
        }
    }

    // [spec:drt:req:cg3.vislcg3.cache]
    /// The grammar loaded as `load` loads it, reading its includes through
    /// these, kept with what they read so that [`Loaded::current`] can tell
    /// when that has changed.
    pub(crate) fn load(
        self,
        load: impl FnOnce(AssetIncludes) -> Result<Arc<GrammarCore>, Error>,
    ) -> Result<Arc<Loaded>, Error> {
        let read = Arc::clone(&self.read);
        let core = load(self)?;
        let read = std::mem::take(&mut *read.lock().unwrap_or_else(PoisonError::into_inner));
        Ok(Arc::new(Loaded { core, read }))
    }
}

// [spec:drt:req:cg3.vislcg3.cache]
/// A loaded grammar, with each file its includes read and that file's
/// identity when it was read.
pub(crate) struct Loaded {
    pub(crate) core: Arc<GrammarCore>,
    read: Vec<(String, String)>,
}

impl Loaded {
    // [spec:drt:req:cg3.vislcg3.cache]
    /// Whether every file the grammar's includes read is as it was then, as
    /// far as `context` can tell by each file's identity. One that cannot be
    /// found any more has changed.
    pub(crate) fn current(&self, context: &Context) -> bool {
        self.read.iter().all(|(path, identity)| {
            context
                .file_identity(path)
                .is_ok_and(|now| now == *identity)
        })
    }
}

impl IncludeResolver for AssetIncludes {
    fn read(&self, name: &str, includer: &str) -> Result<Included, UnreadableInclude> {
        let path = resolve(name, includer).map_err(|why| UnreadableInclude {
            path: name.to_string(),
            source: io::Error::new(io::ErrorKind::PermissionDenied, why),
        })?;
        // The identity is taken before the read, so that a file changed in
        // between reads as changed the next time rather than never.
        let read = self
            .context
            .file_identity(&path)
            .and_then(|identity| Ok((identity, read_asset(&self.context, &path)?)));
        match read {
            Ok((identity, bytes)) => {
                self.read
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push((path.clone(), identity));
                Ok(Included { name: path, bytes })
            }
            Err(error) => Err(UnreadableInclude {
                path,
                source: io::Error::other(error.to_string()),
            }),
        }
    }

    /// Names given out by [`root_name`] and [`read`](Self::read) are already
    /// normalised, so two spellings of one asset are one name.
    fn identity(&self, name: &str) -> Option<PathBuf> {
        Some(PathBuf::from(name))
    }
}

// [spec:drt:req:cg3.vislcg3.include+1]
/// The name a grammar at the asset path `path` is parsed under, which its
/// includes are found relative to: `path` normalised as [`resolve`] normalises
/// what it gives. A dev pipeline's `@` path keeps its `@`.
pub(crate) fn root_name(path: &str) -> String {
    match path.strip_prefix('@') {
        Some(dev) => format!("@{}", Lexical::of(dev)),
        None => Lexical::of(path).to_string(),
    }
}

// [spec:drt:req:cg3.vislcg3.include+1]
/// The asset path an `INCLUDE` of `name` in the grammar called `includer`
/// names: `name` joined to the includer's directory, normalised. Fails, saying
/// why, for a name that could reach anything but the assets.
fn resolve(name: &str, includer: &str) -> Result<String, &'static str> {
    if name.starts_with('@') {
        return Err("a dev pipeline's path, which no include may name");
    }
    unrooted(name)?;

    let (dev, includer) = match includer.strip_prefix('@') {
        Some(includer) => ("@", includer),
        None => ("", includer),
    };
    let dir = includer.rfind('/').map_or("", |end| &includer[..=end]);
    let joined = format!("{dir}{name}");
    let resolved = Lexical::of(&joined);
    if resolved.ups > Lexical::of(dir).ups {
        return Err("outside the bundle's assets");
    }
    Ok(format!("{dev}{resolved}"))
}

// [spec:drt:req:cg3.vislcg3.include+1]
/// The bytes of the asset at `path`, read where it lies, as
/// [`Context::memory_map_file`] finds it: from a bundle in memory, from a
/// bundle archive, or under a bundle directory's `assets`. Only a dev
/// pipeline's `@` path is read anywhere else.
fn read_asset(context: &Context, path: &str) -> Result<Vec<u8>, Error> {
    let resolved = context.resolve_path(path)?;
    match &context.data {
        DataRef::Memory(bundle) => Ok(bundle.read(&resolved)?.to_vec()),
        #[cfg(feature = "fs")]
        DataRef::BoxFile(bf) if !path.starts_with('@') => {
            let shown = resolved.display().to_string();
            let record = box_format::BoxPath::new(&resolved)
                .map_err(Error::wrap)
                .and_then(|at| bf.find(&at).map_err(Error::wrap))
                .map_err(|e| e.at_file(&shown))?
                .as_file()
                .ok_or_else(|| Error::msg("Not a file").at_file(&shown))?;
            let mapped = bf
                .memory_map(record)
                .map_err(|e| Error::wrap(e).at_file(&shown))?;
            Ok(crate::modules::AssetBytes::Mapped(mapped)
                .as_slice()?
                .to_vec())
        }
        #[cfg(feature = "fs")]
        _ => std::fs::read(&resolved)
            .map_err(|e| Error::wrap(e).at_file(resolved.display().to_string())),
    }
}
