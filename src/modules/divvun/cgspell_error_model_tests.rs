//! `divvun.cgspell` with an error model in each of the formats it reads.

use std::path::Path;
use std::sync::Arc;

use divvun_fst::transducer::dhfst::acceptor;
use serde_json::json;

use super::Cgspell;
use crate::modules::hfst::att_tests::{write_dhfst, write_hfstol};
use crate::modules::{CommandRunner as _, Context, DataRef, Error, PipelineValue};

/// The acceptor in AT&T format: `viessu`, whose analysis is `viessu N Sg`.
const ACCEPTOR: &str = "0\t1\tv\tv\t0\n1\t2\ti\ti\t0\n2\t3\te\te\t0\n3\t4\ts\ts\t0\n\
                        4\t5\ts\ts\t0\n5\t6\tu\tu\t2\n6\t7\t@0@\t@_SPACE_@N\t0\n7\t8\t@0@\t@_SPACE_@Sg\t0\n\
                        8\t0\n";

/// The error model in AT&T format, which keeps each letter and may insert one
/// `s`, at a weight of 1. It has two symbols the acceptor has not: `ssu`,
/// which it reads as nothing, and a space.
fn error_model() -> String {
    let mut model = String::new();
    for state in [0, 1] {
        for c in ["v", "i", "e", "u", "s", "@_SPACE_@"] {
            model += &format!("{state}\t{state}\t{c}\t{c}\t0\n");
        }
        model += &format!("{state}\t0\n");
    }
    model + "0\t1\t@0@\ts\t1\n0\t1\tssu\t@0@\t9\n"
}

/// A bundle directory with the acceptor, the error model as `one` in HFST and
/// `other` in DHFST, and the start of a DHFST acceptor as `acceptor.dhfst`.
pub(super) fn bundle() -> (tempfile::TempDir, Arc<Context>) {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    write_hfstol(&assets.join("acceptor.hfst"), ACCEPTOR);
    write_hfstol(&assets.join("one"), &error_model());
    write_dhfst(&assets.join("other"), &error_model());
    std::fs::write(assets.join("acceptor.dhfst"), acceptor::prefix()).unwrap();
    let context = Context {
        data: DataRef::Path(dir.path().to_path_buf()),
        dev: false,
        base_path: None,
    };
    (dir, Arc::new(context))
}

/// The arguments that name the two models.
pub(super) fn models(acceptor: &str, error_model: &str) -> serde_json::Value {
    let path = |value: &str| json!({ "type": "path", "value": value });
    json!({ "acc_model_path": path(acceptor), "err_model_path": path(error_model) })
}

/// The command built with `args`.
pub(super) async fn build(
    context: &Arc<Context>,
    args: serde_json::Value,
) -> Result<Arc<Cgspell>, Error> {
    let args = serde_json::from_value(args).unwrap();
    let built: Arc<dyn std::any::Any + Send + Sync> =
        Cgspell::new(Arc::clone(context), args).await?;
    Ok(built.downcast().unwrap())
}

// [spec:drt:req:divvun.cgspell.error-model/test]
// [spec:drt:def:divvun.cgspell.models+1/test]
#[tokio::test]
async fn either_error_model_format_gives_the_same() -> Result<(), String> {
    /// For each format, what an unknown word's cohort becomes, and whether
    /// the acceptor holds a word and two words with a space between them.
    async fn step() -> Vec<String> {
        let (_dir, context) = bundle();
        let mut seen = Vec::new();
        for error_model in ["one", "other"] {
            let cgspell = build(&context, models("acceptor.hfst", error_model)).await;
            let cgspell = cgspell.unwrap();
            let correct = ["viessu", "viessu viessu"].map(|word| cgspell.is_correct(word).unwrap());
            let input = "\"<viesu>\"\n\t\"viesu\" ?\n".to_string();
            let output = cgspell.forward(input.into(), Arc::default()).await;
            let output = match output.unwrap().0.remove(0) {
                PipelineValue::String(cohort) => cohort,
                other => format!("{other:?}"),
            };
            seen.push(format!("{output}{correct:?}"));
        }
        seen
    }
    both_read_the_acceptors_tags(step().await)
}

fn both_read_the_acceptors_tags(seen: Vec<String>) -> Result<(), String> {
    let want = concat!(
        "\"<viesu>\"\n",
        "\t\"viessu\" N Sg <W:3> <WA:2> <spelled> \"viessu\"S\n",
        "[true, false]",
    );
    if seen == [want, want] {
        Ok(())
    } else {
        Err(format!("{seen:#?}, not {want:?} twice"))
    }
}

// [spec:drt:req:divvun.cgspell.models-errors+1/test]
#[tokio::test]
async fn a_dhfst_acceptor_is_refused_in_either_place() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (_dir, context) = bundle();
        let mut helps = Vec::new();
        for (acceptor, error_model) in [
            ("acceptor.dhfst", "other"),
            ("acceptor.hfst", "acceptor.dhfst"),
        ] {
            let built = build(&context, models(acceptor, error_model)).await;
            let error = built.err().expect("the model is refused");
            let help = miette::Diagnostic::help(&error).map(|help| help.to_string());
            helps.push(help.unwrap_or_default());
        }
        helps
    }
    each_names_the_acceptor(step().await)
}

fn each_names_the_acceptor(helps: Vec<String>) -> Result<(), String> {
    let named = |help: &String| Path::new(help).ends_with("assets/acceptor.dhfst");
    if helps.len() == 2 && helps.iter().all(named) {
        Ok(())
    } else {
        Err(format!("{helps:#?}"))
    }
}
