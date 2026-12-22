//! `speech.phon` with transducers the tests write, and what building it
//! refuses.

use std::path::Path;

use serde_json::json;

use super::test_support::{
    chars, described, load_error, load_with_assets, one_string, path, run, write_paths,
};
use super::*;

/// `model.hfstol` gives `abc` two results and `xyz` one; `prop.hfstol`, for
/// readings tagged `Prop`, gives `abc` its own.
fn models(assets: &Path) {
    write_paths(
        &assets.join("model.hfstol"),
        &[
            (chars("abc"), vec![("@P.x.y@ ABC", 1.0), ("ACB", 2.0)]),
            (chars("xyz"), vec![("XYZ", 0.0)]),
        ],
    );
    let prop = [(chars("abc"), vec![("PROP", 0.0)])];
    write_paths(&assets.join("prop.hfstol"), &prop);
    std::fs::write(assets.join("not.hfstol"), "no").unwrap();
}

fn phon_args(model: &str, tag_models: serde_json::Value) -> serde_json::Value {
    json!({ "model": path(model), "tag_models": { "type": "{path}", "value": tag_models } })
}

const STREAMS: [&str; 5] = [
    "\"<abc>\"\n;\t\"abc\" X\n\t\"abc\" N Sg\n\t\t\"sub\" N\n\t\"abc\" V\n: \n",
    "\"<q>\"\n\t\"q\" N \"xyz\"phon \"abc\"phon Sg\n",
    "\"<q>\"\n\t\"q\" N \"<xyz>\" Sg\n",
    "\"<abc>\"\n\t\"abc\" Prop\n",
    "\"<no>\"\n\t\"no\" N\n\t\"no\" V\n<STREAMCMD:FLUSH>\ntext\n\tbad reading\n",
];

// [spec:drt:sem:speech.phon/test]
// [spec:drt:def:speech.phon.models/test]
#[tokio::test(flavor = "multi_thread")]
async fn the_first_kept_reading_gets_its_phonetic_form() -> Result<(), String> {
    /// What each stream gives through the pipeline, then from the built
    /// command's `process_cg3`; then what a `Prop` reading gives with no
    /// tag models, through a pipeline and from a command built with
    /// `Phon::new`.
    async fn step() -> Vec<String> {
        let args = phon_args("model.hfstol", json!({ "Prop": "prop.hfstol" }));
        let (_dir, bundle) = load_with_assets("speech.phon", args, models).await;
        let bundle = bundle.expect("it loads");
        let mut seen = Vec::new();
        for stream in STREAMS {
            let values = run(&bundle, PipelineValue::String(stream.into())).await;
            seen.push(one_string(&values.expect("the input runs")));
        }
        let (_, phon) = bundle.command::<Phon>(Some("c")).expect("a speech.phon");
        seen.extend(STREAMS.map(|stream| phon.process_cg3(stream)));

        let untagged = phon_args("model.hfstol", json!({}));
        let (_dir, plain) = load_with_assets("speech.phon", untagged.clone(), models).await;
        let prop = PipelineValue::String(STREAMS[3].into());
        let values = run(&plain.expect("it loads"), prop.clone()).await;
        seen.push(one_string(&values.expect("the input runs")));
        let built = Phon::new(
            Arc::clone(bundle.context()),
            serde_json::from_value(untagged).unwrap(),
        )
        .await;
        let given = built
            .expect("it builds")
            .forward(prop, Arc::new(json!(null)));
        seen.push(one_string(&given.await.expect("the input runs").0));
        seen
    }
    gives_each_phonetic_form(step().await)
}

// [spec:drt:req:speech.phon.models-errors/test]
#[tokio::test(flavor = "multi_thread")]
async fn building_phon_fails_on_bad_models() -> Result<(), String> {
    /// For each set of arguments missing a model or giving one that is not
    /// a path, the help of loading the command and then the message and
    /// help of building it with `Phon::new`; then, for each model that is
    /// missing or no transducer, the message and help loading fails with.
    async fn step() -> Vec<String> {
        let good = phon_args("model.hfstol", json!({}));
        let (_dir, bundle) = load_with_assets("speech.phon", good, models).await;
        let context = Arc::clone(bundle.expect("it loads").context());
        let number = json!({ "type": "int", "value": 1 });
        let tag_models = json!({ "type": "{path}", "value": {} });
        let mut seen = Vec::new();
        for args in [
            json!({ "tag_models": tag_models }),
            json!({ "model": number, "tag_models": tag_models }),
            json!({ "model": path("model.hfstol") }),
            json!({ "model": path("model.hfstol"), "tag_models": number }),
        ] {
            let (_dir, bundle) = load_with_assets("speech.phon", args.clone(), models).await;
            seen.push(load_error(bundle).1);
            let built =
                Phon::new(Arc::clone(&context), serde_json::from_value(args).unwrap()).await;
            seen.push(built.err().map(described).unwrap_or_default());
        }
        for file in ["nowhere.hfstol", "not.hfstol"] {
            for args in [
                phon_args(file, json!({})),
                phon_args("model.hfstol", json!({ "N": file })),
            ] {
                let (_dir, bundle) = load_with_assets("speech.phon", args, models).await;
                let (message, help) = load_error(bundle);
                seen.push(format!("{message} {help}"));
            }
        }
        seen
    }
    refuses_each_bad_model(step().await)
}

fn gives_each_phonetic_form(seen: Vec<String>) -> Result<(), String> {
    let expected = [
        "\"<abc>\"\n\t\"abc\" N Sg \"ABC\"phon\n: \n",
        "\"<q>\"\n\t\"q\" N Sg \"XYZ\"phon\n",
        "\"<q>\"\n\t\"q\" N \"<xyz>\" Sg \"XYZ\"phon\n",
        "\"<abc>\"\n\t\"abc\" Prop \"PROP\"phon\n",
        "\"<no>\"\n\t\"no\" N\n\t\"no\" V\n<STREAMCMD:FLUSH>\ntext\n",
    ];
    let tagged = "\"<abc>\"\n\t\"abc\" Prop \"ABC\"phon\n";
    let want: Vec<&str> = (expected.iter().chain(&expected).copied())
        .chain([tagged, tagged])
        .collect();
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

fn refuses_each_bad_model(seen: Vec<String>) -> Result<(), String> {
    let (located, files) = seen.split_at(seen.len().min(8));
    let names = ["model", "model", "tag_models", "tag_models"];
    for (pair, name) in located.chunks(2).zip(names) {
        let [loaded, built] = pair else {
            return Err(format!("{pair:?}"));
        };
        if *loaded != format!("at pipeline.json:/commands/c/args/{name}") {
            return Err(format!("loading without a good {name} fails {loaded}"));
        }
        if !built.ends_with(&format!(" at pipeline.json:/args/{name}")) {
            return Err(format!("building without a good {name} fails {built}"));
        }
    }
    let named = [
        "nowhere.hfstol",
        "nowhere.hfstol",
        "not.hfstol",
        "not.hfstol",
    ];
    if located.len() != 8 || files.len() != named.len() {
        return Err(format!("{seen:#?}"));
    }
    for (refusal, file) in files.iter().zip(named) {
        if !refusal.contains(file) {
            return Err(format!("{refusal} does not name {file}"));
        }
    }
    Ok(())
}

// [spec:drt:req:cg3.stream.text/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_no_break_space_is_looked_up_plain() -> Result<(), String> {
    async fn step() -> String {
        let spaced = |assets: &Path| {
            let symbols = ["1", "@_SPACE_@", "0"].map(String::from).to_vec();
            write_paths(
                &assets.join("model.hfstol"),
                &[(symbols, vec![("TEN", 0.0)])],
            );
        };
        let args = phon_args("model.hfstol", json!({}));
        let (_dir, bundle) = load_with_assets("speech.phon", args, spaced).await;
        let bundle = bundle.expect("it loads");
        let (_, phon) = bundle.command::<Phon>(Some("c")).expect("a speech.phon");
        phon.process_cg3("\"<1\u{a0}0>\"\n\t\"1 0\" Num\n")
    }
    is_ten_with_its_form_kept(step().await)
}

fn is_ten_with_its_form_kept(stream: String) -> Result<(), String> {
    if stream == "\"<1\u{a0}0>\"\n\t\"1 0\" Num \"TEN\"phon\n" {
        Ok(())
    } else {
        Err(format!("the stream was {stream:?}"))
    }
}
