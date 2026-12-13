//! A command function whose every option is optional takes its options
//! optionally, as `generate_body` writes it.

use super::generate_body;
use crate::modules::get_modules;

// [spec:drt:req:ts-api.command-fn.optional-options/test]
#[test]
fn options_none_must_give_can_be_left_out() -> Result<(), String> {
    /// A module's TypeScript, and the name of each of its commands that
    /// takes arguments, with whether it can do without every one.
    struct Written {
        module: &'static str,
        ts: String,
        commands: Vec<(&'static str, bool)>,
    }
    fn step() -> Vec<Written> {
        let mut written = Vec::new();
        for module in get_modules().iter() {
            let commands = module.commands.iter().filter(|c| !c.args.is_empty());
            written.push(Written {
                module: module.name,
                ts: generate_body(module).expect("the module's TypeScript is written"),
                commands: commands
                    .map(|c| (c.name, c.args.iter().all(|a| a.optional)))
                    .collect(),
            });
        }
        written
    }
    fn assert(written: Vec<Written>) -> Result<(), String> {
        let sentences = [
            "export function sentences(id: string, input: PipelineValue, options?: SentencesOptions): Command;",
            "export function sentences(input: PipelineValue, options?: SentencesOptions): Command;",
            "const options: SentencesOptions = (hasId ? arg3 : arg2 as SentencesOptions | undefined) ?? {};",
        ];
        let mut cg3 = false;
        for Written {
            module,
            ts,
            commands,
        } in written
        {
            if module == "cg3" {
                cg3 = true;
                if let Some(missing) = sentences.iter().find(|s| !ts.contains(*s)) {
                    return Err(format!("cg3.ts lacks {missing}"));
                }
            }
            for (name, all_optional) in commands {
                let marker = if all_optional { "?" } else { "" };
                let options = format!("{}{}Options", name[..1].to_uppercase(), &name[1..]);
                let overload = format!(
                    "export function {name}(input: PipelineValue, options{marker}: {options}): Command;"
                );
                if !ts.contains(&overload) {
                    return Err(format!("{module}.ts lacks {overload}"));
                }
            }
        }
        if cg3 {
            Ok(())
        } else {
            Err("no cg3 module".into())
        }
    }
    assert(step())
}
