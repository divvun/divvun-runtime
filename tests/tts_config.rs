#![cfg(feature = "mod-speech")]

use divvun_runtime::modules::get_modules;

// [spec:drt:req:speech.tts-config/test]
#[test]
fn tts_config_is_optional_and_documented_unused() -> Result<(), String> {
    fn step() -> Vec<String> {
        let tts = get_modules()
            .iter()
            .filter(|module| module.name == "speech")
            .flat_map(|module| module.commands)
            .find(|command| command.name == "tts")
            .expect("speech.tts is registered");
        let config = tts
            .args
            .iter()
            .find(|arg| arg.name == "config")
            .expect("it takes a config");

        let dir = tempfile::tempdir().unwrap();
        divvun_runtime::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("speech.ts")).unwrap();
        let options = ts
            .split("export interface TtsOptions {")
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .expect("speech.ts declares TtsOptions");
        vec![
            format!("optional: {}", config.optional),
            options.to_string(),
        ]
    }
    config_is_optional_and_unused(step())
}

fn config_is_optional_and_unused(seen: Vec<String>) -> Result<(), String> {
    let [optional, options] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if optional != "optional: true" {
        return Err("config is declared required".into());
    }
    let Some((doc, declaration)) = options.split_once("    config?: any;") else {
        return Err(format!("TtsOptions declares config optional: {options}"));
    };
    let doc = doc.lines().last().unwrap_or_default();
    if !doc.contains("unused") {
        return Err(format!("config's JSDoc is {doc:?}"));
    }
    if declaration.contains("config") {
        return Err(options.clone());
    }
    Ok(())
}
