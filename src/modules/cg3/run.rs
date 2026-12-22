//! A run of a grammar over a stream, which ends early once nobody waits for
//! what it gives.

use std::io::{BufRead as _, Cursor, Read, Seek, SeekFrom};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use ::cg3::embed::RunOptions;
use ::cg3::error::Cg3Error;
use ::cg3::format_converter::FormatConverter;
use ::cg3::grammar::Grammar;
use ::cg3::grammar_applicator::GrammarApplicator;
use ::cg3::options_parser::merge_grammar_options;

use super::{Applicator, forms};

impl Applicator {
    // [spec:drt:sem:cg3.vislcg3]
    /// Runs the grammar over `input`, a CG3 stream, and returns the stream as
    /// the grammar leaves it. Returns `None` if the engine fails, logging why,
    /// or its output is not UTF-8.
    pub fn run(&self, input: &str) -> Option<String> {
        self.run_while(input, &|| true)
    }

    // [spec:drt:sem:cg3.vislcg3]
    // [spec:drt:req:cg3.vislcg3.abandoned]
    /// As [`run`](Self::run), but reads no more of `input` once `awaited` says
    /// that nobody waits for what it gives.
    pub(crate) fn run_while(&self, input: &str, awaited: &dyn Fn() -> bool) -> Option<String> {
        match self.apply(Awaited::new(input, awaited)) {
            Ok(out) => Some(forms::after_grammar(input, String::from_utf8(out).ok()?)),
            Err(e) => {
                // The engine names the rule and input a runtime failure came
                // from; dropping the stream without saying why hides that.
                tracing::error!("CG-3 grammar failed on input: {e}");
                None
            }
        }
    }

    // [spec:drt:sem:cg3.vislcg3]
    /// What `CompiledGrammar::run` does, which takes its input whole, with an
    /// input that can end while the engine reads it. Each run is a fresh
    /// applicator over the shared core, so no run sees what another interned.
    fn apply(&self, mut stream: Awaited<'_>) -> Result<Vec<u8>, Cg3Error> {
        let core = self.grammar.core();
        let options = RunOptions {
            trace: self.trace.load(Ordering::SeqCst).then(String::new),
            ..Default::default()
        };
        let mut options = options.to_table();
        merge_grammar_options(&mut options, &core.cmdargs, &core.cmdargs_override, None);

        let mut engine = FormatConverter::new(GrammarApplicator::new(Grammar::default()))?;
        let applicator = engine.base_mut();
        applicator.grammar = Grammar::from_core(Arc::clone(core));
        applicator.set_grammar()?;
        applicator.set_options(&options)?;
        let mut output = Vec::new();
        engine.run_grammar_on_text(&mut stream, &mut output)?;
        Ok(output)
    }
}

/// A stream that ends at the first line that starts when nobody waits for what
/// is made of it.
pub(super) struct Awaited<'a> {
    stream: Cursor<&'a [u8]>,
    awaited: &'a dyn Fn() -> bool,
}

impl<'a> Awaited<'a> {
    // [spec:drt:req:cg3.vislcg3.abandoned]
    pub(super) fn new(stream: &'a str, awaited: &'a dyn Fn() -> bool) -> Self {
        Awaited {
            stream: Cursor::new(stream.as_bytes()),
            awaited,
        }
    }
}

impl Read for Awaited<'_> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        let read = self.stream.position() as usize;
        let starts_line = read == 0 || self.stream.get_ref().get(read - 1) == Some(&b'\n');
        if starts_line && !(self.awaited)() {
            return Ok(0);
        }
        let rest = self.stream.fill_buf()?;
        let line = rest.iter().position(|byte| *byte == b'\n');
        let line = line.map_or(rest.len(), |end| end + 1).min(buf.len());
        self.stream.read(&mut buf[..line])
    }
}

impl Seek for Awaited<'_> {
    fn seek(&mut self, to: SeekFrom) -> std::io::Result<u64> {
        self.stream.seek(to)
    }
}
