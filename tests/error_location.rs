//! Where `Error::in_command` places an error raised building a command.

use divvun_runtime::modules::Error;

fn help(error: Error) -> Option<String> {
    miette::Diagnostic::help(&error).map(|h| h.to_string())
}

/// The helps of an asset's error, an argument's and one with no location,
/// each placed in the command `tok`.
fn only_pipeline_json_is_placed(helps: Vec<Option<String>>) -> Result<(), String> {
    let want = [
        "at assets/x.hfst",
        "at pipeline.json:/commands/tok/args/model_path",
        "at pipeline.json:/commands/tok",
    ]
    .map(|help| Some(help.to_string()));
    if helps == want {
        Ok(())
    } else {
        Err(format!("helps {helps:?}, not {want:?}"))
    }
}

// [spec:drt:req:module.error.asset-location/test]
#[test]
fn an_asset_error_stays_at_the_asset() -> Result<(), String> {
    fn step() -> Vec<Option<String>> {
        let asset = Error::msg("cannot read").at_file("assets/x.hfst");
        let arg = Error::msg("model_path missing").at("pipeline.json", "/args/model_path");
        let bare = Error::msg("failed");
        [asset, arg, bare]
            .into_iter()
            .map(|error| help(error.in_command("tok")))
            .collect()
    }
    only_pipeline_json_is_placed(step())
}
