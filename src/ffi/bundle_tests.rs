//! Loading bundles through the C ABI, reading their archives' metadata, and
//! asking their commands.

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};

use super::tests::{calling, loaded, reversing_bundle, run, slice, taken};
use super::*;

/// Writes at `path` a bundle archive of `files`, stored uncompressed as
/// `divvun-runtime bundle` stores them, with `attrs` as its metadata.
fn archive(path: &Path, files: &[(&str, &[u8])], attrs: &[(&str, &str)]) {
    let write = async {
        let mut writer = BoxFileWriter::create_with_alignment(path, 16)
            .await
            .unwrap();
        for (key, value) in attrs {
            writer
                .set_file_attr(key, value.as_bytes().to_vec().into())
                .unwrap();
        }
        for (name, bytes) in files {
            writer
                .insert(
                    &CompressionConfig::new(Compression::Stored),
                    BoxPath::new(name).unwrap(),
                    &mut std::io::Cursor::new(bytes.to_vec()),
                    Default::default(),
                )
                .await
                .unwrap();
        }
        writer.finish().await.unwrap();
    };
    tokio::runtime::Runtime::new().unwrap().block_on(write);
}

/// The message the C ABI gives for what loading the bundle at `path` with
/// `load` fails with.
fn load_error<F>(load: impl FnOnce(std::path::PathBuf) -> F, path: &Path) -> String
where
    F: std::future::Future<Output = std::result::Result<Bundle, crate::bundle::Error>>,
{
    let loaded = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(load(path.to_path_buf()));
    failure(loaded.err().expect("the bundle does not load")).to_string()
}

// [spec:drt:sem:ffi.bundle/test]
#[test]
fn bundles_load_from_archives_and_directories() {
    let dir = reversing_bundle();
    let pipeline = std::fs::read(dir.path().join("pipeline.json")).unwrap();
    let drb = dir.path().join("bundle.drb");
    archive(&drb, &[("pipeline.json", &pipeline)], &[]);

    let (bundle, error) =
        calling(|e, c| unsafe { DRT_Bundle_fromBundle(slice(drb.to_str().unwrap()), e, c) });
    assert!(!bundle.is_null(), "{error:?}");
    assert_eq!(run(bundle, "abc", "{}").as_deref(), Ok(&b"cba"[..]));
    unsafe { DRT_Bundle_drop(bundle) };
    for path in [dir.path().to_path_buf(), dir.path().join("pipeline.json")] {
        let bundle = loaded(&path);
        let output = run(bundle, "abc", "{}");
        assert_eq!(output.as_deref(), Ok(&b"cba"[..]), "{}", path.display());
        unsafe { DRT_Bundle_drop(bundle) };
    }

    let not_archive = dir.path().join("pipeline.json");
    let (bundle, error) = calling(|e, c| unsafe {
        DRT_Bundle_fromBundle(slice(not_archive.to_str().unwrap()), e, c)
    });
    assert!(bundle.is_null());
    let expected = load_error(
        |p| async move { Bundle::from_bundle(p).await },
        &not_archive,
    );
    assert_eq!(error.as_deref(), Some(expected.as_str()));
    let empty = tempfile::tempdir().unwrap();
    let nowhere = empty.path().join("pipeline.json");
    let (bundle, error) =
        calling(|e, c| unsafe { DRT_Bundle_fromPath(slice(nowhere.to_str().unwrap()), e, c) });
    assert!(bundle.is_null());
    let expected = load_error(|p| async move { Bundle::from_path(p).await }, &nowhere);
    assert_eq!(error.as_deref(), Some(expected.as_str()));
}

// [spec:drt:req:ffi.bundle.metadata/test]
#[test]
fn metadata_is_read_without_loading_the_pipeline() {
    let dir = tempfile::tempdir().unwrap();
    let drb = dir.path().join("bundle.drb");
    let attrs = [("drb.name", "sme"), ("drb.type", "grammar")];
    archive(&drb, &[("pipeline.json", b"not a pipeline")], &attrs);
    let path = drb.to_str().unwrap();

    let attr = |key: &str| {
        calling(|e, c| unsafe { DRT_Bundle_metadataAttr(slice(path), slice(key), e, c) })
    };
    assert_eq!(taken(attr("drb.name").0).as_deref(), Some(&b"sme"[..]));
    assert_eq!(
        taken(attr("drb.version").0),
        Some(vec![]),
        "absent, not failed"
    );
    let (keys, error) = calling(|e, c| unsafe { DRT_Bundle_metadataKeys(slice(path), e, c) });
    let keys: serde_json::Value =
        serde_json::from_slice(&taken(keys).unwrap_or_else(|| panic!("{error:?}"))).unwrap();
    let keys = keys.as_array().unwrap();
    for (key, _) in attrs {
        assert!(keys.contains(&serde_json::json!(key)), "{key} in {keys:?}");
    }

    let not_archive = dir.path().join("pipeline.json");
    std::fs::write(&not_archive, "{}").unwrap();
    let not_archive = not_archive.to_str().unwrap();
    let (attr, error) = calling(|e, c| unsafe {
        DRT_Bundle_metadataAttr(slice(not_archive), slice("drb.name"), e, c)
    });
    assert_eq!((taken(attr), error.is_some()), (None, true));
    let (keys, error) =
        calling(|e, c| unsafe { DRT_Bundle_metadataKeys(slice(not_archive), e, c) });
    assert_eq!((taken(keys), error.is_some()), (None, true));
}

/// The error titles the bundle `bundle` gives for `locales`, a JSON array,
/// or the error it fails with.
fn preferences(
    bundle: *const Bundle,
    locales: &str,
) -> std::result::Result<serde_json::Value, String> {
    let (output, error) =
        calling(|e, c| unsafe { DRT_Bundle_errorPreferences(bundle, slice(locales), e, c) });
    taken(output)
        .map(|bytes| serde_json::from_slice(&bytes).unwrap())
        .ok_or_else(|| error.unwrap())
}

// [spec:drt:req:ffi.bundle.commands/test]
#[test]
fn titles_come_in_the_first_locale_with_one() {
    let dir = tempfile::tempdir().unwrap();
    crate::modules::divvun::suggest::fixture_tests::write_suggest_bundle(dir.path());
    let bundle = loaded(dir.path());
    let errors: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(dir.path().join("assets/errors.json")).unwrap(),
    )
    .unwrap();
    let ids: Vec<&String> = errors.as_object().unwrap().keys().collect();

    let se = preferences(bundle, r#"["se", "en"]"#).unwrap();
    assert_eq!(se.as_object().unwrap().keys().collect::<Vec<_>>(), ids);
    assert_eq!(se["real-override"], "gáhkku iige vuostá");
    let nb = preferences(bundle, r#"["nb", "not a tag!"]"#).unwrap();
    assert_eq!(nb["real-override"], "cake instead of cheese", "from en");
    assert_eq!(
        nb["syn-dego-nom"], "dego nom",
        "from the one locale that has it"
    );
    for locales in [r#"{"se": 1}"#, "[1]", "se"] {
        let error = preferences(bundle, locales).unwrap_err();
        assert!(
            error.starts_with("the locales are not a JSON array of strings: "),
            "{locales}: {error}"
        );
    }

    let (locales, error) = calling(|e, c| unsafe { DRT_Bundle_messageLocales(bundle, e, c) });
    let locales = taken(locales).unwrap_or_else(|| panic!("{error:?}"));
    assert_eq!(locales, br#"["en","se"]"#);
    unsafe { DRT_Bundle_drop(bundle) };
}

// [spec:drt:req:ffi.bundle.commands/test]
#[test]
fn is_correct_asks_the_speller_alone() {
    let dir = tempfile::tempdir().unwrap();
    crate::modules::divvun::cgspell::is_correct_tests::write_speller_bundle(dir.path());
    let bundle = loaded(dir.path());
    let correct = |word: &str| {
        let (answer, error) =
            calling(|e, c| unsafe { DRT_Bundle_isCorrect(bundle, slice(word), e, c) });
        assert_eq!(error, None, "{word}");
        answer
    };
    assert_eq!(correct("viessu"), 1);
    assert_eq!(correct("viesu"), 0);
    assert_eq!(correct("viessu viessu"), 0, "not a multi-word entry");
    unsafe { DRT_Bundle_drop(bundle) };
}

// [spec:drt:req:ffi.bundle.commands/test]
#[test]
fn a_bundle_without_the_command_fails() {
    let dir = reversing_bundle();
    let bundle = loaded(dir.path());
    let no_suggest = Some("the bundle has no suggest command".to_string());
    assert_eq!(preferences(bundle, r#"["en"]"#).err(), no_suggest);
    let (locales, error) = calling(|e, c| unsafe { DRT_Bundle_messageLocales(bundle, e, c) });
    assert_eq!((taken(locales), error), (None, no_suggest));
    let (answer, error) =
        calling(|e, c| unsafe { DRT_Bundle_isCorrect(bundle, slice("viessu"), e, c) });
    let no_cgspell = Some("the bundle has no cgspell command".to_string());
    assert_eq!((answer, error), (0, no_cgspell));
    unsafe { DRT_Bundle_drop(bundle) };
}
