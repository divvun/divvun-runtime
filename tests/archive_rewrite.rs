#![cfg(feature = "fs")]

//! A bundle archive replaced while a bundle has it open: renamed over, it
//! goes on being read as it was opened; rewritten in place, every read
//! fails.

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_runtime::bundle::Bundle;

/// A pipeline that reverses its input.
const PIPELINE: &str = r##"{
    "entry": { "value_type": "string" },
    "output": { "ref": "rev" },
    "commands": {
        "rev": { "module": "example", "command": "reverse", "input": { "ref": "#/entry" }, "returns": "string" }
    }
}"##;

/// Writes at `path` a bundle archive of [`PIPELINE`] and `members`,
/// each stored as `compression` gives.
async fn archive(path: &Path, members: &[(&str, &str, Compression)]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    let pipeline = ("pipeline.json", PIPELINE.into(), Compression::Stored);
    let members = members
        .iter()
        .map(|(name, text, compression)| (*name, text.as_bytes().to_vec(), *compression));
    for (name, bytes, compression) in std::iter::once(pipeline).chain(members) {
        writer
            .insert(
                &CompressionConfig::new(compression),
                BoxPath::new(name).unwrap(),
                &mut std::io::Cursor::new(bytes),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
}

/// What the bundle gives for the asset at `path`, read whole and mapped.
async fn read(bundle: &Bundle, path: &str) -> (String, String) {
    let context = bundle.context();
    let whole = context.load_file(path).await.unwrap();
    let mapped = context.memory_map_file(path).await.unwrap();
    let mapped = mapped.as_slice().unwrap().to_vec();
    (
        String::from_utf8(whole).unwrap(),
        String::from_utf8(mapped).unwrap(),
    )
}

/// What a bundle that opened the archive read, after another was renamed
/// over it: `a.txt` and `z.txt` as [`read`] gives them, `b.txt` as
/// `load_file_optional` reads it, and the names `*.txt` globs; then what a
/// bundle loaded after the rename reads of `a.txt`. Each is as `Debug`.
fn reads_the_archive_it_opened(reads: Vec<String>) -> Result<(), String> {
    let want = [
        format!("{:?}", ("first a", "first a")),
        format!("{:?}", ("first z, compressed", "first z, compressed")),
        format!("{:?}", None::<Vec<u8>>),
        format!("{:?}", ["a.txt", "z.txt"]),
        format!("{:?}", ("second a", "second a")),
    ];
    if reads == want {
        Ok(())
    } else {
        Err(format!("read {reads:?}, not {want:?}"))
    }
}

/// What the bundle read of `a.txt` before the archive was rewritten, as
/// `Debug`; then each read after it, as the asset, the error, with the
/// archive's path given as `<archive>`, and its help, or `read` for a read
/// that did not fail.
fn every_read_fails(reads: Vec<String>) -> Result<(), String> {
    let changed = "the bundle archive `<archive>` changed while it was open";
    let mut want = vec![format!("{:?}", ("first a", "first a"))];
    for asset in ["a.txt", "a.txt", "b.txt", "a.txt", "*.txt"] {
        let help = Some(format!("at {asset}"));
        want.push(format!("{asset}: {changed}, {help:?}"));
    }
    if reads == want {
        Ok(())
    } else {
        Err(format!("read {reads:?}, not {want:?}"))
    }
}

// [spec:drt:req:bundle.archive.held/test]
#[tokio::test]
async fn an_archive_renamed_over_leaves_bundles_reading_theirs() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bundle.drb");
        archive(
            &path,
            &[
                ("a.txt", "first a", Compression::Stored),
                ("z.txt", "first z, compressed", Compression::Zstd),
            ],
        )
        .await;
        let first = Bundle::from_bundle(&path).await.unwrap();

        let next = dir.path().join("next.drb");
        archive(
            &next,
            &[
                (
                    "b.txt",
                    "second b, which moves a along",
                    Compression::Stored,
                ),
                ("a.txt", "second a", Compression::Stored),
                ("z.txt", "second z", Compression::Stored),
            ],
        )
        .await;
        std::fs::rename(&next, &path).unwrap();

        let a = read(&first, "a.txt").await;
        let z = read(&first, "z.txt").await;
        let context = first.context();
        let b = context.load_file_optional("b.txt").await.unwrap();
        let globbed = context.load_files_glob("*.txt").await.unwrap();
        let names: Vec<_> = globbed.iter().map(|(p, _)| p.to_str().unwrap()).collect();

        let second = Bundle::from_bundle(&path).await.unwrap();
        let second_a = read(&second, "a.txt").await;
        vec![
            format!("{a:?}"),
            format!("{z:?}"),
            format!("{b:?}"),
            format!("{names:?}"),
            format!("{second_a:?}"),
        ]
    }
    reads_the_archive_it_opened(step().await)
}

// [spec:drt:req:bundle.archive.changed/test]
#[tokio::test]
async fn an_archive_rewritten_in_place_fails_every_read() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bundle.drb");
        archive(&path, &[("a.txt", "first a", Compression::Stored)]).await;
        let bundle = Bundle::from_bundle(&path).await.unwrap();
        let before = read(&bundle, "a.txt").await;

        let next = dir.path().join("next.drb");
        archive(
            &next,
            &[
                (
                    "b.txt",
                    "second b, which moves a along",
                    Compression::Stored,
                ),
                ("a.txt", "second a", Compression::Stored),
            ],
        )
        .await;
        std::fs::write(&path, std::fs::read(&next).unwrap()).unwrap();

        let archive = std::fs::canonicalize(&path).unwrap();
        let archive = archive.display().to_string();
        let context = bundle.context();
        let errors = [
            ("a.txt", context.load_file("a.txt").await.err()),
            ("a.txt", context.load_file_optional("a.txt").await.err()),
            ("b.txt", context.load_file_optional("b.txt").await.err()),
            ("a.txt", context.memory_map_file("a.txt").await.err()),
            ("*.txt", context.load_files_glob("*.txt").await.err()),
        ];
        let mut reads = vec![format!("{before:?}")];
        for (asset, error) in errors {
            reads.push(match error {
                Some(error) => {
                    let message = error.to_string().replace(&archive, "<archive>");
                    let help = miette::Diagnostic::help(&error).map(|help| help.to_string());
                    format!("{asset}: {message}, {help:?}")
                }
                None => format!("{asset}: read"),
            });
        }
        reads
    }
    every_read_fails(step().await)
}
