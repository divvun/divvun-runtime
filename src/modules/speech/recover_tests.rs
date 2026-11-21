use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

/// Words spoken so far, as a synthesizer's state, and how many times one was
/// built.
fn words(builds: &Arc<AtomicUsize>) -> RebuildOnPanic<Vec<String>> {
    let builds = Arc::clone(builds);
    RebuildOnPanic::new(move || {
        builds.fetch_add(1, Ordering::SeqCst);
        Ok(Vec::new())
    })
    .unwrap()
}

/// Speaks `word` on a blocking task as `speak_sentence` does, panicking
/// after the state has taken it when `word` is `panic`.
async fn speak(words: &Arc<RebuildOnPanic<Vec<String>>>, word: &str) -> Result<Vec<String>, Error> {
    let words = Arc::clone(words);
    let word = word.to_string();
    crate::util::spawn_blocking_for("speech::tts", move || {
        let mut spoken = words.lock()?;
        spoken.push(word.clone());
        if word == "panic" {
            panic!("synthesis panicked");
        }
        Ok(spoken.clone())
    })
    .await?
}

// [spec:drt:req:speech.tts.recover/test]
#[tokio::test]
async fn a_panic_fails_only_its_own_input() {
    let builds = Arc::new(AtomicUsize::new(0));
    let state = Arc::new(words(&builds));

    assert_eq!(speak(&state, "viessu").await.unwrap(), ["viessu"]);
    let error = speak(&state, "panic").await.unwrap_err();
    assert!(error.to_string().contains("speech::tts"), "{error}");
    assert_eq!(speak(&state, "dállu").await.unwrap(), ["dállu"]);
    assert_eq!(speak(&state, "ja").await.unwrap(), ["dállu", "ja"]);
    assert_eq!(builds.load(Ordering::SeqCst), 2);
}

// [spec:drt:req:speech.tts.recover/test]
#[tokio::test]
async fn a_failed_rebuild_is_tried_again() {
    let builds = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&builds);
    let state = Arc::new(
        RebuildOnPanic::new(move || match counted.fetch_add(1, Ordering::SeqCst) {
            1 => Err(Error::msg("the models did not load")),
            _ => Ok(Vec::new()),
        })
        .unwrap(),
    );

    speak(&state, "panic").await.unwrap_err();
    let error = speak(&state, "viessu").await.unwrap_err();
    assert!(error.to_string().contains("did not load"), "{error}");
    assert_eq!(speak(&state, "dállu").await.unwrap(), ["dállu"]);
    assert_eq!(builds.load(Ordering::SeqCst), 3);
}
