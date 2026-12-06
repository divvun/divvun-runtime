//! The identity an asset has in every context over its bundle, which the
//! asset caches key loaded models by.

use std::path::Path;
use std::sync::Arc;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};

use super::{Context, DataRef, MemoryBundle, archive::Archive};

fn context(data: DataRef) -> Context {
    Context {
        data,
        dev: false,
        base_path: None,
    }
}

/// A `.drb` at `path` holding `m.bin`.
async fn archive(path: &Path) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    writer
        .insert(
            &CompressionConfig::new(Compression::Stored),
            BoxPath::new("m.bin").unwrap(),
            &mut std::io::Cursor::new(b"model".to_vec()),
            Default::default(),
        )
        .await
        .unwrap();
    writer.finish().await.unwrap();
}

/// `<path>:<length>:<mtime>` of the file at `path`, as the identities give it.
fn stamp(path: &Path) -> String {
    let meta = std::fs::metadata(path).unwrap();
    let mtime = meta.modified().unwrap();
    let nanos = mtime.duration_since(std::time::UNIX_EPOCH).unwrap();
    format!("{}:{}:{}", path.display(), meta.len(), nanos.as_nanos())
}

// [spec:drt:sem:bundle.assets.identity+1/test]
#[tokio::test]
async fn contexts_over_one_archive_share_identities() {
    let dir = tempfile::tempdir().unwrap();
    let drb = dir.path().canonicalize().unwrap().join("b.drb");
    archive(&drb).await;

    let open = || context(DataRef::BoxFile(Box::new(Archive::open(&drb).unwrap())));
    let identity = open().file_identity("m.bin").unwrap();
    assert_eq!(identity, format!("box:{}:m.bin", stamp(&drb)));
    assert_eq!(open().file_identity("m.bin").unwrap(), identity);

    let bytes = std::fs::read(&drb).unwrap();
    let memory = Arc::new(MemoryBundle::new(bytes.clone()).unwrap());
    let in_memory = || context(DataRef::Memory(Arc::clone(&memory)));
    let identity = in_memory().file_identity("m.bin").unwrap();
    assert_eq!(identity, format!("mem:{}:m.bin", memory.id));
    assert_eq!(in_memory().file_identity("m.bin").unwrap(), identity);
    let other = context(DataRef::Memory(Arc::new(MemoryBundle::new(bytes).unwrap())));
    assert_ne!(other.file_identity("m.bin").unwrap(), identity);
}

// [spec:drt:sem:bundle.assets.identity+1/test]
#[test]
fn host_files_are_known_by_length_and_mtime() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap();
    std::fs::create_dir(root.join("assets")).unwrap();
    let model = root.join("assets/m.bin");
    std::fs::write(&model, b"model").unwrap();

    let directory = || context(DataRef::Path(root.clone()));
    let identity = directory().file_identity("m.bin").unwrap();
    assert_eq!(identity, format!("fs:{}", stamp(&model)));
    assert_eq!(directory().file_identity("m.bin").unwrap(), identity);

    std::fs::write(&model, b"a longer model").unwrap();
    assert_ne!(directory().file_identity("m.bin").unwrap(), identity);
}
