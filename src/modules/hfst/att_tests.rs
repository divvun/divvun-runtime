//! Transducers for tests, built from AT&T text.

use std::path::Path;

use hfst::{
    hfst_data_types::ImplementationType,
    hfst_output_stream::HfstOutputStream,
    hfst_transducer::{AnyTransducer, HfstTransducer},
    transducer::Transducer,
};

/// The weighted optimized-lookup transducer `att` describes, in AT&T format
/// with `@0@` for epsilon.
pub fn from_att(att: &str) -> HfstTransducer<Transducer> {
    HfstTransducer::<Transducer>::read_in_att_format_file(&mut att.as_bytes(), "@0@", false)
        .unwrap()
}

/// Writes the transducer `att` describes to `path` as an HFST
/// optimized-lookup file, the format the runtime loads models in.
pub fn write_hfstol(path: &Path, att: &str) {
    let mut out = HfstOutputStream::new_filename(
        path.to_str().unwrap(),
        ImplementationType::HFST_OLW_TYPE,
        true,
    )
    .unwrap();
    out.write(&from_att(att)).unwrap();
    out.close();
}

/// Writes the error model `att` describes to `path` as a DHFST file.
#[cfg(all(feature = "mod-divvun", feature = "fs"))]
pub fn write_dhfst(path: &Path, att: &str) {
    use divvun_fst::transducer::dhfst::writer::{SourceModel, WriteOptions, write};
    use divvun_fst::transducer::{Transducer as _, hfst::HfstTransducer};

    write_hfstol(path, att);
    let model = HfstTransducer::from_bytes(&std::fs::read(path).unwrap(), path).unwrap();
    let symbols = model.alphabet().key_table().iter();
    let mut symbols: Vec<String> = symbols.map(|symbol| symbol.to_string()).collect();
    symbols[0] = "@_EPSILON_SYMBOL_@".into();
    let model = SourceModel::from_transducer(&model, symbols).unwrap();
    let written = write(&model, &WriteOptions::default()).unwrap();
    std::fs::write(path, written.bytes).unwrap();
}

#[test]
fn att_text_gives_its_pairs_to_lookup() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("ab.hfstol");
    let att = "0\t1\ta\tc\t0\n1\t2\tb\t@0@\t0\n2\t0\n0\t3\tb\td\t0\n3\t0\n";
    write_hfstol(&path, att);
    let mut bytes = std::io::Cursor::new(std::fs::read(&path).unwrap());
    let written = hfst::hfst_input_stream::HfstInputStream::read_from(&mut bytes)
        .unwrap()
        .read()
        .unwrap();

    for transducer in [AnyTransducer::OlW(from_att(att)), written] {
        assert_eq!(super::lookup_tags(&transducer, "ab", false), ["c"]);
        assert_eq!(super::lookup_tags(&transducer, "b", false), ["d"]);
        assert!(super::lookup_tags(&transducer, "a", false).is_empty());
    }
}
