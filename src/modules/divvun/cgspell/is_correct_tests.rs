use std::path::Path;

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
async fn the_empty_string_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    write_speller_bundle(dir.path());
    let bundle = Bundle::from_path(dir.path()).await.unwrap();
    let (_, cgspell) = bundle.command::<Cgspell>(None).unwrap();

    let error = cgspell.is_correct("").unwrap_err();
    assert_eq!(error.to_string(), "the word to check is empty");
    assert!(cgspell.is_correct("viessu").unwrap());
    assert!(!cgspell.is_correct("viesu").unwrap());
    for no_letter in ["12", "!", "1,5"] {
        assert!(cgspell.is_correct(no_letter).unwrap(), "{no_letter:?}");
    }
}

// [spec:drt:def:divvun.cgspell.models/test]
#[tokio::test]
async fn commands_over_the_same_models_share_a_speller() {
    let dir = tempfile::tempdir().unwrap();
    write_speller_bundle(dir.path());
    let first = Bundle::from_path(dir.path()).await.unwrap();
    let second = Bundle::from_path(dir.path()).await.unwrap();
    let (_, a) = first.command::<Cgspell>(None).unwrap();
    let (_, b) = second.command::<Cgspell>(None).unwrap();
    assert!(std::sync::Arc::ptr_eq(&a.speller, &b.speller));
}
