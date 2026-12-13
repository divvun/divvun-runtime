#![cfg(feature = "mod-cg3")]

use divvun_runtime::modules::get_modules;

// [spec:drt:req:cg3.sentences-mode-optional/test]
#[test]
fn sentences_mode_is_optional_in_typescript_too() -> Result<(), String> {
    fn step() -> Vec<String> {
        let sentences = get_modules()
            .iter()
            .filter(|module| module.name == "cg3")
            .flat_map(|module| module.commands)
            .find(|command| command.name == "sentences")
            .expect("cg3.sentences is registered");
        let mode = sentences
            .args
            .iter()
            .find(|arg| arg.name == "mode")
            .expect("it takes a mode");

        let dir = tempfile::tempdir().unwrap();
        divvun_runtime::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("cg3.ts")).unwrap();
        let options = ts
            .split("export interface SentencesOptions {")
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .expect("cg3.ts declares SentencesOptions");
        vec![format!("optional: {}", mode.optional), options.to_string()]
    }
    mode_is_optional_in_both(step())
}

fn mode_is_optional_in_both(seen: Vec<String>) -> Result<(), String> {
    let [optional, options] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if optional != "optional: true" {
        return Err("mode is declared required".into());
    }
    if !options.contains("    mode?: string;") {
        return Err(options.clone());
    }
    Ok(())
}
