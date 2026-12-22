use std::cell::Cell;
use std::io::{Read as _, Seek as _, SeekFrom};
use std::time::Instant;

use super::*;

const RULES: &str = "DELIMITERS = \"<.>\" ;\nADD (&a) TARGET (\"a\") ;\nREMOVE (V) ;\n";

/// A sentence.
const SENTENCE: &str = "\"<a>\"\n\t\"a\" N\n\t\"a\" V\n\"<.>\"\n\t\".\" CLB\n";

fn applicator() -> Applicator {
    let includes = ::cg3::embed::FileResolver;
    Applicator::from_bytes(RULES.as_bytes(), "rules.cg3", includes).unwrap()
}

// [spec:drt:req:cg3.vislcg3.abandoned/test]
#[test]
fn an_unawaited_run_reads_no_further() -> Result<(), String> {
    /// How many of ten sentences are run when nobody waits any more by the
    /// time the lines of two have been read, and when somebody does.
    fn step() -> [usize; 2] {
        let lines = Cell::new(0);
        let two_sentences = || lines.replace(lines.get() + 1) < 2 * SENTENCE.lines().count();
        let stream = SENTENCE.repeat(10);
        let applicator = applicator();
        [&two_sentences, &(|| true) as &dyn Fn() -> bool].map(|awaited| {
            let written = applicator.run_while(&stream, awaited).unwrap();
            written.matches("\"<.>\"").count()
        })
    }
    runs_two_or_ten(step())
}

fn runs_two_or_ten(sentences: [usize; 2]) -> Result<(), String> {
    match sentences {
        [1..=2, 10] => Ok(()),
        _ => Err(format!("ran {sentences:?} sentences")),
    }
}

// [spec:drt:req:cg3.vislcg3.abandoned/test]
#[cfg(feature = "fs")]
#[tokio::test]
async fn a_dropped_input_holds_up_no_other() -> Result<(), String> {
    /// What an input gave, and whether it did soon.
    struct Given {
        stream: String,
        soon: bool,
    }
    /// What a sentence gives after a long input was dropped, and whether that
    /// took less than half of what the long one takes.
    async fn step() -> Given {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("assets")).unwrap();
        std::fs::write(dir.path().join("assets/rules.cg3"), RULES).unwrap();
        let context = Context {
            data: crate::modules::DataRef::Path(dir.path().into()),
            dev: false,
            base_path: None,
        };
        let model = serde_json::json!({ "type": "path", "value": "rules.cg3" });
        let args = HashMap::from([("model_path".into(), serde_json::from_value(model).unwrap())]);
        let command = Vislcg3::new(Arc::new(context), args).await.unwrap();
        let run = |sentences: usize| {
            let stream = PipelineValue::String(SENTENCE.repeat(sentences));
            Arc::clone(&command).forward(stream, Arc::default())
        };
        let started = Instant::now();
        run(20_000).await.unwrap();
        let whole = started.elapsed();
        let _ = tokio::time::timeout(whole / 10, run(20_000)).await;
        let started = Instant::now();
        let given = run(1).await.unwrap().0.remove(0);
        let soon = started.elapsed() < whole / 2;
        let stream = given.try_into_string().unwrap();
        Given { stream, soon }
    }
    fn assert(Given { stream, soon }: Given) -> Result<(), String> {
        if stream == "\"<a>\"\n\t\"a\" N &a\n\"<.>\"\n\t\".\" CLB\n" && soon {
            Ok(())
        } else {
            Err(format!("gave {stream:?}, soon: {soon}"))
        }
    }
    assert(step().await)
}

// [spec:drt:req:cg3.vislcg3.abandoned/test]
#[test]
fn a_stream_ends_only_between_lines() -> Result<(), String> {
    /// What is read of two lines when nobody waits after the first, a few
    /// bytes at a time, and then of the second when somebody does again.
    fn step() -> [String; 2] {
        let awaited = Cell::new(true);
        let asked = || awaited.get();
        let mut stream = run::Awaited::new("first\nsecond\n", &asked);
        let mut start = [0; 3];
        stream.read_exact(&mut start).unwrap();
        awaited.set(false);
        let mut rest = String::new();
        stream.read_to_string(&mut rest).unwrap();
        awaited.set(true);
        stream.seek(SeekFrom::Current(1)).unwrap();
        let mut last = String::new();
        stream.read_to_string(&mut last).unwrap();
        [String::from_utf8_lossy(&start).into_owned() + &rest, last]
    }
    ends_after_the_first_line(step())
}

fn ends_after_the_first_line(read: [String; 2]) -> Result<(), String> {
    if read == ["first\n", "econd\n"] {
        Ok(())
    } else {
        Err(format!("read {read:?}"))
    }
}

// [spec:drt:sem:cg3.vislcg3/test]
#[test]
fn a_run_writes_what_the_engine_does() -> Result<(), String> {
    /// For each of tracing and not, what a run gives and what the engine's
    /// own `run` does.
    fn step() -> Vec<[Option<String>; 2]> {
        let mut streams = Vec::new();
        for trace in [false, true] {
            let applicator = applicator();
            applicator.set_trace(trace);
            let options = ::cg3::embed::RunOptions {
                trace: trace.then(String::new),
                ..Default::default()
            };
            let input = format!("{}: \\n\n<STREAMCMD:FLUSH>\n{SENTENCE}", SENTENCE.repeat(3));
            let own = applicator.grammar.run(input.as_bytes(), &options);
            let own = String::from_utf8(own.unwrap()).ok();
            streams.push([applicator.run(&input), own]);
        }
        streams
    }
    each_pair_is_the_same(step())
}

fn each_pair_is_the_same(streams: Vec<[Option<String>; 2]>) -> Result<(), String> {
    let same = streams.iter().all(|[run, own]| run.is_some() && run == own);
    if same && streams[0] != streams[1] {
        Ok(())
    } else {
        Err(format!("the streams were {streams:#?}"))
    }
}
