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

fn shared_by_contexts(
    [
        archive_stamp,
        opened,
        opened_again,
        bundle_id,
        in_memory,
        in_memory_again,
        other_bundle,
    ]: [String; 7],
) -> Result<(), String> {
    let in_archive = format!("box:{archive_stamp}:m.bin");
    let in_bundle = format!("mem:{bundle_id}:m.bin");
    if opened != in_archive || opened_again != in_archive {
        Err(format!(
            "the archive's contexts gave {opened:?} and {opened_again:?}, not {in_archive:?}"
        ))
    } else if in_memory != in_bundle || in_memory_again != in_bundle {
        Err(format!(
            "the bundle's contexts gave {in_memory:?} and {in_memory_again:?}, not {in_bundle:?}"
        ))
    } else if other_bundle == in_bundle {
        Err(format!("another bundle's context also gave {in_bundle:?}"))
    } else {
        Ok(())
    }
}

// [spec:drt:sem:bundle.assets.identity+2/test]
#[tokio::test]
async fn contexts_over_one_archive_share_identities() -> Result<(), String> {
    async fn step() -> [String; 7] {
        let dir = tempfile::tempdir().unwrap();
        let drb = dir.path().canonicalize().unwrap().join("b.drb");
        archive(&drb).await;
        let open = || context(DataRef::BoxFile(Box::new(Archive::open(&drb).unwrap())));
        let bytes = std::fs::read(&drb).unwrap();
        let memory = Arc::new(MemoryBundle::new(bytes.clone()).unwrap());
        let in_memory = || context(DataRef::Memory(Arc::clone(&memory)));
        let other = context(DataRef::Memory(Arc::new(MemoryBundle::new(bytes).unwrap())));
        [
            stamp(&drb),
            open().file_identity("m.bin").unwrap(),
            open().file_identity("m.bin").unwrap(),
            memory.id.to_string(),
            in_memory().file_identity("m.bin").unwrap(),
            in_memory().file_identity("m.bin").unwrap(),
            other.file_identity("m.bin").unwrap(),
        ]
    }
    shared_by_contexts(step().await)
}

// [spec:drt:sem:bundle.assets.identity+2/test]
#[test]
fn host_files_are_known_by_length_and_mtime() -> Result<(), String> {
    fn step() -> [String; 4] {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        std::fs::create_dir(root.join("assets")).unwrap();
        let model = root.join("assets/m.bin");
        std::fs::write(&model, b"model").unwrap();
        let directory = || context(DataRef::Path(root.clone()));
        let model_stamp = stamp(&model);
        let first = directory().file_identity("m.bin").unwrap();
        let again = directory().file_identity("m.bin").unwrap();
        std::fs::write(&model, b"a longer model").unwrap();
        let rewritten = directory().file_identity("m.bin").unwrap();
        [model_stamp, first, again, rewritten]
    }
    fn assert([model_stamp, first, again, rewritten]: [String; 4]) -> Result<(), String> {
        let want = format!("fs:{model_stamp}");
        if first != want || again != want {
            Err(format!(
                "the contexts gave {first:?} and {again:?}, not {want:?}"
            ))
        } else if rewritten == want {
            Err(format!("the rewritten file is also {want:?}"))
        } else {
            Ok(())
        }
    }
    assert(step())
}
