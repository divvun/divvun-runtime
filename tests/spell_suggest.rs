//! `spell.suggest` with a speller the tests write.

#![cfg(feature = "fs")]

use divvun_runtime_test_fixtures as common;

use std::path::Path;

use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use serde_json::{Value, json};

const LETTERS: &str = "vieus";

/// The lexicon in AT&T format: `viessu` alone.
fn lexicon() -> String {
    "viessu"
        .chars()
        .enumerate()
        .fold(String::new(), |att, (i, c)| {
            att + &format!("{i}\t{}\t{c}\t{c}\t0\n", i + 1)
        })
        + "6\t0\n"
}

/// The error model in AT&T format, which keeps each letter and may insert one
/// `s`, at a weight of 1.
fn mutator() -> String {
    let mut mutator = String::new();
    for state in [0, 1] {
        for c in LETTERS.chars() {
            mutator += &format!("{state}\t{state}\t{c}\t{c}\t0\n");
        }
        mutator += &format!("{state}\t0\n");
    }
    mutator + "0\t1\t@0@\ts\t1\n"
}

/// Writes the speller into `assets` in DHFST, as `lexicon` and `mutator`.
fn dhfst_speller(assets: &Path) {
    std::fs::write(assets.join("lexicon"), common::dhfst_acceptor(&lexicon())).unwrap();
    std::fs::write(
        assets.join("mutator"),
        common::dhfst_error_model(&mutator()),
    )
    .unwrap();
}

fn path(value: &str) -> Value {
    json!({ "type": "path", "value": value })
}

fn models(lexicon: &str, mutator: &str) -> Value {
    json!({ "lexicon_path": path(lexicon), "mutator_path": path(mutator) })
}

/// What `input` gives: each JSON value, any other as its debug form, or the
/// error as `error: <message>`.
async fn outputs(bundle: &Bundle, input: PipelineValue) -> Vec<Value> {
    match common::run(bundle, input).await {
        Ok(values) => (values.into_iter())
            .map(|value| match value {
                PipelineValue::Json(json) => json,
                other => json!(format!("{other:?}")),
            })
            .collect(),
        Err(e) => vec![json!(format!("error: {e}"))],
    }
}

// [spec:drt:sem:spell.suggest+1/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_word_is_checked_and_gets_its_suggestions() -> Result<(), String> {
    /// What each text gives, and then what bytes give.
    async fn step() -> Vec<Vec<Value>> {
        let mut seen = Vec::new();
        for (value_type, input) in [
            (
                "string",
                PipelineValue::String("viesu, «Viessu» 12 x-".into()),
            ),
            ("string", PipelineValue::String(" … !".into())),
            ("bytes", PipelineValue::Bytes(b"viesu".to_vec())),
        ] {
            let args = models("lexicon", "mutator");
            let (_dir, bundle) =
                common::load_with_assets(value_type, "spell.suggest", args, dhfst_speller).await;
            seen.push(outputs(&bundle.unwrap(), input).await);
        }
        seen
    }
    checks_each_word(step().await)
}

fn checks_each_word(seen: Vec<Vec<Value>>) -> Result<(), String> {
    let words = json!([
        {
            "index": 0,
            "word": "viesu",
            "is_correct": false,
            "suggestions": [{ "value": "viessu", "weight": 1.0 }]
        },
        {
            "index": 9,
            "word": "Viessu",
            "is_correct": true,
            "suggestions": [{ "value": "Viessu", "weight": 0.0 }]
        },
        { "index": 18, "word": "12", "is_correct": true, "suggestions": [] },
        { "index": 21, "word": "x", "is_correct": false, "suggestions": [] }
    ]);
    let want = [
        vec![words],
        vec![json!([])],
        vec![json!("error: Could not convert input to string")],
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

// [spec:drt:req:spell.suggest.config/test]
#[tokio::test(flavor = "multi_thread")]
async fn the_config_reaches_the_check_and_the_suggestions() -> Result<(), String> {
    /// `is_correct` and the suggestions for `Viessu` and `viesu` under each
    /// config.
    async fn step() -> Vec<String> {
        let mut seen = Vec::new();
        for config in [
            json!(null),
            json!({}),
            json!({ "recase": false }),
            json!({ "max_weight": 0.5 }),
            json!({ "max-weight": 0.5 }),
            json!({ "completion_marker": "-" }),
        ] {
            let mut args = models("lexicon", "mutator");
            args["config"] = json!({ "type": "SpellerConfig", "value": config });
            let (_dir, bundle) =
                common::load_with_assets("string", "spell.suggest", args, dhfst_speller).await;
            let input = PipelineValue::String("Viessu viesu".into());
            let outputs = outputs(&bundle.unwrap(), input).await;
            let words = outputs[0].as_array().unwrap();
            let words = words.iter().map(|w| {
                let (correct, suggestions) = (&w["is_correct"], &w["suggestions"]);
                format!("{correct} {suggestions}")
            });
            seen.push(format!(
                "{config}: {}",
                words.collect::<Vec<_>>().join("; ")
            ));
        }
        seen
    }
    each_config_takes_effect(step().await)
}

fn each_config_takes_effect(seen: Vec<String>) -> Result<(), String> {
    let both = r#"true [{"value":"Viessu","weight":0.0}]; false [{"value":"viessu","weight":1.0}]"#;
    let none = r#"true [{"value":"Viessu","weight":0.0}]; false []"#;
    let want = [
        format!("null: {both}"),
        format!("{{}}: {both}"),
        r#"{"recase":false}: false [{"value":"Viessu","weight":0.0}]; false [{"value":"viessu","weight":1.0}]"#.to_string(),
        format!(r#"{{"max_weight":0.5}}: {none}"#),
        format!(r#"{{"max-weight":0.5}}: {none}"#),
        format!(r#"{{"completion_marker":"-"}}: {both}"#),
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}, not {want:#?}"))
    }
}

// [spec:drt:req:spell.suggest.suggestions/test]
// [spec:drt:req:spell.suggest.shared/test]
#[tokio::test(flavor = "multi_thread")]
async fn each_handle_chooses_the_words_that_get_suggestions() -> Result<(), String> {
    /// For the configuration each handle of one bundle runs with, the
    /// `is_correct` of `viessu` and of `viesu` and how many suggestions each
    /// has, or the error. The models are gone by the time the handles start.
    async fn step() -> Vec<String> {
        let args = models("lexicon", "mutator");
        let (dir, bundle) =
            common::load_with_assets("string", "spell.suggest", args, dhfst_speller).await;
        let bundle = bundle.unwrap();
        std::fs::remove_dir_all(dir.path().join("assets")).unwrap();
        let mut seen = Vec::new();
        for config in [
            json!({}),
            json!({ "c": {} }),
            json!({ "c": { "suggestions": "all" } }),
            json!({ "c": { "suggestions": "incorrect" } }),
            json!({ "c": { "suggestions": "none" } }),
            json!({ "c": { "suggestions": "some" } }),
            json!({ "c": { "suggestions": false } }),
            json!({ "c": { "sugestions": "none" } }),
            json!({ "c": { "max_concurrent_searches": 0 } }),
        ] {
            let handle = bundle.create(config.clone()).await.unwrap();
            let mut stream = handle.forward("viessu viesu".to_string().into()).await;
            let given = match futures_util::StreamExt::next(&mut stream).await.unwrap() {
                Ok(value) => {
                    let json = value.try_into_json().unwrap();
                    let counts = json.as_array().unwrap().iter().map(|word| {
                        let suggestions = word["suggestions"].as_array().unwrap();
                        format!("{} {}", word["is_correct"], suggestions.len())
                    });
                    counts.collect::<Vec<_>>().join(", ")
                }
                Err(e) => e.to_string(),
            };
            seen.push(format!("{}: {given}", config["c"]));
        }
        seen
    }
    gives_the_wanted_suggestions(step().await)
}

fn gives_the_wanted_suggestions(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "null: true 1, false 1",
        "{}: true 1, false 1",
        r#"{"suggestions":"all"}: true 1, false 1"#,
        r#"{"suggestions":"incorrect"}: true 0, false 1"#,
        r#"{"suggestions":"none"}: true 0, false 0"#,
    ];
    let refused = [
        (r#"{"suggestions":"some"}"#, "`suggestions` must be"),
        (r#"{"suggestions":false}"#, "invalid type: boolean `false`"),
        (r#"{"sugestions":"none"}"#, "unknown field `sugestions`"),
        (
            r#"{"max_concurrent_searches":0}"#,
            "`max_concurrent_searches` must be 1 or more",
        ),
    ];
    let (given, errors) = seen.split_at(want.len().min(seen.len()));
    if given != want || errors.len() != refused.len() {
        return Err(format!("{seen:#?}"));
    }
    for (error, (config, why)) in errors.iter().zip(refused) {
        if error.matches(config).count() != 2 || !error.contains(why) {
            return Err(format!("{config} gave {error}"));
        }
    }
    Ok(())
}

// [spec:drt:req:spell.suggest.search-budget/test]
#[tokio::test(flavor = "multi_thread")]
async fn a_pipeline_may_lower_the_search_budget() -> Result<(), String> {
    /// The words given through handles of one bundle: one that runs with the
    /// command's own budget, one with a budget too small for `viesu` under
    /// each of its names, and one with `null` for a budget.
    async fn step() -> Vec<Value> {
        let mut args = models("lexicon", "mutator");
        args["config"] = json!({ "type": "SpellerConfig", "value": { "search_budget": 1000 } });
        let (_dir, bundle) =
            common::load_with_assets("string", "spell.suggest", args, dhfst_speller).await;
        let bundle = bundle.unwrap();
        let mut seen = Vec::new();
        for config in [
            json!({}),
            json!({ "search_budget": 2 }),
            json!({ "search-budget": 2 }),
            json!({ "search_budget": null }),
        ] {
            let handle = bundle.create(json!({ "c": config })).await.unwrap();
            let input = PipelineValue::String("viesu".into());
            let mut values = common::run_handle(&handle, input).await;
            seen.push(values.remove(0).try_into_json().unwrap());
        }
        seen
    }
    limits_the_search_alone(step().await)
}

fn limits_the_search_alone(seen: Vec<Value>) -> Result<(), String> {
    let word = |suggestions: Value| json!([{ "index": 0, "word": "viesu", "is_correct": false, "suggestions": suggestions }]);
    let found = word(json!([{ "value": "viessu", "weight": 1.0 }]));
    let nothing = word(json!([]));
    if seen == [found.clone(), nothing.clone(), nothing, found] {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}
