use std::path::Path;

use serde_json::json;

use super::test_support::{described, load_error, load_with_assets, path, pipeline};
use super::*;
use crate::{ast::PipelineBundle, bundle::Bundle, modules::archive::tests::archive};

struct Opts {
    pace: f32,
    text: String,
}

impl Opts {
    fn of((pace, text): (f32, &str)) -> Opts {
        Opts {
            pace,
            text: text.to_string(),
        }
    }
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn sentinel_round_trip() -> Result<(), String> {
    fn step() -> Vec<Option<u32>> {
        Vec::from([
            parse_break_sentinel("\x1FBREAK:500\x1F"),
            parse_break_sentinel("\x1FBREAK:0\x1F"),
            parse_break_sentinel("\x1FBREAK:1500\x1F"),
        ])
    }
    fn assert(ms: Vec<Option<u32>>) -> Result<(), String> {
        if ms == [Some(500), Some(0), Some(1500)] {
            Ok(())
        } else {
            Err(format!("read {ms:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn sentinel_rejects_non_matches() -> Result<(), String> {
    fn step() -> Vec<Option<u32>> {
        Vec::from([
            parse_break_sentinel("hello"),
            parse_break_sentinel("BREAK:500"),
            parse_break_sentinel("\x1FBREAK:abc\x1F"),
            parse_break_sentinel("\x1FBREAK:500"),
            parse_break_sentinel("BREAK:500\x1F"),
        ])
    }
    fn assert(ms: Vec<Option<u32>>) -> Result<(), String> {
        if ms.iter().all(Option::is_none) {
            Ok(())
        } else {
            Err(format!("read {ms:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn silence_sample_count() -> Result<(), String> {
    fn step() -> Vec<usize> {
        [500, 0, 1000]
            .into_iter()
            .map(|ms| silence_samples(ms).len())
            .collect()
    }
    // SAMPLE_RATE is a const u32 — half a second of silence is half that many
    // samples.
    fn assert(samples: Vec<usize>) -> Result<(), String> {
        let rate = SAMPLE_RATE as usize;
        if samples == [rate / 2, 0, rate] {
            Ok(())
        } else {
            Err(format!("{samples:?} samples at {rate} a second"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_extracted() -> Result<(), String> {
    fn step() -> Opts {
        Opts::of(parse_opts_prefix("\x1FOPTS:pace=1.25\x1FHello world.", 1.0))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 1.25 && text == "Hello world." {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_absent_passes_through() -> Result<(), String> {
    fn step() -> Opts {
        Opts::of(parse_opts_prefix("Hello world.", 1.5))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 1.5 && text == "Hello world." {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_unknown_keys_ignored() -> Result<(), String> {
    fn step() -> Opts {
        Opts::of(parse_opts_prefix(
            "\x1FOPTS:pace=2.0;unknown=foo\x1Fhi",
            1.0,
        ))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 2.0 && text == "hi" {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:speech.tts.ssml/test]
#[test]
fn opts_prefix_malformed_passes_through() -> Result<(), String> {
    fn step() -> Opts {
        // Missing closing \x1F → treat as plain text.
        Opts::of(parse_opts_prefix("\x1FOPTS:pace=2.0 no closer", 1.5))
    }
    fn assert(Opts { pace, text }: Opts) -> Result<(), String> {
        if pace == 1.5 && text == "\x1FOPTS:pace=2.0 no closer" {
            Ok(())
        } else {
            Err(format!("pace {pace}, text {text:?}"))
        }
    }
    assert(step())
}

fn tts_args() -> serde_json::Value {
    let int = |n: i64| json!({ "type": "int", "value": n });
    json!({
        "voice_model": path("voice.pte"),
        "vocoder_model": path("vocoder.pte"),
        "speaker": int(0),
        "language": int(0)
    })
}

fn garbage_models(assets: &Path) {
    std::fs::write(assets.join("voice.pte"), "not a voice").unwrap();
    std::fs::write(assets.join("vocoder.pte"), "not a vocoder").unwrap();
}

/// The context of a bundle whose pipeline runs no command, with the
/// assets `assets` writes.
async fn context_with(assets: impl FnOnce(&Path)) -> (tempfile::TempDir, Arc<Context>) {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("assets")).unwrap();
    assets(&dir.path().join("assets"));
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "#/entry" },
        "commands": {}
    }))
    .unwrap();
    let bundle = Bundle::from_definition(definition, dir.path(), None).await;
    let context = Arc::clone(bundle.expect("it loads").context());
    (dir, context)
}

// [spec:drt:req:speech.tts.args-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_tts_fails_on_bad_arguments_or_models() -> Result<(), String> {
    /// For each argument left out and then given as the wrong type, the
    /// message and help of loading the command and then of building it with
    /// `Tts::new`; then the message and help of loading it with no models,
    /// whether it loads with garbage for models, and the message and help of
    /// loading it from a bundle in memory.
    async fn step() -> Vec<String> {
        let (_dir, context) = context_with(garbage_models).await;
        let mut seen = Vec::new();
        for name in ["voice_model", "vocoder_model", "speaker", "language"] {
            for value in [None, Some(json!({ "type": "string", "value": "x" }))] {
                let mut args = tts_args();
                match value {
                    Some(value) if !name.ends_with("model") => args[name] = value,
                    Some(_) => args[name] = json!({ "type": "int", "value": 1 }),
                    None => drop(args.as_object_mut().unwrap().remove(name)),
                }
                let (_dir, bundle) =
                    load_with_assets("speech.tts", args.clone(), garbage_models).await;
                let (message, help) = load_error(bundle);
                seen.push(format!("{message} {help}"));
                let built =
                    Tts::new(Arc::clone(&context), serde_json::from_value(args).unwrap()).await;
                seen.push(built.err().map(described).unwrap_or_default());
            }
        }

        let (_dir, bundle) = load_with_assets("speech.tts", tts_args(), |_| {}).await;
        let (message, help) = load_error(bundle);
        seen.push(format!("{message} {help}"));
        let (_dir, bundle) = load_with_assets("speech.tts", tts_args(), garbage_models).await;
        seen.push(format!("garbage loads: {}", bundle.is_ok()));

        let drb = tempfile::tempdir().unwrap();
        let path = drb.path().join("bundle.drb");
        let pipeline = pipeline("speech.tts", tts_args()).to_string();
        archive(
            &path,
            &[
                ("pipeline.json", &pipeline),
                ("voice.pte", "not a voice"),
                ("vocoder.pte", "not a vocoder"),
            ],
        )
        .await;
        let in_memory = Bundle::from_bytes(std::fs::read(&path).unwrap()).await;
        let (message, help) = load_error(in_memory);
        seen.push(format!("{message} {help}"));
        seen
    }
    refuses_each_bad_argument(step().await)
}

fn refuses_each_bad_argument(seen: Vec<String>) -> Result<(), String> {
    let names = ["voice_model", "vocoder_model", "speaker", "language"];
    let (located, rest) = seen.split_at(seen.len().min(16));
    if located.len() != 16 {
        return Err(format!("{seen:#?}"));
    }
    for (refusals, name) in located.chunks(4).zip(names) {
        let loaded = format!("Missing {name} at pipeline.json:/commands/c/args/{name}");
        let built = format!("Missing {name} at pipeline.json:/args/{name}");
        if refusals != [loaded.clone(), built.clone(), loaded, built] {
            return Err(format!("{refusals:?} for {name}"));
        }
    }
    let [no_models, garbage, in_memory] = rest else {
        return Err(format!("{seen:#?}"));
    };
    if !no_models.contains("voice.pte") {
        return Err(format!("loading with no models fails {no_models}"));
    }
    if garbage != "garbage loads: false" {
        return Err("garbage loads as a voice".into());
    }
    let expected =
        "speech models load only from a bundle on the file system, not one held in memory";
    if *in_memory != format!("{expected} at voice.pte") {
        return Err(format!("a bundle in memory fails {in_memory}"));
    }
    Ok(())
}

// [spec:drt:req:speech.tts-config/test]
#[tokio::test(flavor = "multi_thread")]
async fn tts_config_is_optional_and_documented_unused() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let tts = crate::modules::get_modules()
            .iter()
            .filter(|module| module.name == "speech")
            .flat_map(|module| module.commands)
            .find(|command| command.name == "tts")
            .expect("speech.tts is registered");
        let config = tts
            .args
            .iter()
            .find(|arg| arg.name == "config")
            .expect("it takes a config");

        let (_dir, context) = context_with(|_| {}).await;
        let without_config = Tts::new(context, serde_json::from_value(tts_args()).unwrap())
            .await
            .err()
            .map(described)
            .unwrap_or_default();

        let dir = tempfile::tempdir().unwrap();
        crate::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("speech.ts")).unwrap();
        let options = ts
            .split("export interface TtsOptions {")
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .expect("speech.ts declares TtsOptions");
        vec![
            format!("optional: {}", config.optional),
            without_config,
            options.to_string(),
        ]
    }
    config_is_optional_and_unused(step().await)
}

fn config_is_optional_and_unused(seen: Vec<String>) -> Result<(), String> {
    let [optional, without_config, options] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if optional != "optional: true" {
        return Err("config is declared required".into());
    }
    if !without_config.contains("voice.pte") {
        return Err(format!(
            "leaving config out did not get past argument parsing: {without_config}"
        ));
    }
    let Some((doc, declaration)) = options.split_once("    config?: any;") else {
        return Err(format!("TtsOptions declares config optional: {options}"));
    };
    let doc = doc.lines().last().unwrap_or_default();
    if !doc.contains("unused") {
        return Err(format!("config's JSDoc is {doc:?}"));
    }
    if declaration.contains("config") {
        return Err(options.clone());
    }
    Ok(())
}
