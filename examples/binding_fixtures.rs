//! Writes `bindings/fixtures/cg3.drb`, the bundle archive the Java and Swift
//! bindings' tests load, from the unpacked bundle beside it in
//! `bindings/fixtures/cg3`. It is laid out as `divvun-runtime bundle` lays
//! one out, the files in `assets/` at the root, with every metadata
//! attribute that command sets.
//!
//!     cargo run --example binding_fixtures

use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};

const METADATA: &[(&str, &str)] = &[
    ("drb.type", "grammar"),
    ("drb.name", "CG-3 fixture"),
    ("drb.version", "1.0.0"),
    ("drb.locales", "se,nb"),
];

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("bindings/fixtures");
    let source = fixtures.join("cg3");
    let archive = fixtures.join("cg3.drb");

    let _ = std::fs::remove_file(&archive);
    let mut writer = BoxFileWriter::create_with_alignment(&archive, 16).await?;
    for (name, file) in [
        ("pipeline.json", source.join("pipeline.json")),
        ("grammar.cg3", source.join("assets/grammar.cg3")),
    ] {
        let bytes = std::fs::read(file)?;
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new(name)?,
                &mut std::io::Cursor::new(bytes),
                Default::default(),
            )
            .await?;
    }
    for (key, value) in METADATA {
        writer.set_file_attr(key, value.as_bytes().to_vec().into())?;
    }
    writer.finish().await?;

    println!("wrote {}", archive.display());
    Ok(())
}
