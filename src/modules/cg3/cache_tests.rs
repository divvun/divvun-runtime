//! The grammar cache: one loaded grammar for every command over it, for as
//! long as any holds it, and a new one once a file it read has changed.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use super::{GRAMMAR_CACHE, Vislcg3, Vislcg3Config};
use crate::ast;
use crate::modules::{Context, DataRef};
use crate::util::asset_cache::cache_peek;

/// A bundle directory whose `main.cg3` includes `rules.cg3`.
fn bundle() -> (tempfile::TempDir, Arc<Context>) {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir(&assets).unwrap();
    std::fs::write(
        assets.join("main.cg3"),
        "DELIMITERS = \"<.>\" ;\nINCLUDE rules.cg3 ;\n",
    )
    .unwrap();
    std::fs::write(assets.join("rules.cg3"), "LIST N = N ;\nSELECT N ;\n").unwrap();
    let context = Arc::new(Context {
        data: DataRef::Path(dir.path().to_path_buf()),
        dev: false,
        base_path: None,
    });
    (dir, context)
}

fn args() -> HashMap<String, ast::Arg> {
    let path = ast::Arg {
        r#type: "path".into(),
        value_type: None,
        value: Some(ast::Value::String("main.cg3".into())),
    };
    HashMap::from([("model_path".to_string(), path)])
}

/// Rewrites `rules.cg3` under `dir` with a later modification time.
fn edit_rules(dir: &Path) {
    let rules = dir.join("assets/rules.cg3");
    std::fs::write(&rules, "LIST V = V ;\nSELECT (V) ;\n").unwrap();
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&rules)
        .and_then(|file| file.set_modified(later))
        .unwrap();
}

// [spec:drt:req:cg3.vislcg3.cache/test]
#[tokio::test(flavor = "multi_thread")]
async fn commands_share_a_grammar_while_one_holds_it() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (_dir, context) = bundle();
        let key = context.file_identity("main.cg3").unwrap();

        let first = Vislcg3::new(Arc::clone(&context), args()).await.unwrap();
        let held = cache_peek(&GRAMMAR_CACHE, &key).expect("the command holds its grammar");
        let second = Vislcg3::new(Arc::clone(&context), args()).await.unwrap();
        let shared = cache_peek(&GRAMMAR_CACHE, &key).unwrap();
        let one = Arc::ptr_eq(&held, &shared);

        drop((first, second, held, shared));
        let left = cache_peek(&GRAMMAR_CACHE, &key).is_some();
        vec![
            format!("one grammar for both: {one}"),
            format!("held once both drop: {left}"),
        ]
    }
    shared_until_dropped(step().await)
}

fn shared_until_dropped(seen: Vec<String>) -> Result<(), String> {
    let want = ["one grammar for both: true", "held once both drop: false"];
    if seen == want {
        Ok(())
    } else {
        Err(format!("got {seen:?}, want {want:?}"))
    }
}

// [spec:drt:req:cg3.vislcg3.cache/test]
#[tokio::test(flavor = "multi_thread")]
async fn an_edited_include_gives_a_new_grammar() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let (dir, context) = bundle();
        let key = context.file_identity("main.cg3").unwrap();

        let _first = Vislcg3::new(Arc::clone(&context), args()).await.unwrap();
        let old = cache_peek(&GRAMMAR_CACHE, &key).unwrap();
        let before = old.current(&context);

        edit_rules(dir.path());
        let after = old.current(&context);
        let _second = Vislcg3::new(Arc::clone(&context), args()).await.unwrap();
        let new = cache_peek(&GRAMMAR_CACHE, &key).unwrap();
        vec![
            format!("current before the edit: {before}"),
            format!("current after it: {after}"),
            format!("loaded again: {}", !Arc::ptr_eq(&old, &new)),
            format!("the new one current: {}", new.current(&context)),
        ]
    }
    the_edit_loads_it_again(step().await)
}

fn the_edit_loads_it_again(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "current before the edit: true",
        "current after it: false",
        "loaded again: true",
        "the new one current: true",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("got {seen:?}, want {want:?}"))
    }
}

// [spec:drt:req:cg3.vislcg3-config/test]
#[test]
fn every_vislcg3_config_field_is_optional_in_typescript() -> Result<(), String> {
    fn step() -> Vec<String> {
        let empty: Vislcg3Config = serde_json::from_str("{}").expect("empty object parses");
        let dir = tempfile::tempdir().unwrap();
        crate::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("cg3.ts")).unwrap();
        let fields = ts
            .split("export interface Vislcg3Config {")
            .nth(1)
            .and_then(|rest| rest.split("\n}").next())
            .expect("cg3.ts declares Vislcg3Config");
        let mut seen = vec![format!("trace: {}", empty.trace)];
        seen.extend(
            fields
                .lines()
                .map(str::trim)
                .filter(|line| !line.is_empty() && !line.starts_with("/**"))
                .map(str::to_string),
        );
        seen
    }
    vislcg3_config_fields_are_optional(step())
}

fn vislcg3_config_fields_are_optional(seen: Vec<String>) -> Result<(), String> {
    if seen == ["trace: false", "trace?: boolean;"] {
        Ok(())
    } else {
        Err(format!("{seen:?}"))
    }
}
