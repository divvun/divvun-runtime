//! A grammar checker's steps, one after another, give back the text they were
//! given, and say where in it each error is.

#![cfg(all(feature = "fs", feature = "mod-divvun"))]

use std::sync::Arc;

use divvun_runtime_test_fixtures as common;

use divvun_runtime::modules::{
    CommandRunner, Context, PipelineValue,
    cg3::{Mwesplit, Vislcg3},
    divvun::{Blanktag, Cgspell, Suggest},
    hfst::Tokenize,
};
use serde_json::{Value, json};

/// Tokens with a space, two spaces, a no-break space, a `\`, a newline, a
/// `>"` and brackets in them, and an unknown word, which is misspelt.
const TOKENS: &str = concat!(
    "Define Known [ {word} | {ja} | {ja nu} | {ja  nu} | {10\u{a0}000} |\n",
    "    {a} %\\ {b} | {line} Whitespace | {a>\"b} | {[x]} | {:} ] ;\n",
    "Define TOP [ Known 0:\" N\" | {wrod} 0:\" ??\" ] ;\n",
);

/// Marks what the speller found, a number by the space it reads in it, and
/// two `ja` after each other, together with what is between them.
const GRAMMAR: &str = r#"DELIMITERS = "<.>" ;
ADD (&typo) TARGET (<spelled>) ;
ADD (&number) TARGET ("<10 000>") ;
ADD (&line) TARGET ("<line\\n>") ;
ADD (&any) TARGET ("<a\\\\b>") OR ("<[x]>") OR ("<ja nu>") ;
ADD (&pair) TARGET ("<ja>") IF (1 ("<ja>")) ;
ADD (co&pair) TARGET ("<ja>") IF (-1 (&pair)) ;
ADDRELATION (RIGHT) TARGET (&pair) TO (1 (co&pair)) ;
"#;

/// What random texts are made of, beside single random characters.
const PIECES: &[&str] = &[
    "word",
    "wrod",
    "ja",
    "ja ja",
    "ja nu",
    "ja  nu",
    "10\u{a0}000",
    "a\\b",
    "line\n",
    "a>\"b",
    "[x]",
    " ",
    "  ",
    "\u{a0}",
    "\t",
    "\n",
    "\r\n",
    "\r",
    "\0",
    "\\",
    "\\n",
    "\\\n",
    "\\\0",
    "[",
    "]",
    ":",
    "\n:",
    "\"<word>\"",
    "\n\t\"word\" N\n",
    "<STREAMCMD:FLUSH>",
    "\u{b}",
    "\u{c}",
    "\u{85}",
    "\u{2028}",
    "\u{2029}",
    "\u{feff}",
    ".",
    "ŋ",
    "e\u{301}",
    "👩‍👩‍👧",
];

/// `count` texts of random pieces and characters, the same in every run.
fn random_texts(count: usize) -> Vec<String> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut below = |n: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) as usize % n
    };
    let mut texts = Vec::new();
    for _ in 0..count {
        let mut text = String::new();
        for _ in 0..below(12) {
            match below(6) {
                0 => text.extend(char::from_u32(below(0x3100) as u32)),
                1 => text.push(' '),
                _ => text.push_str(PIECES[below(PIECES.len())]),
            }
        }
        texts.push(text);
    }
    texts
}

/// Writes the models into `assets`. The speller knows `word`, and corrects
/// two letters of a word.
fn models(assets: &std::path::Path) {
    common::tokenizer(&assets.join("tok.pmhfst"), TOKENS);
    let letters = ["w", "o", "r", "d"];
    let word = "0\t1\tw\tw\t0\n1\t2\to\to\t0\n2\t3\tr\tr\t0\n3\t4\td\td\t0\n4\t0\n";
    common::hfstol(&assets.join("words.hfstol"), word);
    let mut corrections = String::new();
    for corrected in 0..3 {
        corrections += &format!("{corrected}\t0\n");
        for from in letters {
            corrections += &format!("{corrected}\t{corrected}\t{from}\t{from}\t0\n");
            for to in letters.iter().filter(|_| corrected < 2) {
                corrections += &format!("{corrected}\t{}\t{from}\t{to}\t1\n", corrected + 1);
            }
        }
    }
    common::hfstol(&assets.join("errors.hfstol"), &corrections);
    std::fs::write(assets.join("rules.cg3"), GRAMMAR).unwrap();
}

/// The string `command` makes of `input`.
async fn stream(command: &Arc<dyn CommandRunner + Send + Sync>, input: String) -> String {
    let output = Arc::clone(command).forward(input.into(), Arc::default());
    match &output.await.unwrap().0[..] {
        [PipelineValue::String(stream)] => stream.clone(),
        other => panic!("one stream, not {other:?}"),
    }
}

/// A text, and its reports with positions in UTF-8 and in UTF-16.
type Reported = (String, [Value; 2]);

/// The reports of a grammar checker for each of `texts`.
async fn check(context: &Arc<Context>, texts: Vec<String>) -> Vec<Reported> {
    let path = |value: &str| json!({ "type": "path", "value": value });
    let args = |args: Value| serde_json::from_value(args).unwrap();
    let context = || Arc::clone(context);
    let model = |value: &str| args(json!({ "model_path": path(value) }));
    let speller = json!({
        "acc_model_path": path("words.hfstol"), "err_model_path": path("errors.hfstol"),
    });
    let steps = [
        Tokenize::new(context(), model("tok.pmhfst")).await,
        Blanktag::new(context(), model("words.hfstol")).await,
        Mwesplit::new(context(), args(json!({}))).await,
        Cgspell::new(context(), args(speller)).await,
        Vislcg3::new(context(), model("rules.cg3")).await,
    ]
    .map(Result::unwrap);
    let suggest = Suggest::new(context(), model("words.hfstol"))
        .await
        .unwrap();
    let mut reported = Vec::new();
    for text in texts {
        let mut cohorts = text.clone();
        for step in &steps {
            cohorts = stream(step, cohorts).await;
        }
        let mut reports = Vec::new();
        for encoding in ["utf-8", "utf-16"] {
            let config = Arc::new(json!({ "encoding": encoding }));
            let output = Arc::clone(&suggest).forward(cohorts.clone().into(), config);
            match output.await.unwrap().0.remove(0) {
                PipelineValue::Json(report) => reports.push(report),
                other => panic!("a report, not {other:?}"),
            }
        }
        reported.push((text, reports.try_into().unwrap()));
    }
    reported
}

/// Each report has its text, and each error's range holds its form. Every
/// kind of error is among them.
fn each_text_is_whole(reported: Vec<Reported>) -> Result<(), String> {
    let mut kinds = std::collections::BTreeMap::new();
    for (text, reports) in &reported {
        let units: Vec<u16> = text.encode_utf16().collect();
        for (report, utf16) in reports.iter().zip([false, true]) {
            if report["text"] != text.as_str() {
                return Err(format!("{text:?} came back in {report}"));
            }
            for error in report["errors"].as_array().unwrap() {
                let place = ["start", "end"].map(|end| error[end].as_u64().unwrap() as usize);
                let there = if utf16 {
                    (units.get(place[0]..place[1])).and_then(|u| String::from_utf16(u).ok())
                } else {
                    text.get(place[0]..place[1]).map(String::from)
                };
                if there.as_deref() != error["form"].as_str() {
                    return Err(format!("{error} is at {there:?} in {text:?}"));
                }
                let kind = error["error_id"].as_str().unwrap_or_default().to_string();
                *kinds.entry(kind).or_insert(0) += 1;
            }
        }
    }
    if kinds.keys().eq(["any", "line", "number", "pair", "typo"]) {
        Ok(())
    } else {
        Err(format!("the errors were {kinds:?}"))
    }
}

// [spec:drt:req:divvun.suggest.text/test]
// [spec:drt:req:cg3.stream.text/test]
#[tokio::test(flavor = "multi_thread")]
async fn any_text_comes_back_with_errors_placed() -> Result<(), String> {
    async fn step() -> Vec<Reported> {
        let loaded = common::load_with_assets("string", "example.reverse", json!({}), models);
        let (_dir, bundle) = loaded.await;
        check(bundle.unwrap().context(), random_texts(1000)).await
    }
    each_text_is_whole(step().await)
}
