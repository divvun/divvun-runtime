//! The registry of modules and commands a build has, how a pipeline's
//! commands are built from it, and the errors commands give.

#![cfg(feature = "fs")]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use divvun_runtime::{
    ast::{self, PipelineBundle},
    bundle::Bundle,
    modules::{CommandDef, CommandRunner, Error, PipelineValue, Ty, get_modules, get_structs},
};
use futures_util::StreamExt;
use miette::Diagnostic;
use serde_json::json;

/// Each `probe.count` built: the `tag` it was given, and the names of every
/// argument it was given.
static BUILT: Mutex<Vec<(String, Vec<String>)>> = Mutex::new(Vec::new());

fn built(tag: &str) -> Vec<Vec<String>> {
    let built = BUILT.lock().unwrap();
    built
        .iter()
        .filter(|(t, _)| t == tag)
        .map(|(_, args)| args.clone())
        .collect()
}

/// `probe.count`, which gives its input back unchanged.
struct Count;

#[async_trait]
impl CommandRunner for Count {
    fn name(&self) -> &'static str {
        "probe::count"
    }
}

static COUNT: CommandDef = CommandDef {
    name: "count",
    module: "probe",
    args: &[],
    init: |_, args| {
        Box::pin(async move {
            let tag = args["tag"]
                .value
                .as_ref()
                .and_then(ast::Value::try_as_string);
            let mut names: Vec<_> = args.into_keys().collect();
            names.sort();
            BUILT.lock().unwrap().push((tag.unwrap_or_default(), names));
            Ok(Arc::new(Count) as Arc<dyn CommandRunner + Send + Sync>)
        })
    },
    returns: Ty::String,
    kind: None,
    schema: None,
    config: None,
    shape: None,
    config_shape: None,
};

inventory::submit! { &COUNT }

fn step(module: &str, command: &str, args: serde_json::Value) -> serde_json::Value {
    json!({
        "module": module,
        "command": command,
        "args": args,
        "input": { "ref": "#/entry" },
        "returns": "string"
    })
}

async fn load(commands: serde_json::Value) -> Result<Bundle, divvun_runtime::bundle::Error> {
    let output = commands
        .as_object()
        .unwrap()
        .keys()
        .next_back()
        .unwrap()
        .clone();
    let definition = PipelineBundle::from_json(json!({
        "entry": { "value_type": "string" },
        "output": { "ref": output },
        "commands": commands
    }))
    .unwrap();
    let dir = tempfile::tempdir().unwrap();
    Bundle::from_definition(definition, dir.path(), None).await
}

fn command(module: &str, name: &str) -> &'static CommandDef {
    let module = get_modules().iter().find(|m| m.name == module).unwrap();
    module.commands.iter().find(|c| c.name == name).unwrap()
}

// [spec:drt:def:module/test]
#[test]
fn modules_are_sorted_and_hold_their_commands() {
    let modules = get_modules();
    assert!(std::ptr::eq(modules, get_modules()));
    let names: Vec<_> = modules.iter().map(|m| m.name).collect();
    let mut sorted = names.clone();
    sorted.sort();
    sorted.dedup();
    assert_eq!(names, sorted);

    for module in modules {
        assert!(!module.commands.is_empty());
        assert!(module.commands.iter().all(|c| c.module == module.name));
    }
    let probe = modules.iter().find(|m| m.name == "probe").unwrap();
    let commands: Vec<_> = probe.commands.iter().map(|c| c.name).collect();
    assert_eq!(commands, ["count"]);
    let example = modules.iter().find(|m| m.name == "example").unwrap();
    let mut names: Vec<_> = example.commands.iter().map(|c| c.name).collect();
    names.sort();
    assert_eq!(names, ["reverse", "upper"]);
}

// [spec:drt:req:module.features/test]
#[tokio::test]
async fn a_build_has_the_modules_of_its_features() {
    let features = [
        ("cg3", cfg!(feature = "mod-cg3")),
        ("debug", true),
        ("divvun", cfg!(feature = "mod-divvun")),
        ("example", true),
        ("hfst", cfg!(feature = "mod-hfst")),
        ("jq", cfg!(feature = "mod-jq")),
        ("probe", true),
        ("runtime", cfg!(feature = "fs")),
        ("speech", cfg!(feature = "mod-speech")),
        ("spell", true),
        ("ssml", cfg!(feature = "mod-ssml")),
    ];
    let expected: Vec<_> = features
        .iter()
        .filter(|(_, on)| *on)
        .map(|(name, _)| *name)
        .collect();
    let names: Vec<_> = get_modules().iter().map(|m| m.name).collect();
    assert_eq!(names, expected);

    let error = load(json!({ "c": step("nope", "reverse", json!({})) }))
        .await
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "Module nope not found");
    let error = load(json!({ "c": step("example", "nope", json!({})) }))
        .await
        .err()
        .unwrap();
    assert_eq!(error.to_string(), "Module example, command nope not found");
}

// [spec:drt:def:module.command+1/test]
// [spec:drt:req:module.register+2/test]
#[cfg(feature = "mod-divvun")]
#[tokio::test]
async fn a_registered_command_records_what_it_declares() {
    let suggest = command("divvun", "suggest");
    assert_eq!((suggest.module, suggest.name), ("divvun", "suggest"));
    assert_eq!(suggest.returns.as_dr_type(), "json");
    assert_eq!(suggest.kind, Some("suggest"));
    assert_eq!(suggest.schema, Some("GrammarOutput"));
    assert_eq!(suggest.config, Some("SuggestConfig"));
    assert!(suggest.shape.is_some() && suggest.config_shape.is_some());
    let args: Vec<_> = suggest.args.iter().map(|a| a.name).collect();
    assert_eq!(args, ["model_path"]);

    let reverse = command("example", "reverse");
    assert_eq!(
        (reverse.kind, reverse.schema, reverse.config),
        (None, None, None)
    );
    assert!(reverse.shape.is_some() && reverse.config_shape.is_none());
    assert!(reverse.args.is_empty());

    let streamcmd = |kind: Option<&str>| {
        let mut command = step(
            "cg3",
            "streamcmd",
            json!({ "key": { "type": "string", "value": "FLUSH" } }),
        );
        if let Some(kind) = kind {
            command["kind"] = json!(kind);
        }
        command
    };
    let bundle = load(json!({ "a": streamcmd(Some("mine")), "b": streamcmd(None) }))
        .await
        .unwrap();
    let defn = bundle.definition();
    assert_eq!(defn.commands["a"].kind.as_deref(), Some("mine"));
    assert_eq!(defn.commands["b"].kind.as_deref(), Some("cg3"));
}

// [spec:drt:def:module.arg+2/test]
#[cfg(feature = "mod-divvun")]
#[tokio::test]
async fn arguments_are_declared_but_not_checked() {
    let declared = |module: &str, name: &str| -> Vec<(&str, String, bool)> {
        let args = command(module, name).args;
        args.iter()
            .map(|a| (a.name, a.ty.as_dr_type().into_owned(), a.optional))
            .collect()
    };
    assert_eq!(
        declared("divvun", "cgspell"),
        [
            ("err_model_path", "path".into(), false),
            ("acc_model_path", "path".into(), false),
            ("config", "SpellerConfig".into(), true),
        ]
    );
    assert!(matches!(
        command("divvun", "cgspell").args[2].ty,
        Ty::Struct("SpellerConfig")
    ));
    assert_eq!(
        declared("cg3", "sentences"),
        [("mode", "string".into(), true)]
    );

    let undeclared = json!({ "nobody": { "type": "int", "value": 1 } });
    let bundle = load(json!({ "c": step("example", "reverse", undeclared) }))
        .await
        .expect("an argument no command declares is ignored");
    let handle = bundle.create(json!({})).await.unwrap();
    let mut stream = handle.forward(PipelineValue::String("ab".into())).await;
    assert!(matches!(stream.next().await, Some(Ok(PipelineValue::String(s))) if s == "ba"));
}

// [spec:drt:def:module.ty+2/test]
#[test]
fn each_type_has_its_tag() {
    let tags = [
        (Ty::Path, "path"),
        (Ty::String, "string"),
        (Ty::Json, "json"),
        (Ty::Bytes, "bytes"),
        (Ty::Int, "int"),
        (Ty::ArrayString, "[string]"),
        (Ty::ArrayBytes, "[bytes]"),
        (Ty::MapPath, "{path}"),
        (Ty::MapString, "{string}"),
        (Ty::MapBytes, "{bytes}"),
        (Ty::Struct("SuggestConfig"), "SuggestConfig"),
        (Ty::Any, "any"),
    ];
    for (ty, tag) in tags {
        assert_eq!(ty.as_dr_type(), tag);
    }
    assert!(matches!(command("runtime", "forward").returns, Ty::Any));
}

// [spec:drt:def:module.struct/test]
#[cfg(feature = "mod-divvun")]
#[test]
fn structs_declare_their_fields_as_typescript() {
    let fields = |name: &str| -> (&str, Vec<(&str, &str, bool)>) {
        let def = get_structs().find(|s| s.name == name).unwrap();
        assert!(def.shape.is_some());
        let fields = def
            .fields
            .iter()
            .map(|f| (f.name, f.ty, f.optional))
            .collect();
        (def.module, fields)
    };
    let (module, err) = fields("GrammarErr");
    assert_eq!(module, "divvun");
    assert_eq!(err[0], ("form", "string", false));
    assert_eq!(err[1], ("start", "number", false));
    assert_eq!(err.last().unwrap(), &("suggestions", "string[]", false));
    let (_, output) = fields("GrammarOutput");
    assert!(output.contains(&("errors", "GrammarErr[]", false)));
    let (_, config) = fields("SuggestConfig");
    assert!(config.contains(&("locales", "string[]", true)));
    let (module, cg3) = fields("Vislcg3Config");
    assert_eq!((module, cg3), ("cg3", vec![("trace", "boolean", true)]));
}

// [spec:drt:def:module.error/test]
#[test]
fn errors_give_their_message_and_location_as_help() {
    let help = |e: &Error| e.help().map(|h| h.to_string());
    let bare = Error::msg("bad");
    assert_eq!(bare.to_string(), "bad");
    assert_eq!(help(&bare), None);

    let in_file = Error::msg("bad").at_file("assets/m.hfst");
    assert_eq!(in_file.to_string(), "bad");
    assert_eq!(help(&in_file).as_deref(), Some("at assets/m.hfst"));

    let at_path = Error::msg("bad")
        .at_file("pipeline.json")
        .at_path("/commands/t");
    assert_eq!(
        help(&at_path).as_deref(),
        Some("at pipeline.json:/commands/t")
    );
    let at = Error::msg("bad").at("pipeline.json", "/commands/t/args/x");
    assert_eq!(
        help(&at).as_deref(),
        Some("at pipeline.json:/commands/t/args/x")
    );

    let io = std::io::Error::other("disk on fire");
    let wrapped = Error::wrap(io).at_file("m.bin");
    let cloned = wrapped.clone();
    assert_eq!(cloned.to_string(), "disk on fire");
    assert_eq!(help(&cloned).as_deref(), Some("at m.bin"));
}

// [spec:drt:req:module.error.location+1/test]
#[cfg(feature = "mod-cg3")]
#[tokio::test]
async fn a_build_error_is_located_at_its_command() {
    let help = |e: &Error| e.help().unwrap().to_string();
    assert_eq!(
        help(&Error::msg("x").in_command("t")),
        "at pipeline.json:/commands/t"
    );
    let arg = Error::msg("x")
        .at("pipeline.json", "/args/m")
        .in_command("t");
    assert_eq!(help(&arg), "at pipeline.json:/commands/t/args/m");
    let asset = Error::msg("x").at("m.hfst", "/0").in_command("t");
    assert_eq!(help(&asset), "at m.hfst:/0");

    for key in [json!({}), json!({ "key": { "type": "int", "value": 1 } })] {
        let error = load(json!({ "sc": step("cg3", "streamcmd", key) }))
            .await
            .err()
            .unwrap();
        let help = error.help().unwrap().to_string();
        assert_eq!(help, "at pipeline.json:/commands/sc/args/key");
    }
}

// [spec:drt:req:module.init/test]
#[tokio::test]
async fn commands_are_built_once_from_their_arguments() {
    let tag = |t: &str| json!({ "type": "string", "value": t });
    let commands = json!({
        "a": step("probe", "count", json!({ "tag": tag("init"), "x": tag("1") })),
        "b": step("probe", "count", json!({ "tag": tag("init") }))
    });
    let bundle = load(commands).await.unwrap();
    assert_eq!(built("init"), [vec!["tag", "x"], vec!["tag"]]);

    for _ in 0..2 {
        let handle = bundle.create(json!({})).await.unwrap();
        let mut stream = handle.forward(PipelineValue::String("v".into())).await;
        assert!(matches!(stream.next().await, Some(Ok(PipelineValue::String(s))) if s == "v"));
    }
    assert_eq!(
        built("init").len(),
        2,
        "every handle shares the built commands"
    );
}
