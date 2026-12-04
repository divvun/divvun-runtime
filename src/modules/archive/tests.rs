use std::io::Read;
use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_fst::vfs::{File as _, Filesystem as _};

use super::{Archive, Members};

/// Writes at `path` a box archive of `members`, stored uncompressed.
async fn archive(path: &Path, members: &[(&str, &str)]) {
    let mut writer = BoxFileWriter::create_with_alignment(path, 16)
        .await
        .unwrap();
    for (name, text) in members {
        writer
            .insert(
                &CompressionConfig::new(Compression::Stored),
                BoxPath::new(name).unwrap(),
                &mut std::io::Cursor::new(text.as_bytes().to_vec()),
                Default::default(),
            )
            .await
            .unwrap();
    }
    writer.finish().await.unwrap();
}

/// What each way a transducer loader reads the member at `path` gives.
fn loaded(archive: &Archive, path: &str) -> [Vec<u8>; 4] {
    let mut member = Members(archive).open_file(path).unwrap();
    let contents = member.contents().unwrap().to_vec();
    let mapped = unsafe { member.memory_map() }.unwrap().to_vec();
    let partial = unsafe { member.partial_memory_map(1, 100) }
        .unwrap()
        .to_vec();
    let mut read = Vec::new();
    member.read_to_end(&mut read).unwrap();
    [contents, mapped, partial, read]
}

// [spec:drt:req:bundle.archive.held/test]
#[tokio::test]
async fn models_and_identities_stay_with_the_opened_archive() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bundle.drb");
    archive(&path, &[("m.hfst", "first model")]).await;
    let opened = Archive::open(&path).unwrap();
    let identity = opened.identity("m.hfst").unwrap();

    let next = dir.path().join("next.drb");
    archive(
        &next,
        &[("x", "something else first"), ("m.hfst", "second")],
    )
    .await;
    std::fs::rename(&next, &path).unwrap();

    let first = b"first model".to_vec();
    assert_eq!(
        loaded(&opened, "m.hfst"),
        [first.clone(), first.clone(), first[1..].to_vec(), first]
    );
    assert_eq!(opened.identity("m.hfst").unwrap(), identity);
    let reopened = Archive::open(&path).unwrap();
    assert_ne!(reopened.identity("m.hfst").unwrap(), identity);
}

// [spec:drt:req:bundle.archive.changed/test]
#[tokio::test]
async fn a_rewrite_in_place_fails_models_and_identities() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("bundle.drb");
    archive(&path, &[("m.hfst", "first model")]).await;
    let opened = Archive::open(&path).unwrap();

    let next = dir.path().join("next.drb");
    archive(
        &next,
        &[("x", "something else first"), ("m.hfst", "second")],
    )
    .await;
    std::fs::write(&path, std::fs::read(&next).unwrap()).unwrap();

    let changed = format!(
        "the bundle archive `{}` changed while it was open",
        opened.path().display()
    );
    assert_eq!(opened.identity("m.hfst").unwrap_err().to_string(), changed);
    let error = Members(&opened).open_file("m.hfst").unwrap_err();
    assert_eq!(error.to_string(), changed);
}
