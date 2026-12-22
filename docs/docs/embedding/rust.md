+++
order 1
+++

# Rust

The runtime is the `divvun-runtime` crate. Its default features enable
every module (`all-mods`), the C ABI (`ffi`), and bundles on the file
system (`fs`); an app that needs fewer leaves the defaults off:

```toml
[dependencies]
divvun-runtime = { git = "https://github.com/divvun/divvun-runtime", default-features = false, features = ["mod-divvun", "fs"] }
```

Each module is a feature: `mod-hfst`, `mod-cg3`, `mod-divvun` (which takes
both), `mod-speech`, `mod-ssml` and `mod-jq`; the `runtime` module, whose
`forward` runs its input through another bundle's pipeline, comes with
`fs`. A pipeline whose bundle names a module the build lacks does not
load.

```rust
use divvun_runtime::{bundle::Bundle, modules::PipelineValue};
use futures_util::StreamExt;
use serde_json::json;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let bundle = Bundle::from_bundle("se.drb").await?;
    let pipeline = bundle.create(json!({})).await?;

    let input = PipelineValue::String("Mun leat dás.".into());
    let mut output = pipeline.forward(input).await;
    while let Some(value) = output.next().await {
        match value? {
            PipelineValue::String(text) => println!("{text}"),
            other => println!("{other}"),
        }
    }
    Ok(())
}
```

- `Bundle::from_bundle` loads a `.drb`, `Bundle::from_path` an unpacked
  bundle directory, and `Bundle::from_bytes` a `.drb` held in memory,
  which is how a build without the `fs` feature loads one. The `_named`
  variants load a pipeline other than the default.
  `Bundle::from_embedded_bundle` reads a `.drb` in place inside another box
  archive, such as a package's. A command's path
  arguments name files within the bundle's assets: one that leaves them,
  or an `@` path outside a development pipeline, fails the load.
- `Bundle::create` starts the pipeline, a `PipelineHandle`, with each
  command's configuration by the command's name.
- `PipelineHandle::forward` takes `&self` and returns a stream of the
  values the pipeline gives for that input. An input that is not of the
  type the pipeline's entry takes (`string`, `bytes` or `json`) fails, the
  stream giving one error. Inputs may overlap, each
  stream gets its own input's values, and dropping a stream before it
  ends cancels its input. With `MAX_INPUTS_IN_FLIGHT` (16) inputs in
  flight, `forward` waits until the stream of one of them ends or is
  dropped. `PipelineHandle::cancel` cancels every input in flight, and
  `PipelineHandle::forward_latest` runs an input in place of every one given
  before it.

The runtime runs on Tokio, so it is driven from a Tokio runtime.
