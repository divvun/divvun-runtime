#![cfg(feature = "mod-speech")]

use divvun_runtime::modules::get_modules;

// [spec:drt:req:speech.tts-config/test]
#[test]
fn tts_config_is_optional_and_documented_unused() {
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
    assert!(config.optional, "config is declared required");

    let dir = tempfile::tempdir().unwrap();
    divvun_runtime::ts::generate(dir.path()).unwrap();
    let ts = std::fs::read_to_string(dir.path().join("speech.ts")).unwrap();
    let options = ts
        .split("export interface TtsOptions {")
        .nth(1)
        .and_then(|rest| rest.split('}').next())
        .expect("speech.ts declares TtsOptions");
    let (doc, declaration) = options
        .split_once("    config?: TtsConfig;")
        .expect("TtsOptions declares config optional");
    let doc = doc.lines().last().unwrap_or_default();
    assert!(doc.contains("unused"), "config's JSDoc is {doc:?}");
    assert!(!declaration.contains("config"), "{options}");
}
