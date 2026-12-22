//! The registry of modules and commands a build has, how a pipeline's
//! commands are built from it, and the errors commands give.

#![cfg(feature = "fs")]

use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use divvun_runtime::{
    ast::{self, PipelineBundle},
    bundle::Bundle,
    modules::{
        CommandDef, CommandRunner, Error, InitFn, PipelineValue, Ty, get_modules, get_structs,
    },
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
fn modules_are_sorted_and_hold_their_commands() -> Result<(), String> {
    /// Whether a second call gives the same list, then each module with
    /// its commands, sorted, under the module each names.
    fn step() -> Vec<String> {
        let modules = get_modules();
        let mut seen = vec![format!(
            "listed once: {}",
            std::ptr::eq(modules, get_modules())
        )];
        for module in modules.iter() {
            let commands = module.commands.iter();
            let mut commands: Vec<_> = commands
                .map(|c| format!("{}.{}", c.module, c.name))
                .collect();
            commands.sort();
            seen.push(format!("{}: {}", module.name, commands.join(" ")));
        }
        seen
    }
    sorted_and_holding_their_commands(step())
}

// [spec:drt:req:module.features+1/test]
#[tokio::test]
async fn a_build_has_the_modules_of_its_features() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let names: Vec<_> = get_modules().iter().map(|m| m.name).collect();
        let missing_module = load(json!({ "c": step("nope", "reverse", json!({})) }))
            .await
            .err()
            .unwrap();
        let missing_command = load(json!({ "c": step("example", "nope", json!({})) }))
            .await
            .err()
            .unwrap();
        vec![
            names.join(","),
            missing_module.to_string(),
            missing_command.to_string(),
        ]
    }
    matches_feature_modules(seen().await)
}

// [spec:drt:def:module.command+1/test]
// [spec:drt:req:module.register+2/test]
#[cfg(feature = "mod-divvun")]
#[tokio::test]
async fn a_registered_command_records_what_it_declares() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let suggest = command("divvun", "suggest");
        let suggest_args: Vec<_> = suggest.args.iter().map(|a| a.name).collect();
        let reverse = command("example", "reverse");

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
        vec![
            format!("{}.{}", suggest.module, suggest.name),
            suggest.returns.as_dr_type().into_owned(),
            format!("{:?}", suggest.kind),
            format!("{:?}", suggest.schema),
            format!("{:?}", suggest.config),
            format!(
                "shapes:{}:{}",
                suggest.shape.is_some(),
                suggest.config_shape.is_some()
            ),
            suggest_args.join(","),
            format!(
                "{:?}:{:?}:{:?}",
                reverse.kind, reverse.schema, reverse.config
            ),
            format!(
                "reverse shapes:{}:{}",
                reverse.shape.is_some(),
                reverse.config_shape.is_some()
            ),
            format!("reverse args empty:{}", reverse.args.is_empty()),
            format!("{:?}", defn.commands["a"].kind),
            format!("{:?}", defn.commands["b"].kind),
        ]
    }
    records_command_declaration(seen().await)
}

// [spec:drt:def:module.arg+3/test]
#[cfg(feature = "mod-divvun")]
#[tokio::test]
async fn arguments_are_declared_but_not_checked() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let declared = |module: &str, name: &str| -> String {
            let args: &[divvun_runtime::modules::Arg] = command(module, name).args;
            args.iter()
                .map(|a| format!("{}:{}:{}", a.name, a.ty.as_dr_type(), a.optional))
                .collect::<Vec<_>>()
                .join(",")
        };
        let speller_config = matches!(
            command("divvun", "cgspell").args[2].ty,
            Ty::Struct("SpellerConfig")
        );
        let undeclared = json!({ "nobody": { "type": "int", "value": 1 } });
        let bundle = load(json!({ "c": step("example", "reverse", undeclared) }))
            .await
            .expect("an argument no command declares is ignored");
        let handle = bundle.create(json!({})).await.unwrap();
        let mut stream = handle.forward(PipelineValue::String("ab".into())).await;
        let reversed = match stream.next().await {
            Some(Ok(PipelineValue::String(s))) => s,
            other => format!("{other:?}"),
        };
        vec![
            declared("divvun", "cgspell"),
            format!("speller_config:{speller_config}"),
            declared("cg3", "sentences"),
            reversed,
        ]
    }
    declares_without_checking_args(seen().await)
}

// [spec:drt:def:module.ty+3/test]
#[test]
fn each_type_has_its_tag() -> Result<(), String> {
    /// The tag of each type, then the type `runtime.forward` returns.
    fn step() -> Vec<String> {
        let types = [
            Ty::Path,
            Ty::String,
            Ty::Json,
            Ty::Bytes,
            Ty::Int,
            Ty::Bool,
            Ty::ArrayString,
            Ty::ArrayBytes,
            Ty::MapPath,
            Ty::MapString,
            Ty::MapBytes,
            Ty::Struct("SuggestConfig"),
            Ty::Any,
        ];
        let mut tags: Vec<String> = types
            .iter()
            .map(|ty| ty.as_dr_type().into_owned())
            .collect();
        tags.push(format!("{:?}", command("runtime", "forward").returns));
        tags
    }
    tags_each_type(step())
}

// [spec:drt:def:module.struct/test]
#[cfg(feature = "mod-divvun")]
#[test]
fn structs_declare_their_fields_as_typescript() -> Result<(), String> {
    /// Each struct's module and name, marked when it has no shape, then
    /// its fields as TypeScript declares them.
    fn step() -> Vec<Vec<String>> {
        let mut structs = Vec::new();
        for name in [
            "GrammarErr",
            "GrammarOutput",
            "SuggestConfig",
            "Vislcg3Config",
        ] {
            let def = get_structs().find(|s| s.name == name).unwrap();
            let shaped = if def.shape.is_some() {
                ""
            } else {
                " (no shape)"
            };
            let mut declared = vec![format!("{}.{}{shaped}", def.module, def.name)];
            for f in def.fields {
                let optional = if f.optional { "?" } else { "" };
                declared.push(format!("{}{optional}: {}", f.name, f.ty));
            }
            structs.push(declared);
        }
        structs
    }
    declares_the_fields(step())
}

// [spec:drt:def:module.error/test]
#[test]
fn errors_give_their_message_and_location_as_help() -> Result<(), String> {
    fn step() -> Vec<String> {
        let io = std::io::Error::other("disk on fire");
        let wrapped = Error::wrap(io).at_file("m.bin");
        let errors = [
            Error::msg("bad"),
            Error::msg("bad").at_file("assets/m.hfst"),
            (Error::msg("bad").at_file("pipeline.json")).at_path("/commands/t"),
            Error::msg("bad").at("pipeline.json", "/commands/t/args/x"),
            wrapped.clone(),
        ];
        let mut seen = Vec::new();
        for error in &errors {
            let help = error.help().map(|h| h.to_string());
            seen.push(format!("{error}, {}", help.as_deref().unwrap_or("no help")));
        }
        seen
    }
    help_gives_each_location(step())
}

// [spec:drt:req:module.error.location+1/test]
#[cfg(feature = "mod-cg3")]
#[tokio::test]
async fn a_build_error_is_located_at_its_command() -> Result<(), String> {
    /// The help of errors put in command `t`, then of loading `cg3.streamcmd`
    /// with no key and with one that is not a string.
    async fn helps() -> Vec<String> {
        let errors = [
            Error::msg("x").in_command("t"),
            (Error::msg("x").at("pipeline.json", "/args/m")).in_command("t"),
            Error::msg("x").at("m.hfst", "/0").in_command("t"),
        ];
        let mut helps: Vec<String> = errors
            .iter()
            .map(|e| e.help().unwrap().to_string())
            .collect();
        for key in [json!({}), json!({ "key": { "type": "int", "value": 1 } })] {
            let error = load(json!({ "sc": step("cg3", "streamcmd", key) }))
                .await
                .err()
                .unwrap();
            helps.push(error.help().unwrap().to_string());
        }
        helps
    }
    locates_each_at_its_command(helps().await)
}

// [spec:drt:req:module.init/test]
#[tokio::test]
async fn commands_are_built_once_from_their_arguments() -> Result<(), String> {
    async fn seen() -> Vec<String> {
        let tag = |t: &str| json!({ "type": "string", "value": t });
        let commands = json!({
            "a": step("probe", "count", json!({ "tag": tag("init"), "x": tag("1") })),
            "b": step("probe", "count", json!({ "tag": tag("init") }))
        });
        let bundle = load(commands).await.unwrap();
        let mut seen = vec![format!("{:?}", built("init"))];
        for _ in 0..2 {
            let handle = bundle.create(json!({})).await.unwrap();
            let mut stream = handle.forward(PipelineValue::String("v".into())).await;
            seen.push(match stream.next().await {
                Some(Ok(PipelineValue::String(s))) => s,
                other => format!("{other:?}"),
            });
        }
        seen.push(format!("count:{}", built("init").len()));

        let init: InitFn = command("probe", "count").init;
        let args = serde_json::from_value(json!({ "tag": tag("direct") })).unwrap();
        let direct = init(Arc::clone(bundle.context()), args).await.unwrap();
        seen.push(direct.name().to_string());
        seen.push(format!("{:?}", built("direct")));
        seen
    }
    builds_commands_once(seen().await)
}

fn matches_feature_modules(seen: Vec<String>) -> Result<(), String> {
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
    let want = [
        expected.join(","),
        "Module nope not found".to_string(),
        "Module example, command nope not found".to_string(),
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

#[cfg(feature = "mod-divvun")]
fn records_command_declaration(seen: Vec<String>) -> Result<(), String> {
    let [
        suggest_name,
        returns,
        kind,
        schema,
        config,
        shapes,
        args,
        rev_meta,
        rev_shapes,
        rev_empty,
        a_kind,
        b_kind,
    ] = seen.as_slice()
    else {
        return Err(format!("{seen:?}"));
    };
    if (suggest_name.as_str(), returns.as_str(), args.as_str())
        != ("divvun.suggest", "json", "model_path")
    {
        return Err(format!("suggest: {suggest_name} -> {returns} ({args})"));
    }
    if (
        kind.as_str(),
        schema.as_str(),
        config.as_str(),
        shapes.as_str(),
    ) != (
        "Some(\"suggest\")",
        "Some(\"GrammarOutput\")",
        "Some(\"SuggestConfig\")",
        "shapes:true:true",
    ) {
        return Err(format!(
            "suggest metadata: {kind} {schema} {config} {shapes}"
        ));
    }
    if (rev_meta.as_str(), rev_shapes.as_str(), rev_empty.as_str())
        != (
            "None:None:None",
            "reverse shapes:true:false",
            "reverse args empty:true",
        )
    {
        return Err(format!("reverse: {rev_meta} {rev_shapes} {rev_empty}"));
    }
    if (a_kind.as_str(), b_kind.as_str()) != ("Some(\"mine\")", "Some(\"cg3\")") {
        return Err(format!("streamcmd kinds: {a_kind} {b_kind}"));
    }
    Ok(())
}

#[cfg(feature = "mod-divvun")]
fn declares_without_checking_args(seen: Vec<String>) -> Result<(), String> {
    let [cgspell, speller_config, sentences, reversed] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if cgspell
        != "err_model_path:path:false,acc_model_path:path:false,config:SpellerConfig:true,check_first:bool:true"
    {
        return Err(format!("cgspell args: {cgspell}"));
    }
    if speller_config != "speller_config:true" || sentences != "mode:string:true" {
        return Err(format!("{speller_config} / {sentences}"));
    }
    if reversed != "ba" {
        return Err(format!("reverse gave {reversed:?}"));
    }
    Ok(())
}

fn builds_commands_once(seen: Vec<String>) -> Result<(), String> {
    let [initial, first, second, count, direct_name, direct_built] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if initial != "[[\"tag\", \"x\"], [\"tag\"]]" || count != "count:2" {
        return Err(format!("built: {initial}, {count}"));
    }
    if first != "v" || second != "v" {
        return Err(format!("handles gave {first:?} and {second:?}"));
    }
    if direct_name != "probe::count" || direct_built != "[[\"tag\"]]" {
        return Err(format!("direct init: {direct_name} {direct_built}"));
    }
    Ok(())
}

fn sorted_and_holding_their_commands(seen: Vec<String>) -> Result<(), String> {
    let Some((once, modules)) = seen.split_first() else {
        return Err("nothing listed".into());
    };
    if once != "listed once: true" {
        return Err(once.clone());
    }
    let names: Vec<&str> = modules.iter().filter_map(|m| m.split(':').next()).collect();
    if !names.windows(2).all(|pair| pair[0] < pair[1]) {
        return Err(format!("not sorted and unique: {names:?}"));
    }
    for module in modules {
        let Some((name, commands)) = module.split_once(": ") else {
            return Err(format!("{module} holds no command"));
        };
        if !commands
            .split(' ')
            .all(|c| c.starts_with(&format!("{name}.")))
        {
            return Err(format!("{module} holds another module's command"));
        }
    }
    for want in [
        "example: example.reverse example.upper",
        "probe: probe.count",
    ] {
        if !modules.iter().any(|m| m == want) {
            return Err(format!("no {want} in {modules:?}"));
        }
    }
    Ok(())
}

fn tags_each_type(tags: Vec<String>) -> Result<(), String> {
    let want = [
        "path",
        "string",
        "json",
        "bytes",
        "int",
        "bool",
        "[string]",
        "[bytes]",
        "{path}",
        "{string}",
        "{bytes}",
        "SuggestConfig",
        "any",
        "Any",
    ];
    if tags == want {
        Ok(())
    } else {
        Err(format!("{tags:?}"))
    }
}

fn declares_the_fields(structs: Vec<Vec<String>>) -> Result<(), String> {
    let [err, output, config, cg3] = structs.as_slice() else {
        return Err(format!("{structs:?}"));
    };
    let err_fields = ["divvun.GrammarErr", "form: string", "start: number"];
    if !err.starts_with(&err_fields.map(String::from))
        || err.last().map(String::as_str) != Some("suggestions: string[]")
    {
        return Err(format!("{err:?}"));
    }
    if output.first().map(String::as_str) != Some("divvun.GrammarOutput")
        || !output.iter().any(|f| f == "errors: GrammarErr[]")
    {
        return Err(format!("{output:?}"));
    }
    if config.first().map(String::as_str) != Some("divvun.SuggestConfig")
        || !config.iter().any(|f| f == "locales?: string[]")
    {
        return Err(format!("{config:?}"));
    }
    if cg3 != &["cg3.Vislcg3Config", "trace?: boolean"] {
        return Err(format!("{cg3:?}"));
    }
    Ok(())
}

fn help_gives_each_location(seen: Vec<String>) -> Result<(), String> {
    let want = [
        "bad, no help",
        "bad, at assets/m.hfst",
        "bad, at pipeline.json:/commands/t",
        "bad, at pipeline.json:/commands/t/args/x",
        "disk on fire, at m.bin",
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("{seen:#?}"))
    }
}

fn locates_each_at_its_command(helps: Vec<String>) -> Result<(), String> {
    let want = [
        "at pipeline.json:/commands/t",
        "at pipeline.json:/commands/t/args/m",
        "at m.hfst:/0",
        "at pipeline.json:/commands/sc/args/key",
        "at pipeline.json:/commands/sc/args/key",
    ];
    if helps == want {
        Ok(())
    } else {
        Err(format!("{helps:#?}"))
    }
}
