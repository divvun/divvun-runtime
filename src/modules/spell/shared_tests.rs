//! Inputs of the handles over one speller, which a test holds in a check or
//! in a search.

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use divvun_fst::speller::{Speller, SpellerConfig, suggestion::Suggestion};
use serde_json::json;

use super::{Run, Suggest};
use crate::modules::{CommandRunner as _, Context, DataRef, Error, PipelineValues};

/// A speller that accepts no word, and says when it starts to check a word
/// that starts with `held`, or to search for the suggestions of any. It ends
/// each of those once it is told to.
struct Held {
    working: Mutex<mpsc::Sender<String>>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl Held {
    fn work(&self, what: &str, word: &str) {
        // An error on either is a test that has ended.
        let _ = self.working.lock().unwrap().send(format!("{what} {word}"));
        let _ = self.release.lock().unwrap().recv();
    }
}

impl Speller for Held {
    fn is_correct(self: Arc<Self>, _word: &str) -> bool {
        false
    }

    fn is_correct_with_config(self: Arc<Self>, word: &str, _config: &SpellerConfig) -> bool {
        if word.starts_with("held") {
            self.work("checks", word);
        }
        false
    }

    fn suggest(self: Arc<Self>, word: &str) -> Vec<Suggestion> {
        self.suggest_with_config(word, &SpellerConfig::default())
    }

    fn suggest_with_config(self: Arc<Self>, word: &str, _: &SpellerConfig) -> Vec<Suggestion> {
        self.work("searches", word);
        Vec::new()
    }

    fn analyze_input(self: Arc<Self>, _word: &str) -> Vec<Suggestion> {
        Vec::new()
    }

    fn analyze_input_with_config(self: Arc<Self>, _: &str, _: &SpellerConfig) -> Vec<Suggestion> {
        Vec::new()
    }

    fn analyze_output(self: Arc<Self>, _word: &str) -> Vec<Suggestion> {
        Vec::new()
    }

    fn analyze_output_with_config(self: Arc<Self>, _: &str, _: &SpellerConfig) -> Vec<Suggestion> {
        Vec::new()
    }

    fn analyze_suggest(self: Arc<Self>, _word: &str) -> Vec<Suggestion> {
        Vec::new()
    }

    fn analyze_suggest_with_config(self: Arc<Self>, _: &str, _: &SpellerConfig) -> Vec<Suggestion> {
        Vec::new()
    }
}

/// A [`Held`] speller, what it starts to do, and what lets it end something it
/// does.
pub(crate) fn held_speller() -> (Arc<dyn Speller + Send + Sync>, Started, mpsc::Sender<()>) {
    let (working, started) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let speller = Held {
        working: Mutex::new(working),
        release: Mutex::new(released),
    };
    (Arc::new(speller), Started(Some(started)), release)
}

/// A context with nothing in it.
pub(crate) fn no_bundle() -> Arc<Context> {
    Arc::new(Context {
        data: DataRef::Path(".".into()),
        dev: false,
        base_path: None,
    })
}

/// `spell.suggest` over a [`Held`] speller, what the speller starts to do, and
/// what lets it end something it does.
fn held() -> (Arc<Suggest>, Started, mpsc::Sender<()>) {
    let (speller, started, release) = held_speller();
    let suggest = Suggest {
        _context: no_bundle(),
        speller,
        config: SpellerConfig::default(),
    };
    (Arc::new(suggest), started, release)
}

/// What the speller starts to do.
pub(crate) struct Started(Option<mpsc::Receiver<String>>);

impl Started {
    /// The next thing it starts within `wait`, or `nothing`.
    pub(crate) async fn within(&mut self, wait: Duration) -> String {
        let started = self.0.take().unwrap();
        let (started, next) = tokio::task::spawn_blocking(move || {
            let next = started.recv_timeout(wait);
            (started, next)
        })
        .await
        .unwrap();
        self.0 = Some(started);
        next.unwrap_or_else(|_| "nothing".into())
    }
}

/// Long enough for whatever is to happen.
pub(crate) const SOON: Duration = Duration::from_secs(10);
/// Long enough for what must not happen to have happened.
pub(crate) const WHILE: Duration = Duration::from_millis(100);

pub(crate) type Input = tokio::task::JoinHandle<Result<PipelineValues, Error>>;

/// Runs `input` through the handle `run`.
fn run(run: &Arc<Run>, input: &str) -> Input {
    let work = Arc::clone(run).forward(input.to_string().into(), Arc::default());
    tokio::spawn(work)
}

/// Drops `input`, as a stage does when it is cancelled.
pub(crate) async fn cancel(input: Input) {
    input.abort();
    let _ = input.await;
}

/// What `input` gives, or `it waits` when it has given nothing in a while.
async fn given_soon(input: &mut Input) -> String {
    match tokio::time::timeout(SOON, input).await {
        Ok(values) => format!("{:?}", values.unwrap().unwrap()),
        Err(_) => "it waits".into(),
    }
}

// [spec:drt:req:spell.suggest.shared/test]
#[tokio::test(flavor = "multi_thread")]
async fn handles_search_at_once_by_default() -> Result<(), String> {
    /// What the speller starts for two handles, neither of whose searches
    /// ends.
    async fn step() -> Vec<String> {
        let (suggest, mut started, release) = held();
        let mut seen = Vec::new();
        let mut inputs = Vec::new();
        for word in ["one", "two"] {
            inputs.push(run(&Run::new(&suggest, &json!({})), word));
            seen.push(started.within(SOON).await);
        }
        drop(release);
        seen
    }
    fn assert(seen: Vec<String>) -> Result<(), String> {
        let want = ["searches one", "searches two"];
        if seen == want {
            Ok(())
        } else {
            Err(format!("{seen:#?}, not {want:#?}"))
        }
    }
    assert(step().await)
}

// [spec:drt:req:spell.suggest.shared/test]
// [spec:drt:req:spell.suggest.searches/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_check_does_not_wait_for_a_search() -> Result<(), String> {
    /// What the speller starts, and then whether an input that needs no
    /// search is answered while that goes on: one of another handle, and one
    /// of the same handle, whose one search that is.
    async fn step() -> Vec<String> {
        let (suggest, mut started, release) = held();
        let searching = Run::new(&suggest, &json!({ "max_concurrent_searches": 1 }));
        let search = run(&searching, "slow");
        let mut seen = vec![started.within(SOON).await];
        let checking = Run::new(&suggest, &json!({ "suggestions": "none" }));
        for (handle, input) in [(&checking, "quick"), (&searching, "...")] {
            let given = given_soon(&mut run(handle, input)).await;
            seen.push(format!("{input} {}", given != "it waits"));
        }
        drop(release);
        let _ = search.await;
        seen
    }
    fn assert(seen: Vec<String>) -> Result<(), String> {
        let want = ["searches slow", "quick true", "... true"];
        if seen == want {
            Ok(())
        } else {
            Err(format!("{seen:#?}, not {want:#?}"))
        }
    }
    assert(step().await)
}

// [spec:drt:req:spell.suggest.shared/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_input_nobody_waits_for_starts_no_search() -> Result<(), String> {
    /// What the speller starts for an input dropped while a word of it is
    /// checked, and then for one dropped during the first of its searches.
    async fn step() -> Vec<String> {
        let (suggest, mut started, release) = held();
        let handle = Run::new(&suggest, &json!({}));
        let mut seen = Vec::new();
        for input in ["held word", "first second"] {
            let input = run(&handle, input);
            seen.push(started.within(SOON).await);
            cancel(input).await;
            release.send(()).unwrap();
            seen.push(started.within(WHILE).await);
        }
        seen
    }
    fn assert(seen: Vec<String>) -> Result<(), String> {
        let want = ["checks held", "nothing", "searches first", "nothing"];
        if seen == want {
            Ok(())
        } else {
            Err(format!("{seen:#?}, not {want:#?}"))
        }
    }
    assert(step().await)
}

// [spec:drt:req:spell.suggest.searches/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_limited_handle_waits_for_its_last_search() -> Result<(), String> {
    /// What the speller starts for an input whose search is running when it
    /// is dropped, for the next one while that search runs, and for the next
    /// one once it has ended.
    async fn step() -> Vec<String> {
        let (suggest, mut started, release) = held();
        let handle = Run::new(&suggest, &json!({ "max-concurrent-searches": 1 }));
        let first = run(&handle, "first");
        let mut seen = vec![started.within(SOON).await];
        cancel(first).await;
        let mut second = run(&handle, "second");
        seen.push(started.within(WHILE).await);
        release.send(()).unwrap();
        seen.push(started.within(SOON).await);
        release.send(()).unwrap();
        seen.push(format!(
            "answered {}",
            given_soon(&mut second).await.contains("second")
        ));
        seen
    }
    fn assert(seen: Vec<String>) -> Result<(), String> {
        let want = [
            "searches first",
            "nothing",
            "searches second",
            "answered true",
        ];
        if seen == want {
            Ok(())
        } else {
            Err(format!("{seen:#?}, not {want:#?}"))
        }
    }
    assert(step().await)
}

// [spec:drt:req:spell.suggest.searches/test]
#[tokio::test(flavor = "multi_thread")]
async fn inputs_replaced_in_turn_leave_one_search_running() -> Result<(), String> {
    /// Everything the speller starts for sixteen inputs, each dropped for the
    /// next while the first of them is searched for.
    async fn step() -> Vec<String> {
        let (suggest, mut started, release) = held();
        let handle = Run::new(&suggest, &json!({ "max_concurrent_searches": 1 }));
        let mut last = run(&handle, "typed0");
        let mut seen = vec![started.within(SOON).await];
        for n in 1..16 {
            cancel(last).await;
            last = run(&handle, &format!("typed{n}"));
            // Lets it reach the search it has to wait for.
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        drop(release);
        seen.push(format!(
            "answered {}",
            given_soon(&mut last).await.contains("typed15")
        ));
        loop {
            match started.within(WHILE).await.as_str() {
                "nothing" => return seen,
                next => seen.push(next.into()),
            }
        }
    }
    fn assert(seen: Vec<String>) -> Result<(), String> {
        let want = ["searches typed0", "answered true", "searches typed15"];
        if seen == want {
            Ok(())
        } else {
            Err(format!("{seen:#?}, not {want:#?}"))
        }
    }
    assert(step().await)
}
