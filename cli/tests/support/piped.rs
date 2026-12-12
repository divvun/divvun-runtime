//! Standard input for a command run in the test's own process.

use std::io::{Seek, Write};

/// A file holding `input`, read from its start, to give a command run in the
/// test's process as a standard input that is not a terminal.
pub fn piped(input: &[u8]) -> std::fs::File {
    let mut file = tempfile::tempfile().unwrap();
    file.write_all(input).unwrap();
    file.rewind().unwrap();
    file
}
