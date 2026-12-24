use std::cell::Cell;

use hfst::dhfst_tokeniser_writer::{TokeniserOptions, write_archive};
use hfst::hfst_data_types::ImplementationType;
use hfst::hfst_output_stream::HfstOutputStream;
use hfst::tools::pmatch2fst::{Pmatch2FstOptions, compile_ruleset, write_ruleset};

use super::*;

/// The archive the pmatch2fst script `script` compiles to.
fn compiled(script: &str) -> Vec<u8> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("tok.pmhfst");
    let mut compiler = Pmatch2FstOptions::default().compiler();
    let mut definitions = compile_ruleset(&mut compiler, script).expect("the script compiles");
    let kind = ImplementationType::HFST_OLW_TYPE;
    let mut out = HfstOutputStream::new_filename(path.to_str().unwrap(), kind, true).unwrap();
    write_ruleset(&mut definitions, &mut out, false, &mut std::io::sink()).unwrap();
    out.close();
    std::fs::read(path).unwrap()
}

fn holds_two_lines(stream: String) -> Result<(), String> {
    let line = "\"<cat>\"\n\t\"cat\"+N <W:0.0>\n:\\n\n";
    if stream == line.repeat(2) {
        Ok(())
    } else {
        Err(format!("the stream was {stream:?}"))
    }
}

// [spec:drt:req:hfst.tokenize.abandoned/test]
#[test]
fn an_unawaited_text_is_tokenized_no_further() -> Result<(), String> {
    /// The stream of five lines when nobody waits for it after the second.
    fn step() -> String {
        let archive = compiled("Define TOP [ {cat} 0:%+N ] ;\n");
        let core = load_tokenizer_core(Archive::Memory(archive.into()), "tok.pmhfst").unwrap();
        let lines = Cell::new(0);
        let awaited = || lines.replace(lines.get() + 1) < 2;
        let mut container = tokenizer_run_state(core);
        let settings = giellacg_settings();
        stream::tokenize(
            &mut container,
            &settings,
            MAX_WORD_LENGTH,
            &"cat\n".repeat(5),
            &awaited,
        )
    }
    holds_two_lines(step())
}

// [spec:drt:req:hfst.tokenize.model+3/test]
#[test]
fn a_dhfst_tokenizer_answers_alike() -> Result<(), String> {
    fn step() -> String {
        let archive = compiled("Define TOP [ {cat} 0:%+N ] ;\n");
        let written = write_archive(archive, &TokeniserOptions::default()).unwrap();
        assert!(written.bytes.starts_with(b"DHFST"));
        let archive = Archive::Memory(written.bytes.into());
        let core = load_tokenizer_core(archive, "tok.pmhfst").unwrap();
        let mut container = tokenizer_run_state(core);
        let settings = giellacg_settings();
        let text = "cat\n".repeat(2);
        stream::tokenize(&mut container, &settings, MAX_WORD_LENGTH, &text, &|| true)
    }
    holds_two_lines(step())
}
