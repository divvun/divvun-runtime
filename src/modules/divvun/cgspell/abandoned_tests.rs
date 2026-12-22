//! Inputs of `divvun.cgspell` that nobody waits for any more, over a speller a
//! test holds in a search.

use std::sync::{Arc, mpsc};

use divvun_fst::speller::SpellerConfig;

use super::{Cgspell, LoadedSpeller, TagSymbols};
use crate::modules::CommandRunner as _;
use crate::modules::spell::shared_tests::{
    Input, SOON, Started, WHILE, cancel, held_speller, no_bundle,
};

/// The stream of `words`, each unknown.
fn unknown(words: &[&str]) -> String {
    (words.iter())
        .map(|word| format!("\"<{word}>\"\n\t\"{word}\" ?\n"))
        .collect()
}

/// `divvun.cgspell` over a held speller, what the speller starts to do, and
/// what lets it end something it does.
fn held() -> (Arc<Cgspell>, Started, mpsc::Sender<()>) {
    let (speller, started, release) = held_speller();
    let speller = LoadedSpeller {
        speller,
        tags: TagSymbols::new([]),
        lexicon_has_space: false,
    };
    let cgspell = Cgspell {
        _context: no_bundle(),
        speller: Arc::new(speller),
        config: SpellerConfig::default(),
        check_first: true,
    };
    (Arc::new(cgspell), started, release)
}

fn run(cgspell: &Arc<Cgspell>, words: &[&str]) -> Input {
    tokio::spawn(Arc::clone(cgspell).forward(unknown(words).into(), Arc::default()))
}

fn only_the_awaited_goes_on(seen: Vec<String>) -> Result<(), String> {
    let stream = unknown(&["three", "four"]);
    let want = [
        "checks heldone",
        "nothing",
        "searches one",
        "nothing",
        "searches three",
        "searches four",
        &format!("gives {stream:?}"),
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}, not {want:#?}"))
    }
}

// [spec:drt:req:divvun.cgspell.abandoned/test]
/// The runtime has one thread, which a search that held it would keep the
/// test itself from running on.
#[tokio::test]
async fn unawaited_inputs_search_for_no_more_words() -> Result<(), String> {
    /// What the speller starts for an input dropped as its first word is
    /// checked, for one dropped as its first is searched for, and for one that
    /// is waited for, and what that gives.
    async fn step() -> Vec<String> {
        let (cgspell, mut started, release) = held();
        let mut seen = Vec::new();
        for words in [["heldone", "heldtwo"], ["one", "two"]] {
            let input = run(&cgspell, &words);
            seen.push(started.within(SOON).await);
            cancel(input).await;
            release.send(()).unwrap();
            seen.push(started.within(WHILE).await);
        }
        let input = run(&cgspell, &["three", "four"]);
        for _ in 0..2 {
            seen.push(started.within(SOON).await);
            release.send(()).unwrap();
        }
        let given = input.await.unwrap().unwrap().0.remove(0);
        seen.push(format!("gives {:?}", given.try_into_string().unwrap()));
        seen
    }
    only_the_awaited_goes_on(step().await)
}
