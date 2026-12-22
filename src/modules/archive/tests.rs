use std::io::Read;
use std::path::Path;

use box_format::{BoxFileWriter, BoxPath, Compression, CompressionConfig};
use divvun_fst::vfs::{File as _, Filesystem as _};

use super::{Archive, Members};

/// Writes at `path` a box archive of `members`, stored uncompressed.
pub(crate) async fn archive(path: &Path, members: &[(&str, &str)]) {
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

struct Refused {
    error: String,
    archive: String,
}

fn changed(Refused { error, archive }: Refused) -> Result<(), String> {
    let want = format!("the bundle archive `{archive}` changed while it was open");
    if error == want {
        Ok(())
    } else {
        Err(format!("the error was {error:?}, not {want:?}"))
    }
}

fn reads_the_first_model(seen: [Vec<u8>; 4]) -> Result<(), String> {
    let first = b"first model".to_vec();
    let want = [first.clone(), first.clone(), first[1..].to_vec(), first];
    if seen == want {
        Ok(())
    } else {
        Err(format!("read {seen:?}, not {want:?}"))
    }
}

// [spec:drt:req:bundle.archive.held/test]
#[tokio::test]
async fn models_stay_with_the_opened_archive() -> Result<(), String> {
    /// What each way a transducer loader reads a member gives.
    async fn step() -> [Vec<u8>; 4] {
        let dir = tempfile::tempdir().unwrap();
        let (opened, next) = opened_and_next(dir.path()).await;
        std::fs::rename(&next, opened.path()).unwrap();
        let mut member = Members(&opened).open_file("m.hfst").unwrap();
        let contents = member.contents().unwrap().to_vec();
        let mapped = unsafe { member.memory_map() }.unwrap().to_vec();
        let partial = unsafe { member.partial_memory_map(1, 100) }
            .unwrap()
            .to_vec();
        let mut read = Vec::new();
        member.read_to_end(&mut read).unwrap();
        [contents, mapped, partial, read]
    }
    reads_the_first_model(step().await)
}

#[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
fn kept_until_reopened([opened, renamed_over, reopened]: [String; 3]) -> Result<(), String> {
    if renamed_over != opened {
        Err(format!("{opened:?} became {renamed_over:?}"))
    } else if reopened == opened {
        Err(format!("the archive renamed over it is also {opened:?}"))
    } else {
        Ok(())
    }
}

// [spec:drt:req:bundle.archive.held/test]
#[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
#[tokio::test]
async fn identities_stay_with_the_opened_archive() -> Result<(), String> {
    async fn step() -> [String; 3] {
        let dir = tempfile::tempdir().unwrap();
        let (opened, next) = opened_and_next(dir.path()).await;
        let identity = opened.identity("m.hfst").unwrap();
        std::fs::rename(&next, opened.path()).unwrap();
        let reopened = Archive::open(opened.path()).unwrap();
        [
            identity,
            opened.identity("m.hfst").unwrap(),
            reopened.identity("m.hfst").unwrap(),
        ]
    }
    kept_until_reopened(step().await)
}

// [spec:drt:req:bundle.archive.changed/test]
#[tokio::test]
async fn a_rewrite_in_place_fails_opening_models() -> Result<(), String> {
    async fn step() -> Refused {
        let dir = tempfile::tempdir().unwrap();
        let (opened, next) = opened_and_next(dir.path()).await;
        std::fs::write(opened.path(), std::fs::read(&next).unwrap()).unwrap();
        let error = Members(&opened).open_file("m.hfst").unwrap_err();
        Refused {
            error: error.to_string(),
            archive: opened.path().display().to_string(),
        }
    }
    changed(step().await)
}

// [spec:drt:req:bundle.archive.changed/test]
#[cfg(any(feature = "mod-hfst", feature = "mod-cg3"))]
#[tokio::test]
async fn a_rewrite_in_place_fails_identities() -> Result<(), String> {
    async fn step() -> Refused {
        let dir = tempfile::tempdir().unwrap();
        let (opened, next) = opened_and_next(dir.path()).await;
        std::fs::write(opened.path(), std::fs::read(&next).unwrap()).unwrap();
        let error = opened.identity("m.hfst").unwrap_err();
        Refused {
            error: error.to_string(),
            archive: opened.path().display().to_string(),
        }
    }
    changed(step().await)
}

// [spec:drt:req:bundle.archive.embedded/test]
#[tokio::test]
async fn models_map_from_an_embedded_archive() -> Result<(), String> {
    async fn step() -> [Vec<u8>; 4] {
        let dir = tempfile::tempdir().unwrap();
        let inner = dir.path().join("inner.drb");
        let members = [("x", "something else first"), ("m.hfst", "first model")];
        archive(&inner, &members).await;
        let outer = dir.path().join("outer.box");
        let mut writer = BoxFileWriter::create_with_alignment(&outer, 16)
            .await
            .unwrap();
        for (name, bytes) in [
            ("before", b"something".to_vec()),
            ("inner.drb", std::fs::read(&inner).unwrap()),
            ("after", b"something".to_vec()),
        ] {
            writer
                .insert(
                    &CompressionConfig::new(Compression::Stored),
                    BoxPath::new(name).unwrap(),
                    &mut std::io::Cursor::new(bytes),
                    Default::default(),
                )
                .await
                .unwrap();
        }
        writer.finish().await.unwrap();

        let opened = Archive::open(&outer).unwrap().embedded("inner.drb");
        let mut member = Members(&opened.unwrap()).open_file("m.hfst").unwrap();
        let contents = member.contents().unwrap().to_vec();
        let mapped = unsafe { member.memory_map() }.unwrap().to_vec();
        let partial = unsafe { member.partial_memory_map(1, 100) }
            .unwrap()
            .to_vec();
        let mut read = Vec::new();
        member.read_to_end(&mut read).unwrap();
        [contents, mapped, partial, read]
    }
    reads_the_first_model(step().await)
}
