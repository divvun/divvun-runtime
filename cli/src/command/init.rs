use miette::IntoDiagnostic;

use crate::{
    cli::{InitArgs, SyncArgs},
    shell::Shell,
};

use super::sync::sync;

// [spec:drt:req:cli.sync+1]
pub async fn init(shell: &mut Shell, args: InitArgs) -> miette::Result<()> {
    sync(
        shell,
        SyncArgs {
            path: args.path.clone(),
        },
    )
    .await?;

    let cur_dir = args
        .path
        .unwrap_or_else(|| std::env::current_dir().unwrap());

    shell.status("Creating", "pipeline.ts").into_diagnostic()?;

    std::fs::write(cur_dir.join("pipeline.ts"), EXAMPLE_TS).into_diagnostic()?;

    Ok(())
}

// [spec:drt:req:cli.sync+1]
const EXAMPLE_TS: &str = r#"import { Command, StringEntry } from './.divvun-rt/mod.ts';
import * as example from './.divvun-rt/example.ts';

// Run `divvun-runtime run ./pipeline.ts "This is some input"` to see what it does.

export default function examplePipeline(entry: StringEntry): Command {
    let x = example.reverse(entry);
    x = example.upper(x);

    return x;
}
"#;
