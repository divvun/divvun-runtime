//! The JSON a bundle's `pipeline.json` holds, as `PipelineBundle` and
//! `PipelineDefinition` read it.

use std::path::PathBuf;

use divvun_runtime::ast::{Arg, InputValue, PipelineBundle, PipelineDefinition, Value};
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
fn a_definition_keeps_its_commands_in_order() -> Result<(), String> {
    fn step() -> Vec<String> {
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
        let mut seen = vec![
            format!("entry: {:?}", defn.entry.value_type),
            format!("output: {}", defn.output.r#ref),
            format!(
                "commands: {}",
                defn.commands.keys().cloned().collect::<Vec<_>>().join(",")
            ),
            format!("dev: {}", defn.dev),
        ];
        for value_type in ["string", "json"] {
            let mut json = serde_json::to_value(&defn).unwrap();
            json["entry"]["value_type"] = json!(value_type);
            json["dev"] = json!(true);
            let defn = definition(json);
            seen.push(format!("{}:{}", defn.entry.value_type.as_str(), defn.dev));
        }
        let mut path = serde_json::to_value(&defn).unwrap();
        path["entry"]["value_type"] = json!("path");
        seen.push(format!(
            "path parses: {}",
            serde_json::from_value::<PipelineDefinition>(path).is_ok()
        ));
        seen
    }
    keeps_commands_in_order(step())
}

// [spec:drt:def:pipeline.definition.arg+1/test]
#[test]
fn argument_values_read_by_their_json() -> Result<(), String> {
    fn step() -> Vec<String> {
        let describe = |v: Option<Value>| match v {
            None => "none".to_string(),
            Some(Value::Int(i)) => format!("int:{i}"),
            Some(Value::Float(f)) => format!("float:{f}"),
            Some(Value::Bool(b)) => format!("bool:{b}"),
            Some(Value::String(s)) => format!("string:{s}"),
            Some(Value::Array(a)) => format!("array:{}", a.len()),
            Some(Value::Map(m)) => format!("map:{}", m.len()),
            Some(Value::Null) => "null".to_string(),
        };
        let value = |v: serde_json::Value| describe(arg(json!({ "type": "x", "value": v })).value);
        let typed = arg(json!({ "type": "path", "value_type": "anything", "value": "m" }));
        vec![
            value(json!(42)),
            value(json!(-3)),
            value(json!(0.5)),
            value(json!(u64::MAX)),
            value(json!(true)),
            value(json!("a/b.hfst")),
            value(json!([1, "a"])),
            value(json!({ "k": "v" })),
            value(json!(null)),
            describe(arg(json!({ "type": "string" })).value),
            format!("{}={}", typed.r#type, describe(typed.value)),
        ]
    }
    reads_argument_values(step())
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
fn a_command_takes_one_ref_or_several() -> Result<(), String> {
    fn step() -> Vec<String> {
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
        let a_input = match &a.input {
            InputValue::Single(r) => format!("single:{}", r.r#ref),
            InputValue::Multiple(_) => "multiple".to_string(),
        };
        let b = &defn.commands["b"];
        let InputValue::Multiple(refs) = &b.input else {
            panic!("several refs");
        };
        let ids: Vec<_> = refs.iter().map(|r| r.r#ref.as_str()).collect();
        vec![
            format!("{}.{}", a.module, a.command),
            format!("a args empty: {}", a.args.is_empty()),
            a.returns.clone(),
            format!("a kind: {:?}", a.kind),
            a_input,
            format!("b kind: {:?}", b.kind),
            format!("b has n: {}", b.args.contains_key("n")),
            ids.join(","),
            format!(
                "ref0 is a: {}",
                refs[0].resolve(&defn).is_some_and(|r| std::ptr::eq(r, a))
            ),
            format!("ref1 none: {}", refs[1].resolve(&defn).is_none()),
        ]
    }
    takes_one_ref_or_several(step())
}

// [spec:drt:def:pipeline.definition.dev/test]
#[test]
fn dev_pipelines_are_marked_and_list_no_assets() -> Result<(), String> {
    fn step() -> Vec<String> {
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
        let local: &PipelineDefinition = &bundle.pipelines["local"];
        let shipped: &PipelineDefinition = &bundle.pipelines["shipped"];
        vec![
            format!("local dev: {}", local.dev),
            format!("shipped dev: {}", shipped.dev),
            format!("local assets: {:?}", local.assets()),
            format!("bundle assets: {:?}", bundle.assets()),
        ]
    }
    dev_pipelines_are_excluded(step())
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

fn keeps_commands_in_order(seen: Vec<String>) -> Result<(), String> {
    let [
        entry,
        output,
        commands,
        dev,
        string_dev,
        json_dev,
        path_parses,
    ] = seen.as_slice()
    else {
        return Err(format!("{seen:?}"));
    };
    if entry != "entry: Bytes" || output != "output: a" || commands != "commands: z,m,a" {
        return Err(format!("initial: {entry}, {output}, {commands}"));
    }
    if dev != "dev: false" || string_dev != "string:true" || json_dev != "json:true" {
        return Err(format!("dev/types: {dev}, {string_dev}, {json_dev}"));
    }
    if path_parses != "path parses: false" {
        return Err(path_parses.clone());
    }
    Ok(())
}

fn reads_argument_values(seen: Vec<String>) -> Result<(), String> {
    let [
        int_pos,
        int_neg,
        half,
        u64_max,
        flag,
        path,
        array,
        map,
        null_val,
        missing,
        typed,
    ] = seen.as_slice()
    else {
        return Err(format!("{seen:?}"));
    };
    let exact = [
        (int_pos, "int:42"),
        (int_neg, "int:-3"),
        (half, "float:0.5"),
        (flag, "bool:true"),
        (path, "string:a/b.hfst"),
        (array, "array:2"),
        (map, "map:1"),
        (null_val, "none"),
        (missing, "none"),
        (typed, "path=string:m"),
    ];
    for (got, want) in exact {
        if got != want {
            return Err(format!("got {got:?}, want {want:?}"));
        }
    }
    if !u64_max.starts_with("float:") {
        return Err(format!("u64::MAX parsed as {u64_max:?}"));
    }
    Ok(())
}

fn takes_one_ref_or_several(seen: Vec<String>) -> Result<(), String> {
    let [
        a_cmd,
        a_empty,
        a_returns,
        a_kind,
        a_input,
        b_kind,
        b_has_n,
        ids,
        ref0,
        ref1,
    ] = seen.as_slice()
    else {
        return Err(format!("{seen:?}"));
    };
    if a_cmd != "hfst.tokenize"
        || a_empty != "a args empty: true"
        || a_returns != "string"
        || a_kind != "a kind: Some(\"cg3\")"
        || a_input != "single:#/entry"
    {
        return Err(format!(
            "a: {a_cmd} {a_empty} {a_returns} {a_kind} {a_input}"
        ));
    }
    if b_kind != "b kind: None"
        || b_has_n != "b has n: true"
        || ids != "a,#/entry"
        || ref0 != "ref0 is a: true"
        || ref1 != "ref1 none: true"
    {
        return Err(format!("b: {b_kind} {b_has_n} {ids} {ref0} {ref1}"));
    }
    Ok(())
}

fn dev_pipelines_are_excluded(seen: Vec<String>) -> Result<(), String> {
    let [local_dev, shipped_dev, local_assets, bundle_assets] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if local_dev != "local dev: true" || shipped_dev != "shipped dev: false" {
        return Err(format!("dev flags: {local_dev}, {shipped_dev}"));
    }
    if local_assets != "local assets: [\"m.hfst\"]"
        || bundle_assets != "bundle assets: [\"m.hfst\"]"
    {
        return Err(format!("assets: {local_assets}, {bundle_assets}"));
    }
    Ok(())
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
