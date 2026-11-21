#![allow(non_snake_case)]

use std::sync::Arc;

use cffi::{FromForeign, ToForeign, marshal};
use futures_util::StreamExt;

use crate::{ast::PipelineHandle, bundle::Bundle, modules::PipelineValue};

// [spec:drt:req:ffi.memory]
type U8VecMarshaler = cffi::VecMarshaler<u8>;
// [spec:drt:def:ffi.abi.handles]
type BundleArcMarshaler = cffi::ArcMarshaler<Bundle>;
type BundleArcRefMarshaler = cffi::ArcRefMarshaler<Bundle>;
type PipelineHandleBoxMarshaler = cffi::BoxMarshaler<PipelineHandle>;
type PipelineHandleBoxMutRefMarshaler = cffi::BoxMutRefMarshaler<PipelineHandle>;

// [spec:drt:req:ffi.errors]
/// `cffi::BoolMarshaler` has no fallible form. This one reports an error
/// through the callback and returns false.
struct BoolResultMarshaler;

impl cffi::ReturnType for BoolResultMarshaler {
    type Foreign = u8;
    type ForeignTraitObject = ();

    fn foreign_default() -> u8 {
        0
    }
}

impl ToForeign<Result<bool, Box<dyn std::error::Error>>, u8> for BoolResultMarshaler {
    type Error = Box<dyn std::error::Error>;

    fn to_foreign(local: Result<bool, Box<dyn std::error::Error>>) -> Result<u8, Self::Error> {
        local.map(u8::from)
    }
}

#[derive(Debug, thiserror::Error)]
#[error("{0}")]
pub struct CaughtPanic(String);

thread_local! {
    static RT: tokio::runtime::Runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed building the Runtime");
}

#[marshal(return_marshaler = cffi::ArcMarshaler::<Bundle>)]
pub fn DRT_Bundle_fromBundle(
    #[marshal(cffi::StrMarshaler)] bundle_path: &str,
) -> Result<Arc<Bundle>, Box<dyn std::error::Error>> {
    let bundle_path = bundle_path.to_string();
    RT.with(|rt| {
        rt.block_on(async move {
            Bundle::from_bundle(&bundle_path)
                .await
                .map(Arc::new)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
        })
    })
}

/// Force every C-ABI export into the final binary. Nothing in the CLI calls
/// these, so without a live reference the linker never extracts their object
/// file from the rlib and the `-exported_symbol` flags in cli/build.rs come
/// up undefined. The CLI calls this once at startup; it costs nothing.
pub fn link_keep() {
    std::hint::black_box(DRT_Bundle_fromBundle as usize);
    std::hint::black_box(DRT_Bundle_drop as usize);
    std::hint::black_box(DRT_Bundle_fromPath as usize);
    std::hint::black_box(DRT_Bundle_create as usize);
    std::hint::black_box(DRT_PipelineHandle_drop as usize);
    std::hint::black_box(DRT_Vec_drop as usize);
    std::hint::black_box(DRT_PipelineHandle_forward as usize);
    std::hint::black_box(DRT_PipelineHandle_cancel as usize);
    std::hint::black_box(DRT_Bundle_runPipeline as usize);
    std::hint::black_box(DRT_Bundle_metadataAttr as usize);
    std::hint::black_box(DRT_Bundle_metadataKeys as usize);
    std::hint::black_box(DRT_Bundle_errorPreferences as usize);
    std::hint::black_box(DRT_Bundle_messageLocales as usize);
    std::hint::black_box(DRT_Bundle_isCorrect as usize);
}

#[marshal]
pub fn DRT_Bundle_drop(#[marshal(cffi::ArcMarshaler::<Bundle>)] bundle: Arc<Bundle>) {
    drop(bundle);
}

#[marshal(return_marshaler = BundleArcMarshaler)]
pub fn DRT_Bundle_fromPath(
    #[marshal(cffi::StrMarshaler)] path: &str,
) -> Result<Arc<Bundle>, Box<dyn std::error::Error>> {
    let path = path.to_string();
    RT.with(|rt| {
        rt.block_on(async move {
            Bundle::from_path(&path)
                .await
                .map(Arc::new)
                .map_err(|e| Box::new(e) as Box<dyn std::error::Error>)
        })
    })
}

// [spec:drt:sem:ffi.pipeline]
// [spec:drt:req:ffi.abi.strings]
#[marshal(return_marshaler = PipelineHandleBoxMarshaler)]
pub fn DRT_Bundle_create(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] config: Option<&str>,
) -> Result<Box<PipelineHandle>, Box<dyn std::error::Error>> {
    let config = serde_json::from_str::<serde_json::Value>(config.unwrap_or("{}"))?;

    Ok(RT
        .with(|rt| rt.block_on(async move { bundle.create(config).await }))
        .map(Box::new)?)
}

#[marshal]
pub fn DRT_PipelineHandle_drop(#[marshal(PipelineHandleBoxMarshaler)] handle: Box<PipelineHandle>) {
    drop(handle);
}

#[marshal]
pub fn DRT_PipelineHandle_cancel(
    #[marshal(PipelineHandleBoxMutRefMarshaler)] pipe: &mut PipelineHandle,
) {
    RT.with(|rt| rt.block_on(pipe.cancel()));
}

#[marshal]
pub fn DRT_Vec_drop(#[marshal(U8VecMarshaler)] vec: Vec<u8>) {
    drop(vec);
}

#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_PipelineHandle_forward(
    #[marshal(PipelineHandleBoxMutRefMarshaler)] pipe: &mut PipelineHandle,
    #[marshal(cffi::StrMarshaler)] input: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let s = input.to_string();

    Ok(RT.with(|rt| {
        rt.block_on(async move {
            let mut stream = pipe.forward(PipelineValue::String(s)).await;

            while let Some(Ok(input)) = stream.next().await {
                match input {
                    PipelineValue::Bytes(items) => return Ok(items),
                    PipelineValue::String(s) => return Ok(s.into_bytes()),
                    PipelineValue::Json(v) => {
                        return Ok(serde_json::to_vec(&v).map_err(|e| {
                            crate::bundle::Error::Io(std::io::Error::new(
                                std::io::ErrorKind::Other,
                                e.to_string(),
                            ))
                        })?);
                    }
                    PipelineValue::Audio(audio) => {
                        return Ok(audio.to_wav_bytes().map_err(crate::bundle::Error::Io)?);
                    }
                }
            }

            Err(crate::bundle::Error::Io(std::io::Error::new(
                std::io::ErrorKind::Other,
                "Pipeline produced no output",
            )))
        })
    })?)
}

#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_runPipeline(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] string: &str,
    #[marshal(cffi::StrMarshaler)] config: Option<&str>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let s = string.to_string();
    let config = serde_json::from_str::<serde_json::Value>(config.unwrap_or("{}"))?;

    Ok(RT.with(|rt| {
        rt.block_on(async move {
            let pipe = bundle.create(config).await?;
            let mut stream = pipe.forward(PipelineValue::String(s)).await;

            while let Some(Ok(input)) = stream.next().await {
                match input {
                    PipelineValue::Bytes(items) => return Ok(items),
                    PipelineValue::String(s) => return Ok(s.into_bytes()),
                    PipelineValue::Json(v) => {
                        return Ok(serde_json::to_vec(&v).map_err(|e| {
                            crate::bundle::Error::Io(std::io::Error::new(
                                std::io::ErrorKind::Other,
                                e.to_string(),
                            ))
                        })?);
                    }
                    PipelineValue::Audio(audio) => {
                        return Ok(audio.to_wav_bytes().map_err(crate::bundle::Error::Io)?);
                    }
                }
            }

            Err(crate::bundle::Error::Io(std::io::Error::new(
                std::io::ErrorKind::Other,
                "Pipeline produced no output",
            )))
        })
    })?)
}

// [spec:drt:req:ffi.bundle.metadata]
/// Takes a path, not a bundle handle: reads the box trailer only, so callers can
/// scan every installed bundle without loading gigabyte-sized pipelines. Empty
/// slice if the key is absent.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_metadataAttr(
    #[marshal(cffi::StrMarshaler)] bundle_path: &str,
    #[marshal(cffi::StrMarshaler)] key: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let bundle_path = bundle_path.to_string();
    let key = key.to_string();
    RT.with(|rt| {
        rt.block_on(async move {
            let box_file = box_format::BoxFileReader::open(&bundle_path).await?;
            Ok(box_file
                .metadata()
                .file_attr(&key)
                .map(<[u8]>::to_vec)
                .unwrap_or_default())
        })
    })
}

/// JSON array of every attribute key present.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_metadataKeys(
    #[marshal(cffi::StrMarshaler)] bundle_path: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let bundle_path = bundle_path.to_string();
    RT.with(|rt| {
        rt.block_on(async move {
            let box_file = box_format::BoxFileReader::open(&bundle_path).await?;
            let keys = box_file.metadata().attr_keys();
            Ok(serde_json::to_vec(&keys)?)
        })
    })
}

// [spec:drt:req:ffi.bundle.commands]
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_errorPreferences(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] locales_json: &str,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let locales: Vec<String> = serde_json::from_str(locales_json)?;
    let locale_refs: Vec<&str> = locales.iter().map(|s| s.as_str()).collect();
    let Some((_, suggest)) = bundle.command::<crate::modules::divvun::Suggest>(None) else {
        return Err("Suggest command not found in bundle".into());
    };
    let prefs = suggest.error_preferences(&locale_refs);
    Ok(serde_json::to_vec(&prefs)?)
}

/// JSON array of the locale codes the bundle's grammar checker has messages
/// for, sorted.
#[marshal(return_marshaler = U8VecMarshaler)]
pub fn DRT_Bundle_messageLocales(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let Some((_, suggest)) = bundle.command::<crate::modules::divvun::Suggest>(None) else {
        return Err("Suggest command not found in bundle".into());
    };
    Ok(serde_json::to_vec(&suggest.message_locales())?)
}

// [spec:drt:req:ffi.bundle.commands]
/// Whether the bundle's speller accepts `word` as a single entry, asked of the
/// cgspell acceptor directly rather than by running the pipeline. A string
/// with a space in it is accepted only as a multi-word entry.
#[marshal(return_marshaler = BoolResultMarshaler)]
pub fn DRT_Bundle_isCorrect(
    #[marshal(BundleArcRefMarshaler)] bundle: Arc<Bundle>,
    #[marshal(cffi::StrMarshaler)] word: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let Some((_, cgspell)) = bundle.command::<crate::modules::divvun::Cgspell>(None) else {
        return Err("Cgspell command not found in bundle".into());
    };
    Ok(cgspell.is_correct(word))
}
