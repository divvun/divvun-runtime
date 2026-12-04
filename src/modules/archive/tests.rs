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

/// An archive at `bundle.drb` in `dir`, opened while it held "first model"
/// at `m.hfst`, and the path of another whose `m.hfst` lies elsewhere.
async fn opened_and_next(dir: &Path) -> (Archive, std::path::PathBuf) {
    let path = dir.join("bundle.drb");
    archive(&path, &[("m.hfst", "first model")]).await;
    let opened = Archive::open(&path).unwrap();
    let next = dir.join("next.drb");
    archive(
        &next,
        &[("x", "something else first"), ("m.hfst", "second")],
    )
    .await;
    (opened, next)
}

/// What an archive's error says when it has changed since it was opened.
fn changed(archive: &Archive) -> String {
    format!(
        "the bundle archive `{}` changed while it was open",
        archive.path().display()
    )
}

// [spec:drt:req:bundle.archive.held/test]
#[tokio::test]
async fn models_stay_with_the_opened_archive() {
    let dir = tempfile::tempdir().unwrap();
    let (opened, next) = opened_and_next(dir.path()).await;
    std::fs::rename(&next, opened.path()).unwrap();

    let first = b"first model".to_vec();
    assert_eq!(
        loaded(&opened, "m.hfst"),
        [first.clone(), first.clone(), first[1..].to_vec(), first]
    );
}

// [spec:drt:req:bundle.archive.held/test]
#[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
#[tokio::test]
async fn identities_stay_with_the_opened_archive() {
    let dir = tempfile::tempdir().unwrap();
    let (opened, next) = opened_and_next(dir.path()).await;
    let identity = opened.identity("m.hfst").unwrap();
    std::fs::rename(&next, opened.path()).unwrap();

    assert_eq!(opened.identity("m.hfst").unwrap(), identity);
    let reopened = Archive::open(opened.path()).unwrap();
    assert_ne!(reopened.identity("m.hfst").unwrap(), identity);
}

// [spec:drt:req:bundle.archive.changed/test]
#[tokio::test]
async fn a_rewrite_in_place_fails_opening_models() {
    let dir = tempfile::tempdir().unwrap();
    let (opened, next) = opened_and_next(dir.path()).await;
    std::fs::write(opened.path(), std::fs::read(&next).unwrap()).unwrap();

    let error = Members(&opened).open_file("m.hfst").unwrap_err();
    assert_eq!(error.to_string(), changed(&opened));
}

// [spec:drt:req:bundle.archive.changed/test]
#[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
#[tokio::test]
async fn a_rewrite_in_place_fails_identities() {
    let dir = tempfile::tempdir().unwrap();
    let (opened, next) = opened_and_next(dir.path()).await;
    std::fs::write(opened.path(), std::fs::read(&next).unwrap()).unwrap();

    let error = opened.identity("m.hfst").unwrap_err();
    assert_eq!(error.to_string(), changed(&opened));
}
