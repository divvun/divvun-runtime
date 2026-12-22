//! What memory a loaded `hfst.tokenize` takes beside its archive.

#![cfg(all(feature = "fs", feature = "mod-hfst"))]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fmt::Write as _;
use std::sync::Arc;
use std::sync::atomic::{AtomicIsize, Ordering};

use divvun_runtime::bundle::Bundle;
use divvun_runtime::modules::{Context, hfst::Tokenize};
use divvun_runtime_test_fixtures as common;
use serde_json::json;

/// The system's allocator, counting the bytes that are allocated.
struct Counting;

static ALLOCATED: AtomicIsize = AtomicIsize::new(0);

// SAFETY: every call is the system allocator's, given what this was given.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        ALLOCATED.fetch_add(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        ALLOCATED.fetch_sub(layout.size() as isize, Ordering::Relaxed);
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

/// A tokenizer script with 3,000 words of ten letters.
fn many_words() -> String {
    let mut script = "Define TOP [ [ {a}".to_string();
    let mut state = 1_u32;
    for _ in 0..3000 {
        script += " | {";
        for _ in 0..10 {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
            script.push(char::from(b'a' + (state >> 16) as u8 % 26));
        }
        script += "}";
    }
    let _ = writeln!(script, " ] 0:%+N ] ;");
    script
}

/// The bytes a tokenizer allocates while it is built from `context`'s
/// `tok.pmhfst` and does not free.
async fn taken(context: &Arc<Context>) -> isize {
    let args = json!({ "model_path": { "type": "path", "value": "tok.pmhfst" } });
    let args = serde_json::from_value(args).unwrap();
    let before = ALLOCATED.load(Ordering::Relaxed);
    let tokenizer = Tokenize::new(Arc::clone(context), args).await.unwrap();
    let taken = ALLOCATED.load(Ordering::Relaxed) - before;
    drop(tokenizer);
    taken
}

/// An archive's length, and what its tokenizer took when it was read from a
/// file and from a bundle in memory.
fn far_less_than_its_archive([archive, file, memory]: [isize; 3]) -> Result<(), String> {
    if file < archive / 4 && memory < archive / 4 {
        Ok(())
    } else {
        Err(format!(
            "took {file} and {memory} bytes for an archive of {archive}"
        ))
    }
}

// [spec:drt:req:hfst.tokenize.model+2/test]
#[tokio::test]
async fn a_tokenizer_reads_its_tables_in_place() -> Result<(), String> {
    async fn step() -> [isize; 3] {
        let write =
            |assets: &std::path::Path| common::tokenizer(&assets.join("tok.pmhfst"), &many_words());
        let loaded = common::load_with_assets("string", "example.reverse", json!({}), write).await;
        let (dir, bundle) = loaded;
        let archive = std::fs::read(dir.path().join("assets/tok.pmhfst")).unwrap();
        let file = taken(bundle.unwrap().context()).await;
        let pipeline = common::pipeline_json("example.reverse", json!({}));
        let files = [
            ("pipeline.json", &pipeline[..]),
            ("tok.pmhfst", &archive[..]),
        ];
        let bundle = Bundle::from_bytes(common::drb(&files).await).await.unwrap();
        [archive.len() as isize, file, taken(bundle.context()).await]
    }
    far_less_than_its_archive(step().await)
}
