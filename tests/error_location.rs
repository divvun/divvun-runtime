//! Where `Error::in_command` places an error raised building a command.

use divvun_runtime::modules::Error;

fn help(error: Error) -> Option<String> {
    miette::Diagnostic::help(&error).map(|h| h.to_string())
}

// [spec:drt:req:module.error.asset-location/test]
#[test]
fn an_asset_error_stays_at_the_asset() {
    let asset = Error::msg("cannot read").at_file("assets/x.hfst");
    assert_eq!(
        help(asset.in_command("tok")).as_deref(),
        Some("at assets/x.hfst")
    );

    let arg = Error::msg("model_path missing").at("pipeline.json", "/args/model_path");
    assert_eq!(
        help(arg.in_command("tok")).as_deref(),
        Some("at pipeline.json:/commands/tok/args/model_path")
    );

    let bare = Error::msg("failed");
    assert_eq!(
        help(bare.in_command("tok")).as_deref(),
        Some("at pipeline.json:/commands/tok")
    );
}
