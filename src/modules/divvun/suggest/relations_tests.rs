// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::*;

fn counted_all_targets(errors: Vec<[Vec<String>; 3]>) -> Result<(), String> {
    let want = vec![[
        vec!["dá guokta ássjijda".to_string()],
        vec!["ássjijda after dá, guokta".to_string()],
        vec!["dán guovtti ássjijda".to_string()],
    ]];
    if errors == want {
        Ok(())
    } else {
        Err(format!("got {errors:?}, want {want:?}"))
    }
}

// [spec:drt:req:divvun.suggest.relations-multi/test]
// [spec:drt:req:divvun.suggest.messages+1/test]
#[tokio::test]
async fn every_target_of_a_relation_counts() -> Result<(), String> {
    async fn step() -> Vec<[Vec<String>; 3]> {
        let dir = tempfile::tempdir().expect("tempdir");
        std::fs::create_dir(dir.path().join("assets")).expect("assets dir");
        std::fs::write(
            dir.path().join("assets/errors-en.ftl"),
            "agr = {$1} after {$2}\n",
        )
        .expect("write ftl");
        let context = Arc::new(Context {
            data: crate::modules::DataRef::Path(dir.path().into()),
            dev: false,
            base_path: None,
        });
        let suggest = Arc::new(Suggest {
            fluent_loader: FluentLoader::new(context.clone(), "errors-*.ftl", "en")
                .await
                .expect("fluent loader"),
            error_mappings: Arc::new(IndexMap::new()),
            generator: Arc::new(AnyTransducer::OlW(
                hfst::hfst_transducer::HfstTransducer::new(),
            )),
            _context: context,
        });
        let text = concat!(
            "\"<dá>\"\n\t\"dát\" Pron co&agr SUGGESTWF \"dán\"S ID:1\n: \n",
            "\"<guokta>\"\n\t\"guokta\" Num co&agr SUGGESTWF \"guovtti\"S ID:2\n: \n",
            "\"<ássjijda>\"\n\t\"ássje\" N &agr ID:3 R:$2:1 R:$2:2 R:LEFT:1 R:LEFT:2\n",
        );

        let output = suggest
            .forward(
                PipelineValue::String(text.into()),
                Arc::new(serde_json::json!({})),
            )
            .await
            .expect("suggest runs");
        let PipelineValue::Json(report) = output.0.into_iter().next().expect("json output") else {
            panic!("suggest gives a JSON report");
        };
        let report: GrammarOutput = serde_json::from_value(report).expect("grammar output");
        report
            .errors
            .into_iter()
            .map(|e| [vec![e.form], vec![e.title], e.suggestions])
            .collect()
    }
    counted_all_targets(step().await)
}
