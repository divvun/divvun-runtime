//! A bundle archive stored in another box archive, as a package's box holds
//! one, read in place.

#![cfg(all(feature = "fs", feature = "mod-cg3"))]

use std::path::{Path, PathBuf};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::{
    bundle::Bundle,
    modules::{AssetBytes, PipelineValue},
};
use futures_util::StreamExt;
use serde_json::json;

const GRAMMAR: &str = "DELIMITERS = \"<.>\" ;\nLIST N = N ;\nSELECT N ;\n";
const INPUT: &str = "\"<viessu>\"\n\t\"viessu\" N\n\t\"viessu\" V\n";
const MEMBER: &str = "share/divvun/proofing/se.drb";

async fn archive(path: &Path, compression: Compression, members: &[(&str, &[u8])]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    for (name, bytes) in members {
        let name = BoxPath::new(name).unwrap();
        if let Some(parent) = name.parent() {
            writer.mkdir_all(parent, Default::default()).unwrap();
        }
        writer
            .insert(
                &CompressionConfig::new(compression),
                name,
                &mut std::io::Cursor::new(bytes.to_vec()),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
}

/// A bundle archive whose default pipeline names a grammar that is not
/// there, and whose pipeline `noun` runs `grammar.cg3`.
async fn drb(dir: &Path) -> Vec<u8> {
    let vislcg3 = |grammar: &str| {
        json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "cg" },
            "commands": { "cg": {
                "module": "cg3",
                "command": "vislcg3",
                "args": { "model_path": { "type": "path", "value": grammar } },
                "input": { "ref": "#/entry" },
                "returns": "string"
            } }
        })
    };
    let pipelines = json!({ "broken": vislcg3("absent.cg3"), "noun": vislcg3("grammar.cg3") });
    let pipeline = json!({ "version": 1, "default": "broken", "pipelines": pipelines });
    let path = dir.join("se.drb");
    let pipeline = pipeline.to_string();
    let members = [
        ("pipeline.json", pipeline.as_bytes()),
        ("grammar.cg3", GRAMMAR.as_bytes()),
    ];
    archive(&path, Compression::Stored, &members).await;
    std::fs::read(&path).unwrap()
}

/// A package's box in `dir`, holding `drb` at [`MEMBER`] between two other
/// files, so that it neither starts nor ends where the box does.
async fn package(dir: &Path, compression: Compression, drb: &[u8]) -> PathBuf {
    let path = dir.join("package.pkt.box");
    let members = [
        ("README", &b"before the bundle"[..]),
        (MEMBER, drb),
        ("share/after", &[0xff; 4096]),
    ];
    archive(&path, compression, &members).await;
    path
}

/// The error of a load that fails: its message, and its help.
fn error(loaded: Result<Bundle, divvun_runtime::bundle::Error>) -> String {
    match loaded {
        Ok(_) => "it loaded".to_string(),
        Err(e) => {
            let help = miette::Diagnostic::help(&e).map(|h| h.to_string());
            format!("{e} {}", help.unwrap_or_default())
        }
    }
}

/// What `noun` gave for [`INPUT`], the error the default pipeline fails with,
/// and whether the grammar is a map of the box.
struct Embedded {
    gave: String,
    default: String,
    mapped: bool,
}

async fn embedded(path: &Path) -> Embedded {
    let bundle = Bundle::from_embedded_bundle(path, MEMBER, Some("noun"))
        .await
        .expect("the embedded bundle loads");
    let handle = bundle.create(json!({})).await.unwrap();
    let mut stream = handle.forward(PipelineValue::String(INPUT.into())).await;
    let gave = stream.next().await.unwrap().unwrap().to_string();
    let grammar = bundle.context().memory_map_file("grammar.cg3").await;
    let grammar = grammar.unwrap();
    Embedded {
        gave,
        default: error(Bundle::from_embedded_bundle(path, MEMBER, None).await),
        mapped: matches!(grammar, AssetBytes::Mapped(_))
            && *grammar.as_slice().unwrap() == *GRAMMAR.as_bytes(),
    }
}

fn runs_its_named_pipeline(
    Embedded {
        gave,
        default,
        mapped,
    }: Embedded,
) -> Result<(), String> {
    if !gave.contains("\"viessu\" N") || gave.contains("\"viessu\" V") {
        return Err(format!("the pipeline gave {gave}"));
    }
    if !default.contains("absent.cg3") {
        return Err(format!("the default pipeline: {default}"));
    }
    if !mapped {
        return Err("the grammar is not a map of the box".into());
    }
    Ok(())
}

// [spec:drt:req:bundle.archive.embedded/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_bundle_runs_from_inside_a_packages_box() -> Result<(), String> {
    async fn step() -> Embedded {
        let dir = tempfile::tempdir().unwrap();
        let drb = drb(dir.path()).await;
        embedded(&package(dir.path(), Compression::Stored, &drb).await).await
    }
    runs_its_named_pipeline(step().await)
}

// [spec:drt:req:bundle.archive.embedded/test]
/// An archive's trailer may end at its index of paths, leaving out the index
/// of blocks that every current writer adds after it. In such an archive,
/// whatever follows it in the box must not be read as that index.
#[tokio::test(flavor = "multi_thread")]
async fn an_embedded_index_ends_where_the_bundle_does() -> Result<(), String> {
    async fn step() -> Embedded {
        let dir = tempfile::tempdir().unwrap();
        let mut drb = drb(dir.path()).await;
        let no_blocks = drb.split_off(drb.len() - 8);
        assert_eq!(no_blocks, [0; 8], "the archive's empty index of blocks");
        embedded(&package(dir.path(), Compression::Stored, &drb).await).await
    }
    runs_its_named_pipeline(step().await)
}

// [spec:drt:req:bundle.archive.embedded/test]
#[tokio::test(flavor = "multi_thread")]
async fn no_other_member_loads_as_a_bundle() -> Result<(), String> {
    async fn step() -> Vec<[String; 2]> {
        let dir = tempfile::tempdir().unwrap();
        let drb = drb(dir.path()).await;
        let mut errors = Vec::new();
        let stored = package(dir.path(), Compression::Stored, &drb).await;
        for (member, says) in [
            (
                "share/divvun/proofing/fi.drb",
                "there is no such file in it",
            ),
            ("../se.drb", "outside the bundle's assets"),
            ("README", ""),
            ("share", "Not a file"),
        ] {
            let loaded = Bundle::from_embedded_bundle(&stored, member, None).await;
            errors.push([format!("{says}|at {member}"), error(loaded)]);
        }
        let elsewhere = tempfile::tempdir().unwrap();
        let compressed = package(elsewhere.path(), Compression::Zstd, &drb).await;
        let loaded = Bundle::from_embedded_bundle(&compressed, MEMBER, None).await;
        errors.push([format!("it is compressed|at {MEMBER}"), error(loaded)]);
        errors
    }
    fn assert(errors: Vec<[String; 2]>) -> Result<(), String> {
        for [wants, error] in errors {
            if !wants.split('|').all(|want| error.contains(want)) {
                return Err(format!("{error:?} does not say {wants:?}"));
            }
        }
        Ok(())
    }
    assert(step().await)
}
