//! An unpacked bundle whose one command, `divvun.suggest`, takes a
//! configuration.

use std::path::Path;

use serde_json::json;

/// Writes an unpacked bundle to `dir` whose `suggest` step runs
/// `divvun.suggest` on its string entry, a CG-3 stream, with a generator that
/// generates nothing. Its configuration's `format` decides what it gives: the
/// JSON report, or with `"cg"` the stream.
pub fn suggest_bundle(dir: &Path) {
    use hfst::{
        hfst_data_types::ImplementationType, hfst_output_stream::HfstOutputStream,
        hfst_transducer::HfstTransducer, transducer::Transducer,
    };

    std::fs::create_dir_all(dir.join("assets")).unwrap();
    let generator = dir.join("assets/generator.hfstol");
    let empty =
        HfstTransducer::<Transducer>::read_in_att_format_file(&mut "0\n".as_bytes(), "@0@", false)
            .unwrap();
    let mut out = HfstOutputStream::new_filename(
        generator.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    out.write(&empty).unwrap();
    out.close();

    let definition = json!({
        "entry": { "value_type": "string" },
        "output": { "ref": "suggest" },
        "commands": {
            "suggest": {
                "module": "divvun",
                "command": "suggest",
                "args": { "model_path": { "type": "path", "value": "generator.hfstol" } },
                "input": { "ref": "#/entry" },
                "returns": "json"
            }
        }
    });
    std::fs::write(dir.join("pipeline.json"), definition.to_string()).unwrap();
}
