//! Loading bundles through the C ABI, reading their archives' metadata, and
//! asking their commands.

use std::path::Path;
use std::result::Result;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};

use serde_json::json;

use super::abi_tests::text;
use super::tests::{Called, calling, loaded, reversing_bundle, run, slice, taken};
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
    F: std::future::Future<Output = Result<Bundle, crate::bundle::Error>>,
{
    let loaded = tokio::runtime::Runtime::new()
        .unwrap()
        .block_on(load(path.to_path_buf()));
    failure(loaded.err().expect("the bundle does not load")).to_string()
}

// [spec:drt:sem:ffi.bundle/test]
#[test]
fn bundles_load_from_archives_and_directories() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = reversing_bundle();
        let pipeline = std::fs::read(dir.path().join("pipeline.json")).unwrap();
        let drb = dir.path().join("bundle.drb");
        archive(&drb, &[("pipeline.json", &pipeline)], &[]);

        let archived =
            calling(|e, c| unsafe { DRT_Bundle_fromBundle(slice(drb.to_str().unwrap()), e, c) });
        assert!(!archived.returned.is_null(), "{:?}", archived.error);
        let from_archive = text(run(archived.returned, "abc", "{}"));
        unsafe { DRT_Bundle_drop(archived.returned) };
        let unpacked: Vec<_> = [dir.path().to_path_buf(), dir.path().join("pipeline.json")]
            .iter()
            .map(|path| {
                let bundle = loaded(path);
                let output = text(run(bundle, "abc", "{}"));
                unsafe { DRT_Bundle_drop(bundle) };
                output
            })
            .collect();

        let not_archive = dir.path().join("pipeline.json");
        let refused = calling(|e, c| unsafe {
            DRT_Bundle_fromBundle(slice(not_archive.to_str().unwrap()), e, c)
        });
        let refused_natively = load_error(
            |p| async move { Bundle::from_bundle(p).await },
            &not_archive,
        );
        let empty = tempfile::tempdir().unwrap();
        let nowhere = empty.path().join("pipeline.json");
        let missing =
            calling(|e, c| unsafe { DRT_Bundle_fromPath(slice(nowhere.to_str().unwrap()), e, c) });
        let missing_natively = load_error(|p| async move { Bundle::from_path(p).await }, &nowhere);
        json!({
            "archive": from_archive,
            "unpacked": unpacked,
            "not an archive": [refused.returned.is_null(), refused.error, refused_natively],
            "nowhere": [missing.returned.is_null(), missing.error, missing_natively],
        })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        let cba = json!({ "Ok": "cba" });
        if seen["archive"] != cba || seen["unpacked"] != json!([cba, cba]) {
            return Err(format!("a bundle did not run: {seen:#}"));
        }
        // Each failed load returned null, with the message the loader gives.
        for failed in [&seen["not an archive"], &seen["nowhere"]] {
            if failed[0] != true || failed[1] != failed[2] {
                return Err(format!("{failed}"));
            }
        }
        Ok(())
    }
    assert(step())
}

/// What a bundle that [`DRT_Bundle_fromArchive`] loads gives for `abc`, or
/// the error it fails with.
fn from_archive(
    path: &Path,
    member: Option<&str>,
    pipeline: Option<&str>,
) -> Result<String, String> {
    let named = |name: Option<&str>| {
        name.map_or(
            cffi::Slice {
                data: std::ptr::null_mut(),
                len: 0,
            },
            slice,
        )
    };
    let path = slice(path.to_str().unwrap());
    let Called { returned, error } = calling(|e, c| unsafe {
        DRT_Bundle_fromArchive(path, named(member), named(pipeline), e, c)
    });
    if returned.is_null() {
        return Err(error.unwrap());
    }
    let output = text(run(returned, "abc", "{}"));
    unsafe { DRT_Bundle_drop(returned) };
    output
}

// [spec:drt:req:ffi.bundle.archive/test]
// [spec:drt:req:ffi.abi.strings+1/test]
#[test]
fn archives_load_one_pipeline_and_no_other() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = tempfile::tempdir().unwrap();
        let example = |command: &str| {
            json!({
                "entry": { "value_type": "string" },
                "output": { "ref": "c" },
                "commands": { "c": {
                    "module": "example",
                    "command": command,
                    "input": { "ref": "#/entry" },
                    "returns": "string"
                } }
            })
        };
        let write = |name: &str, default: &str| {
            // `absent` cannot be loaded: no build has its command.
            let pipelines = json!({
                "absent": example("absent"),
                "reverse": example("reverse"),
                "upper": example("upper"),
            });
            let bundle = json!({ "version": 1, "default": default, "pipelines": pipelines });
            let path = dir.path().join(name);
            archive(
                &path,
                &[("pipeline.json", bundle.to_string().as_bytes())],
                &[],
            );
            path
        };
        let large = write("large.drb", "absent");
        let small = write("small.drb", "reverse");
        let packed = dir.path().join("package.pkt.box");
        let bytes = [
            std::fs::read(&large).unwrap(),
            std::fs::read(&small).unwrap(),
        ];
        let members = [("large.drb", &bytes[0][..]), ("small.drb", &bytes[1][..])];
        archive(&packed, &members, &[]);

        json!({
            "named": [
                from_archive(&large, None, Some("reverse")),
                from_archive(&large, None, Some("upper")),
                from_archive(&packed, Some("large.drb"), Some("upper")),
            ],
            "default": [
                from_archive(&small, None, None),
                from_archive(&packed, Some("small.drb"), None),
            ],
            "refused": [
                from_archive(&large, None, None),
                from_archive(&packed, Some("large.drb"), None),
                from_archive(&packed, Some("large.drb"), Some("lower")),
                from_archive(&packed, Some("medium.drb"), None),
            ],
        })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        let ok = |output: &str| json!({ "Ok": output });
        if seen["named"] != json!([ok("cba"), ok("ABC"), ok("ABC")]) {
            return Err(format!("named: {}", seen["named"]));
        }
        if seen["default"] != json!([ok("cba"), ok("cba")]) {
            return Err(format!("default: {}", seen["default"]));
        }
        let says = [
            "command absent not found",
            "command absent not found",
            "Pipeline 'lower' not found",
            "there is no such file in it) (at medium.drb)",
        ];
        for (at, says) in says.into_iter().enumerate() {
            let refused = &seen["refused"][at]["Err"];
            if !refused.as_str().is_some_and(|e| e.contains(says)) {
                return Err(format!("{refused} does not say {says:?}"));
            }
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.cursor-context/test]
#[test]
fn a_cursors_word_comes_with_its_neighbours() -> Result<(), String> {
    fn step() -> Vec<serde_json::Value> {
        [
            ("Mun lean oahppan bo", "azu leat. Buorre!"),
            ("Mun lean ", ""),
            ("", ""),
            ("bures, ", "ustit"),
        ]
        .into_iter()
        .map(|(before, after)| {
            let Called { returned, error } =
                calling(|e, c| unsafe { DRT_cursorContext(slice(before), slice(after), e, c) });
            assert!(error.is_none(), "{error:?}");
            let words = taken(returned).expect("an object, however few words there are");
            let words: serde_json::Value = serde_json::from_slice(&words).unwrap();
            json!([
                words["second_before"],
                words["first_before"],
                words["current"],
                words["first_after"],
                words["second_after"],
            ])
        })
        .collect()
    }
    fn assert(seen: Vec<serde_json::Value>) -> Result<(), String> {
        let expected = [
            json!(["lean", "oahppan", "boazu", "leat", "Buorre"]),
            json!(["Mun", "lean", "", null, null]),
            json!([null, null, "", null, null]),
            json!([null, "bures", "ustit", null, null]),
        ];
        if seen == expected {
            Ok(())
        } else {
            Err(format!("{seen:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:ffi.bundle.metadata/test]
#[test]
fn metadata_is_read_without_loading_the_pipeline() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = tempfile::tempdir().unwrap();
        let drb = dir.path().join("bundle.drb");
        let attrs = [("drb.name", "sme"), ("drb.type", "grammar")];
        archive(&drb, &[("pipeline.json", b"not a pipeline")], &attrs);
        let not_archive = dir.path().join("pipeline.json");
        std::fs::write(&not_archive, "{}").unwrap();

        let attr = |path: &Path, key: &str| {
            let path = path.to_str().unwrap();
            let Called { returned, error } =
                calling(|e, c| unsafe { DRT_Bundle_metadataAttr(slice(path), slice(key), e, c) });
            let value = taken(returned).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
            json!([value, error])
        };
        let keys = |path: &Path| {
            let path = path.to_str().unwrap();
            let Called { returned, error } =
                calling(|e, c| unsafe { DRT_Bundle_metadataKeys(slice(path), e, c) });
            let keys = taken(returned)
                .map(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).unwrap());
            json!([keys, error])
        };
        json!({
            "drb.name": attr(&drb, "drb.name"),
            "drb.version": attr(&drb, "drb.version"),
            "keys": keys(&drb),
            "not an archive": [attr(&not_archive, "drb.name"), keys(&not_archive)],
        })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        if seen["drb.name"][0] != "sme" {
            return Err(format!("drb.name: {}", seen["drb.name"]));
        }
        if seen["drb.version"][0] != "" {
            return Err(format!("absent, not failed: {}", seen["drb.version"]));
        }
        let keys = seen["keys"][0].as_array().map_or(&[][..], Vec::as_slice);
        for key in ["drb.name", "drb.type"] {
            if !keys.contains(&json!(key)) {
                return Err(format!("{key} is not in {keys:?}"));
            }
        }
        for failed in seen["not an archive"]
            .as_array()
            .map_or(&[][..], Vec::as_slice)
        {
            if !failed[0].is_null() || !failed[1].is_string() {
                return Err(format!("not an archive, yet {failed}"));
            }
        }
        Ok(())
    }
    assert(step())
}

/// The error titles the bundle `bundle` gives for `locales`, a JSON array,
/// or the error it fails with.
fn preferences(bundle: *const Bundle, locales: &str) -> Result<serde_json::Value, String> {
    let Called { returned, error } =
        calling(|e, c| unsafe { DRT_Bundle_errorPreferences(bundle, slice(locales), e, c) });
    taken(returned)
        .map(|bytes| serde_json::from_slice(&bytes).unwrap())
        .ok_or_else(|| error.unwrap())
}

// [spec:drt:req:ffi.bundle.commands/test]
#[test]
fn titles_come_in_the_first_locale_with_one() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = tempfile::tempdir().unwrap();
        crate::modules::divvun::suggest::fixture_tests::write_suggest_bundle(dir.path());
        let bundle = loaded(dir.path());
        let errors: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(dir.path().join("assets/errors.json")).unwrap(),
        )
        .unwrap();
        let ids: Vec<&String> = errors.as_object().unwrap().keys().collect();

        let refused: Vec<_> = [r#"{"se": 1}"#, "[1]", "se"]
            .into_iter()
            .map(|locales| preferences(bundle, locales))
            .collect();
        let Called { returned, error } =
            calling(|e, c| unsafe { DRT_Bundle_messageLocales(bundle, e, c) });
        let locales = taken(returned).map(|bytes| String::from_utf8_lossy(&bytes).into_owned());
        let seen = json!({
            "ids": ids,
            "se": preferences(bundle, r#"["se", "en"]"#),
            "nb": preferences(bundle, r#"["nb", "not a tag!"]"#),
            "refused": refused,
            "messageLocales": [locales, error],
        });
        unsafe { DRT_Bundle_drop(bundle) };
        seen
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        let se = &seen["se"]["Ok"];
        let titled: Vec<&String> = se
            .as_object()
            .map(|o| o.keys().collect())
            .unwrap_or_default();
        if json!(titled) != seen["ids"] {
            return Err(format!("not every error has a title: {se}"));
        }
        if se["real-override"] != "gáhkku iige vuostá" {
            return Err(format!("se: {se}"));
        }
        let nb = &seen["nb"]["Ok"];
        // Neither locale given has titles: real-override falls back to en,
        // and syn-dego-nom to the one locale that titles it.
        if nb["real-override"] != "cake instead of cheese" || nb["syn-dego-nom"] != "dego nom" {
            return Err(format!("nb: {nb}"));
        }
        let not_locales = "the locales are not a JSON array of strings: ";
        for refused in seen["refused"].as_array().map_or(&[][..], Vec::as_slice) {
            if !refused["Err"]
                .as_str()
                .is_some_and(|e| e.starts_with(not_locales))
            {
                return Err(format!("{refused}"));
            }
        }
        if seen["messageLocales"][0] != r#"["en","se"]"# {
            return Err(format!("messageLocales: {}", seen["messageLocales"]));
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.bundle.commands/test]
#[test]
fn is_correct_asks_the_speller_alone() -> Result<(), String> {
    fn step() -> Vec<Called<u8>> {
        let dir = tempfile::tempdir().unwrap();
        crate::modules::divvun::cgspell::is_correct_tests::write_speller_bundle(dir.path());
        let bundle = loaded(dir.path());
        let answers = ["viessu", "viesu", "viessu viessu"]
            .into_iter()
            .map(|word| calling(|e, c| unsafe { DRT_Bundle_isCorrect(bundle, slice(word), e, c) }))
            .collect();
        unsafe { DRT_Bundle_drop(bundle) };
        answers
    }
    fn assert(answers: Vec<Called<u8>>) -> Result<(), String> {
        // The last is not a multi-word entry.
        let expected = [("viessu", 1), ("viesu", 0), ("viessu viessu", 0)];
        if answers.len() != expected.len() {
            return Err(format!("{} answers", answers.len()));
        }
        for (Called { returned, error }, (word, answer)) in answers.into_iter().zip(expected) {
            if (returned, &error) != (answer, &None) {
                return Err(format!("{word}: {returned}, {error:?}"));
            }
        }
        Ok(())
    }
    assert(step())
}

// [spec:drt:req:ffi.bundle.commands/test]
#[test]
fn a_bundle_without_the_command_fails() -> Result<(), String> {
    fn step() -> serde_json::Value {
        let dir = reversing_bundle();
        let bundle = loaded(dir.path());
        let preferred = preferences(bundle, r#"["en"]"#);
        let locales = calling(|e, c| unsafe { DRT_Bundle_messageLocales(bundle, e, c) });
        let correct =
            calling(|e, c| unsafe { DRT_Bundle_isCorrect(bundle, slice("viessu"), e, c) });
        unsafe { DRT_Bundle_drop(bundle) };
        json!({
            "errorPreferences": preferred,
            "messageLocales": [taken(locales.returned), locales.error],
            "isCorrect": [correct.returned, correct.error],
        })
    }
    fn assert(seen: serde_json::Value) -> Result<(), String> {
        let no_suggest = "the bundle has no suggest command";
        let expected = json!({
            "errorPreferences": { "Err": no_suggest },
            "messageLocales": [null, no_suggest],
            "isCorrect": [0, "the bundle has no cgspell command"],
        });
        if seen == expected {
            Ok(())
        } else {
            Err(format!("{seen:#}"))
        }
    }
    assert(step())
}
