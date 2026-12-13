//! The lookup transducers the `divvun` and `speech` modules load, shared
//! process-wide, and lookup that keeps or splits off flag diacritics.

use std::path::Path;
use std::sync::Arc;

use hfst::hfst_flag_diacritics::FdOperation;
use hfst::hfst_input_stream::HfstInputStream;
use hfst::hfst_transducer::AnyTransducer;

use crate::modules::Context;
use crate::util::asset_cache::{AssetCache, cache_get_or_load, cache_peek};

// [spec:drt:req:hfst.lookup]
// [spec:drt:req:divvun.blanktag.model-errors]
// [spec:drt:req:speech.phon.models-errors]
/// Load an optimized-lookup transducer for morphological lookup. The loaded
/// machine is immutable and `Sync`: lookups take `&self` and keep their scratch
/// in a run state created per call, so one loaded transducer serves any number
/// of concurrent callers without a lock.
pub(crate) async fn load_lookup(
    context: &Context,
    path: impl AsRef<Path>,
) -> Result<Arc<AnyTransducer>, crate::modules::Error> {
    let label = path.as_ref().display().to_string();
    let identity = context.file_identity(&label)?;
    if let Some(shared) = cache_peek(&LOOKUP_CACHE, &identity) {
        tracing::debug!("lookup transducer shared from cache: {label}");
        return Ok(shared);
    }
    let mapped = context.memory_map_file(path).await?;
    cache_get_or_load(&LOOKUP_CACHE, identity, || {
        let bytes = mapped.as_slice().map_err(|e| {
            crate::modules::Error::msg(format!("failed to map transducer {label}: {e}"))
        })?;
        let mut input = std::io::Cursor::new(bytes);
        let mut stream = HfstInputStream::read_from(&mut input).map_err(|e| {
            crate::modules::Error::msg(format!("failed to open transducer {label}: {e}"))
        })?;
        let transducer = stream.read().map_err(|e| {
            crate::modules::Error::msg(format!("failed to read transducer {label}: {e}"))
        })?;
        match &transducer {
            AnyTransducer::OlW(_) | AnyTransducer::OlU(_) => {}
            _ => {
                return Err(crate::modules::Error::msg(format!(
                    "transducer {label} is not an optimized-lookup transducer"
                )));
            }
        }
        tracing::debug!("loaded lookup transducer: {label}");
        Ok(Arc::new(transducer))
    })
}

/// Process-wide cache of loaded lookup transducers, sibling of
/// [`CORE_CACHE`](super::CORE_CACHE) with the same key and lifetime rules.
static LOOKUP_CACHE: std::sync::LazyLock<AssetCache<AnyTransducer>> =
    std::sync::LazyLock::new(Default::default);

// [spec:drt:req:hfst.lookup]
/// Flag-diacritic-aware lookup. Returns one output string per result path,
/// keeping only the non-diacritic symbols (`is_diacritic == false`) or only the
/// flag-diacritic symbols (`is_diacritic == true`). Mirrors the old FFI
/// wrapper's `lookup_fd(input, -1, 10.0)` + `FdOperation::is_diacritic` filter.
pub(crate) fn lookup_tags(
    transducer: &AnyTransducer,
    input: &str,
    is_diacritic: bool,
) -> Vec<String> {
    let paths = match transducer {
        AnyTransducer::OlW(t) => t.lookup_fd_string(input, -1, 10.0),
        AnyTransducer::OlU(t) => t.lookup_fd_string(input, -1, 10.0),
        _ => return Vec::new(),
    };
    let Ok(paths) = paths else {
        return Vec::new();
    };
    paths
        .into_iter()
        .map(|path| {
            path.second
                .iter()
                .filter(|sym| FdOperation::is_diacritic(sym.as_str()) == is_diacritic)
                .map(|sym| sym.as_str())
                .collect::<String>()
        })
        .collect()
}
