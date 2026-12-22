//! Writes the archives in `bindings/fixtures` that the Java and Swift
//! bindings' tests load, from the unpacked bundles beside them:
//!
//! - `cg3.drb`, the bundle in `cg3/`, laid out as `divvun-runtime bundle`
//!   lays one out, the files in `assets/` at the root, with every metadata
//!   attribute that command sets;
//! - `proofing.pkt.box`, a package's box holding the bundle in `proofing/` at
//!   `share/divvun/proofing/se.drb`, stored uncompressed, with another file
//!   after it. This writes the bundle's speller too: a lexicon of the one word
//!   `viessu`, and an error model that may insert one `s`.
//!
//!     cargo run --example binding_fixtures

use std::path::{Path, PathBuf};

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_fst::transducer::{
    TransducerLoader, convert::ConvertFile, hfst::HfstTransducer, thfst::MmapThfstTransducer,
};
use divvun_runtime_test_fixtures as common;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

const METADATA: &[(&str, &str)] = &[
    ("drb.type", "grammar"),
    ("drb.name", "CG-3 fixture"),
    ("drb.version", "1.0.0"),
    ("drb.locales", "se,nb"),
];

/// Writes at `path` a box archive of `members`, each the file at its path,
/// with `attrs` as its metadata.
async fn archive(path: &Path, members: &[(&str, PathBuf)], attrs: &[(&str, &str)]) -> Result<()> {
    let _ = std::fs::remove_file(path);
    let mut writer = BoxFileWriter::create_with_alignment(path, 16).await?;
    for (name, file) in members {
        let name = BoxPath::new(name)?;
        if let Some(parent) = name.parent() {
            writer.mkdir_all(parent, Default::default())?;
        }
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                name,
                &mut std::io::Cursor::new(std::fs::read(file)?),
                Default::default(),
            )
            .await?;
    }
    for (key, value) in attrs {
        writer.set_file_attr(key, value.as_bytes().to_vec().into())?;
    }
    writer.finish().await?;
    println!("wrote {}", path.display());
    Ok(())
}

/// Writes `<name>.thfst` into `dir`, from the AT&T text `att`, and gives its
/// files as members of an archive.
fn thfst(dir: &Path, name: &str, att: &str) -> Result<Vec<(String, PathBuf)>> {
    let hfstol = dir.join(format!("{name}.hfstol"));
    common::hfstol(&hfstol, att);
    let transducer = HfstTransducer::from_path(&divvun_fst::vfs::Fs, &hfstol)?;
    MmapThfstTransducer::convert_file(&transducer, &hfstol)?;
    let model = hfstol.with_extension("thfst");
    Ok(["alphabet", "index", "transition"]
        .map(|file| (format!("{name}.thfst/{file}"), model.join(file)))
        .to_vec())
}

/// The members of the bundle's speller, written into `dir`.
fn speller(dir: &Path) -> Result<Vec<(String, PathBuf)>> {
    let mut lexicon = String::new();
    for (state, letter) in "viessu".chars().enumerate() {
        lexicon += &format!("{state}\t{}\t{letter}\t{letter}\t0\n", state + 1);
    }
    lexicon += "6\t0\n";
    let mut mutator = String::new();
    for state in [0, 1] {
        for letter in "vieus".chars() {
            mutator += &format!("{state}\t{state}\t{letter}\t{letter}\t0\n");
        }
        mutator += &format!("{state}\t0\n");
    }
    mutator += "0\t1\t@0@\ts\t1\n";
    let mut members = thfst(dir, "lexicon", &lexicon)?;
    members.extend(thfst(dir, "mutator", &mutator)?);
    Ok(members)
}

#[tokio::main]
async fn main() -> Result<()> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("bindings/fixtures");
    let grammar = fixtures.join("cg3/assets/grammar.cg3");
    let members = [
        ("pipeline.json", fixtures.join("cg3/pipeline.json")),
        ("grammar.cg3", grammar.clone()),
    ];
    archive(&fixtures.join("cg3.drb"), &members, METADATA).await?;

    let scratch = tempfile::tempdir()?;
    let bundle = scratch.path().join("se.drb");
    let speller = speller(scratch.path())?;
    let mut members = vec![
        ("pipeline.json", fixtures.join("proofing/pipeline.json")),
        ("grammar.cg3", grammar),
    ];
    members.extend(speller.iter().map(|(name, file)| (&**name, file.clone())));
    archive(&bundle, &members, &[]).await?;
    let members = [
        ("share/divvun/proofing/se.drb", bundle),
        ("share/doc/README.md", fixtures.join("README.md")),
    ];
    archive(&fixtures.join("proofing.pkt.box"), &members, &[]).await
}
