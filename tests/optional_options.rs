#![cfg(feature = "mod-cg3")]

use divvun_runtime::modules::get_modules;

// [spec:drt:req:ts-api.command-fn.optional-options/test]
#[test]
fn options_none_must_give_can_be_left_out() {
    let dir = tempfile::tempdir().unwrap();
    divvun_runtime::ts::generate(dir.path()).unwrap();

    let cg3 = std::fs::read_to_string(dir.path().join("cg3.ts")).unwrap();
    for signature in [
        "export function sentences(id: string, input: PipelineValue, options?: SentencesOptions): Command;",
        "export function sentences(input: PipelineValue, options?: SentencesOptions): Command;",
        "const options: SentencesOptions = (hasId ? arg3 : arg2 as SentencesOptions | undefined) ?? {};",
    ] {
        assert!(cg3.contains(signature), "cg3.ts lacks {signature}");
    }

    for module in get_modules().iter() {
        let ts = std::fs::read_to_string(dir.path().join(format!("{}.ts", module.name))).unwrap();
        for command in module.commands.iter().filter(|c| !c.args.is_empty()) {
            let marker = if command.args.iter().all(|a| a.optional) {
                "?"
            } else {
                ""
            };
            let options = format!(
                "{}{}Options",
                command.name[..1].to_uppercase(),
                &command.name[1..]
            );
            let overload = format!(
                "export function {}(input: PipelineValue, options{marker}: {options}): Command;",
                command.name
            );
            assert!(
                ts.contains(&overload),
                "{}.ts lacks {overload}",
                module.name
            );
        }
    }
}
