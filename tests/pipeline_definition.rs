//! The JSON a bundle's `pipeline.json` holds, as `PipelineBundle` and
//! `PipelineDefinition` read it.

use std::path::PathBuf;

use divvun_runtime::ast::{Arg, InputValue, PipelineBundle, PipelineDefinition, Value, ValueType};
use serde_json::json;

fn command(input: serde_json::Value, args: serde_json::Value) -> serde_json::Value {
    json!({
        "module": "example",
        "command": "reverse",
        "args": args,
        "input": input,
        "returns": "string"
    })
}

fn definition(json: serde_json::Value) -> PipelineDefinition {
    serde_json::from_value(json).expect("a pipeline definition")
}

fn arg(json: serde_json::Value) -> Arg {
    serde_json::from_value(json).expect("an argument")
}

// [spec:drt:def:pipeline.definition+1/test]
#[test]
fn a_definition_keeps_its_commands_in_order() {
    let defn = definition(json!({
        "type": "pipeline",
        "entry": { "value_type": "bytes", "type": "entry" },
        "output": { "ref": "a" },
        "commands": {
            "z": command(json!({ "ref": "#/entry" }), json!({})),
            "m": command(json!({ "ref": "z" }), json!({})),
            "a": command(json!({ "ref": "m" }), json!({}))
        }
    }));
    assert_eq!(defn.entry.value_type, ValueType::Bytes);
    assert_eq!(defn.output.r#ref, "a");
    assert_eq!(defn.commands.keys().collect::<Vec<_>>(), ["z", "m", "a"]);
    assert!(!defn.dev);

    for value_type in ["string", "json"] {
        let mut json = serde_json::to_value(&defn).unwrap();
        json["entry"]["value_type"] = json!(value_type);
        json["dev"] = json!(true);
        let defn = definition(json);
        assert_eq!(defn.entry.value_type.as_str(), value_type);
        assert!(defn.dev);
    }

    let mut path = serde_json::to_value(&defn).unwrap();
    path["entry"]["value_type"] = json!("path");
    assert!(serde_json::from_value::<PipelineDefinition>(path).is_err());
}

// [spec:drt:def:pipeline.definition.arg+1/test]
#[test]
fn argument_values_read_by_their_json() {
    let value = |v: serde_json::Value| arg(json!({ "type": "x", "value": v })).value;
    assert!(matches!(value(json!(42)), Some(Value::Int(42))));
    assert!(matches!(value(json!(-3)), Some(Value::Int(-3))));
    assert!(matches!(value(json!(0.5)), Some(Value::Float(f)) if f == 0.5));
    assert!(matches!(value(json!(u64::MAX)), Some(Value::Float(_))));
    assert!(matches!(value(json!(true)), Some(Value::Bool(true))));
    assert!(matches!(value(json!("a/b.hfst")), Some(Value::String(s)) if s == "a/b.hfst"));
    assert!(matches!(value(json!([1, "a"])), Some(Value::Array(a)) if a.len() == 2));
    assert!(matches!(value(json!({ "k": "v" })), Some(Value::Map(m)) if m.len() == 1));
    assert!(value(json!(null)).is_none());
    assert!(arg(json!({ "type": "string" })).value.is_none());

    let typed = arg(json!({ "type": "path", "value_type": "anything", "value": "m" }));
    assert_eq!(typed.r#type, "path");
    assert!(matches!(typed.value, Some(Value::String(s)) if s == "m"));
}

// [spec:drt:req:pipeline.definition.assets/test]
#[test]
fn assets_are_every_path_argument_as_written() -> Result<(), String> {
    /// The assets of a definition, sorted, then of a bundle holding it and
    /// a dev pipeline.
    fn step() -> Vec<Vec<PathBuf>> {
        let path = |ty: &str, value: serde_json::Value| json!({ "type": ty, "value": value });
        let args = json!({
            "one": path("path", json!("a.hfst")),
            "list": path("[path]", json!(["b.hfst", "c.hfst"])),
            "map": path("{path}", json!({ "x": "d.hfst" })),
            "again": path("path", json!("a.hfst")),
            "mixed": path("[path]", json!(["e.hfst", 1])),
            "number": path("path", json!(1)),
            "boolean": path("path", json!(true)),
            "none": { "type": "path" },
            "text": path("string", json!("not-an-asset"))
        });
        let defn = definition(json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "c" },
            "commands": { "c": command(json!({ "ref": "#/entry" }), args) }
        }));
        let mut assets = defn.assets();
        assets.sort();

        let bundle = PipelineBundle::from_json(json!({
            "version": 1,
            "default": "p",
            "pipelines": {
                "p": serde_json::to_value(&defn).unwrap(),
                "local": {
                    "dev": true,
                    "entry": { "value_type": "string" },
                    "output": { "ref": "c" },
                    "commands": {
                        "c": command(json!({ "ref": "#/entry" }), json!({ "m": path("path", json!("@dev.hfst")) }))
                    }
                }
            }
        }))
        .unwrap();
        vec![assets, bundle.assets()]
    }
    lists_the_path_arguments(step())
}

// [spec:drt:def:pipeline.definition.bundle/test]
// [spec:drt:req:pipeline.definition.lookup/test]
#[test]
fn a_bundle_lists_and_finds_its_pipelines() -> Result<(), String> {
    /// The bundle's version and pipelines, then what each lookup finds, by
    /// the name it is held under.
    fn step() -> Vec<String> {
        let pipeline = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "c" },
            "commands": { "c": command(json!({ "ref": "#/entry" }), json!({})) }
        });
        let bundle = PipelineBundle::from_json(json!({
            "version": 1,
            "default": "b",
            "pipelines": { "c": pipeline, "b": pipeline, "a": pipeline }
        }))
        .unwrap();
        let unnamed = PipelineBundle::from_json(json!({
            "version": 1,
            "default": "nowhere",
            "pipelines": { "a": pipeline }
        }))
        .expect("nothing checks that the default names a pipeline");
        let found = |bundle: &PipelineBundle, name: Option<&str>| {
            let found = bundle.get_pipeline(name);
            let held =
                (bundle.pipelines.iter()).find(|(_, p)| found.is_some_and(|f| std::ptr::eq(f, *p)));
            format!("{name:?} finds {:?}", held.map(|(held, _)| held))
        };
        vec![
            format!("version {}", bundle.version),
            format!("lists {:?}", bundle.list_pipelines()),
            found(&bundle, None),
            found(&bundle, Some("a")),
            found(&bundle, Some("nowhere")),
            found(&unnamed, None),
        ]
    }
    finds_each_pipeline(step())
}

// [spec:drt:def:pipeline.definition.command/test]
#[test]
fn a_command_takes_one_ref_or_several() {
    let defn = definition(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "b" },
        "commands": {
            "a": {
                "module": "hfst",
                "command": "tokenize",
                "input": { "ref": "#/entry" },
                "returns": "string",
                "kind": "cg3"
            },
            "b": command(json!([{ "ref": "a" }, { "ref": "#/entry" }]), json!({ "n": { "type": "int", "value": 1 } }))
        }
    }));
    let a = &defn.commands["a"];
    assert_eq!(
        (a.module.as_str(), a.command.as_str()),
        ("hfst", "tokenize")
    );
    assert!(a.args.is_empty());
    assert_eq!(a.returns, "string");
    assert_eq!(a.kind.as_deref(), Some("cg3"));
    assert!(matches!(&a.input, InputValue::Single(r) if r.r#ref == "#/entry"));

    let b = &defn.commands["b"];
    assert_eq!(b.kind, None);
    assert!(b.args.contains_key("n"));
    let InputValue::Multiple(refs) = &b.input else {
        panic!("several refs");
    };
    let ids: Vec<_> = refs.iter().map(|r| r.r#ref.as_str()).collect();
    assert_eq!(ids, ["a", "#/entry"]);
    assert!(std::ptr::eq(refs[0].resolve(&defn).unwrap(), a));
    assert!(refs[1].resolve(&defn).is_none());
}

// [spec:drt:def:pipeline.definition.dev/test]
#[test]
fn dev_pipelines_are_marked_and_list_no_assets() {
    let model = json!({ "m": { "type": "path", "value": "m.hfst" } });
    let pipeline = |dev: bool| {
        json!({
            "dev": dev,
            "entry": { "value_type": "string" },
            "output": { "ref": "c" },
            "commands": { "c": command(json!({ "ref": "#/entry" }), model.clone()) }
        })
    };
    let bundle = PipelineBundle::from_json(json!({
        "version": 1,
        "default": "shipped",
        "pipelines": { "shipped": pipeline(false), "local": pipeline(true) }
    }))
    .unwrap();
    assert!(bundle.pipelines["local"].dev);
    assert!(!bundle.pipelines["shipped"].dev);
    assert_eq!(
        bundle.pipelines["local"].assets(),
        [PathBuf::from("m.hfst")]
    );
    assert_eq!(bundle.assets(), [PathBuf::from("m.hfst")]);
}

// [spec:drt:req:pipeline.definition.legacy/test]
#[test]
fn json_without_a_version_is_one_default_pipeline() -> Result<(), String> {
    /// The bundle a pipeline without a version reads as, then whether each
    /// JSON of neither shape reads.
    fn step() -> Vec<String> {
        let pipeline = json!({
            "entry": { "value_type": "string" },
            "output": { "ref": "c" },
            "commands": { "c": command(json!({ "ref": "#/entry" }), json!({})) }
        });
        let bundle = PipelineBundle::from_json(pipeline).unwrap();
        let commands = (bundle.get_pipeline(None).unwrap().commands.keys()).collect::<Vec<_>>();
        let mut read = vec![
            format!("version {}", bundle.version),
            format!("default {}", bundle.default),
            format!("lists {:?}", bundle.list_pipelines()),
            format!("default runs {commands:?}"),
        ];
        for json in [
            json!([1, 2]),
            json!("pipeline"),
            json!({ "entry": 1 }),
            json!({ "version": 1, "pipelines": 3 }),
        ] {
            read.push(format!(
                "{json} reads: {}",
                PipelineBundle::from_json(json.clone()).is_ok()
            ));
        }
        read
    }
    reads_as_one_default_pipeline(step())
}

fn lists_the_path_arguments(assets: Vec<Vec<PathBuf>>) -> Result<(), String> {
    let [definition, bundle] = assets.as_slice() else {
        return Err(format!("{assets:?}"));
    };
    let expected: Vec<PathBuf> = ["a.hfst", "a.hfst", "b.hfst", "c.hfst", "d.hfst"]
        .iter()
        .map(PathBuf::from)
        .collect();
    if *definition != expected {
        return Err(format!("the definition lists {definition:?}"));
    }
    if bundle.len() != 5 || bundle.contains(&PathBuf::from("@dev.hfst")) {
        return Err(format!("the bundle lists {bundle:?}"));
    }
    Ok(())
}

fn finds_each_pipeline(found: Vec<String>) -> Result<(), String> {
    let want = [
        "version 1",
        "lists [\"c\", \"b\", \"a\"]",
        "None finds Some(\"b\")",
        "Some(\"a\") finds Some(\"a\")",
        "Some(\"nowhere\") finds None",
        "None finds None",
    ];
    if found == want {
        Ok(())
    } else {
        Err(format!("found {found:#?}"))
    }
}

fn reads_as_one_default_pipeline(read: Vec<String>) -> Result<(), String> {
    let want = [
        "version 1",
        "default default",
        "lists [\"default\"]",
        "default runs [\"c\"]",
        "[1,2] reads: false",
        "\"pipeline\" reads: false",
        "{\"entry\":1} reads: false",
        "{\"version\":1,\"pipelines\":3} reads: false",
    ];
    if read == want {
        Ok(())
    } else {
        Err(format!("read {read:#?}"))
    }
}
