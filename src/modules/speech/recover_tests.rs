use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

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

/// What `speak` gives for each of `words`, each list of words spoken or
/// error as `error: <message>`.
async fn spoken(state: &Arc<RebuildOnPanic<Vec<String>>>, words: &[&str]) -> Vec<String> {
    let mut seen = Vec::new();
    for word in words {
        seen.push(match speak(state, word).await {
            Ok(spoken) => format!("{spoken:?}"),
            Err(error) => format!("error: {error}"),
        });
    }
    seen
}

fn fails_only_the_panicking_input(seen: Vec<String>) -> Result<(), String> {
    match seen.as_slice() {
        [first, failed, after, next, builds]
            if first == r#"["viessu"]"#
                && failed.starts_with("error: ")
                && failed.contains("speech::tts")
                && after == r#"["dállu"]"#
                && next == r#"["dállu", "ja"]"#
                && builds == "2 builds" =>
        {
            Ok(())
        }
        _ => Err(format!("saw {seen:#?}")),
    }
}

// [spec:drt:req:speech.tts.recover/test]
#[tokio::test]
async fn a_panic_fails_only_its_own_input() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let builds = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&builds);
        let state = RebuildOnPanic::new(move || {
            counted.fetch_add(1, Ordering::SeqCst);
            Ok(Vec::new())
        })
        .unwrap();
        let mut seen = spoken(&Arc::new(state), &["viessu", "panic", "dállu", "ja"]).await;
        seen.push(format!("{} builds", builds.load(Ordering::SeqCst)));
        seen
    }
    fails_only_the_panicking_input(step().await)
}

fn tries_the_rebuild_again(seen: Vec<String>) -> Result<(), String> {
    match seen.as_slice() {
        [panicked, failed, after, builds]
            if panicked.starts_with("error: ")
                && failed.starts_with("error: ")
                && failed.contains("did not load")
                && after == r#"["dállu"]"#
                && builds == "3 builds" =>
        {
            Ok(())
        }
        _ => Err(format!("saw {seen:#?}")),
    }
}

// [spec:drt:req:speech.tts.recover/test]
#[tokio::test]
async fn a_failed_rebuild_is_tried_again() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let builds = Arc::new(AtomicUsize::new(0));
        let counted = Arc::clone(&builds);
        let state = RebuildOnPanic::new(move || match counted.fetch_add(1, Ordering::SeqCst) {
            1 => Err(Error::msg("the models did not load")),
            _ => Ok(Vec::new()),
        })
        .unwrap();
        let mut seen = spoken(&Arc::new(state), &["panic", "viessu", "dállu"]).await;
        seen.push(format!("{} builds", builds.load(Ordering::SeqCst)));
        seen
    }
    tries_the_rebuild_again(step().await)
}
