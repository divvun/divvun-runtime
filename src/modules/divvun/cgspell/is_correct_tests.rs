use std::path::Path;
use std::sync::Arc;

use super::Cgspell;
use crate::bundle::Bundle;
use crate::modules::hfst::att_tests::write_hfstol;

/// An acceptor of the one word `viessu`, in AT&T format.
const VIESSU: &str = "0\t1\tv\tv\t0\n1\t2\ti\ti\t0\n2\t3\te\te\t0\n3\t4\ts\ts\t0\n\
                      4\t5\ts\ts\t0\n5\t6\tu\tu\t0\n6\t0\n";

/// Writes into `dir` a bundle whose one command is cgspell, with `VIESSU` as
/// both its acceptor and its error model.
pub(crate) fn write_speller_bundle(dir: &Path) {
    std::fs::create_dir_all(dir.join("assets")).unwrap();
    write_hfstol(&dir.join("assets/viessu.hfstol"), VIESSU);
    let model = serde_json::json!({ "type": "path", "value": "viessu.hfstol" });
    let pipeline = serde_json::json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "spell" },
        "commands": {
            "spell": {
                "module": "divvun",
                "command": "cgspell",
                "args": { "acc_model_path": model, "err_model_path": model },
                "input": { "ref": "#/entry" },
                "returns": "string"
            }
        }
    });
    std::fs::write(dir.join("pipeline.json"), pipeline.to_string()).unwrap();
}

// [spec:drt:req:divvun.cgspell.is-correct-input/test]
// [spec:drt:req:divvun.cgspell.is-correct+1/test]
#[tokio::test]
async fn the_empty_string_is_refused() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        write_speller_bundle(dir.path());
        let bundle = Bundle::from_path(dir.path()).await.unwrap();
        let (_, cgspell) = bundle.command::<Cgspell>(None).unwrap();
        ["", "viessu", "viesu", "12", "!", "1,5"]
            .into_iter()
            .map(|word| match cgspell.is_correct(word) {
                Ok(correct) => format!("{word:?}: {correct}"),
                Err(e) => format!("{word:?}: {e}"),
            })
            .collect()
    }
    refuses_only_the_empty_string(step().await)
}

fn refuses_only_the_empty_string(seen: Vec<String>) -> Result<(), String> {
    let want = [
        r#""": the word to check is empty"#,
        r#""viessu": true"#,
        r#""viesu": false"#,
        r#""12": true"#,
        r#""!": true"#,
        r#""1,5": true"#,
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("checked {seen:#?}, want {want:#?}"))
    }
}

// [spec:drt:def:divvun.cgspell.models+1/test]
#[tokio::test]
async fn commands_over_the_same_models_share_a_speller() -> Result<(), String> {
    async fn step() -> [bool; 2] {
        let dir = tempfile::tempdir().unwrap();
        write_speller_bundle(dir.path());
        let first = Bundle::from_path(dir.path()).await.unwrap();
        let second = Bundle::from_path(dir.path()).await.unwrap();
        let (_, a) = first.command::<Cgspell>(None).unwrap();
        let (_, b) = second.command::<Cgspell>(None).unwrap();
        let model = serde_json::json!({ "type": "path", "value": "viessu.hfstol" });
        let kwargs = serde_json::json!({ "acc_model_path": model, "err_model_path": model });
        let built = Cgspell::new(
            Arc::clone(first.context()),
            serde_json::from_value(kwargs).unwrap(),
        )
        .await
        .unwrap();
        let built: &(dyn std::any::Any + Send + Sync) = &*built;
        let built = built.downcast_ref::<Cgspell>().unwrap();
        [
            Arc::ptr_eq(&a.speller, &b.speller),
            Arc::ptr_eq(&a.speller, &built.speller),
        ]
    }
    share_one_speller(step().await)
}

fn share_one_speller([across_bundles, built_again]: [bool; 2]) -> Result<(), String> {
    if across_bundles && built_again {
        Ok(())
    } else {
        Err(format!(
            "the two bundles' commands share a speller: {across_bundles}; \
             one built again over the first's context shares it: {built_again}"
        ))
    }
}
