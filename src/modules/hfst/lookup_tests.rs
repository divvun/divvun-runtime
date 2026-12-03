use std::sync::Arc;

use super::att_tests::{from_att, write_hfstol};
use super::{load_lookup, lookup_tags};
use crate::modules::{Context, DataRef};
use hfst::hfst_transducer::AnyTransducer;

/// `ab` gives `xy` past a flag set and then required, and `c` gives nothing,
/// since the flag it requires is never set.
const FLAGGED: &str = "0\t1\ta\tx\t0\n\
                       1\t2\t@P.F.ON@\t@P.F.ON@\t0\n\
                       2\t3\t@R.F.ON@\t@R.F.ON@\t0\n\
                       3\t4\tb\ty\t0\n\
                       4\t0\n\
                       0\t5\t@R.F.ON@\t@R.F.ON@\t0\n\
                       5\t6\tc\tz\t0\n\
                       6\t0\n";

// [spec:drt:req:hfst.lookup/test]
#[test]
fn lookup_obeys_flags_and_splits_them_off() {
    let transducer = AnyTransducer::OlW(from_att(FLAGGED));
    assert_eq!(lookup_tags(&transducer, "ab", false), ["xy"]);
    assert_eq!(lookup_tags(&transducer, "ab", true), ["@P.F.ON@@R.F.ON@"]);
    assert!(lookup_tags(&transducer, "c", false).is_empty());
}

// [spec:drt:req:hfst.lookup/test]
#[tokio::test(flavor = "multi_thread")]
async fn commands_over_one_file_share_its_transducer() {
    let dir = tempfile::tempdir().unwrap();
    let assets = dir.path().join("assets");
    std::fs::create_dir_all(&assets).unwrap();
    write_hfstol(&assets.join("flagged.hfstol"), FLAGGED);
    std::fs::write(assets.join("junk.hfstol"), b"not a transducer").unwrap();
    let context = Context {
        data: DataRef::Path(dir.path().to_path_buf()),
        dev: false,
        base_path: None,
    };

    let first = load_lookup(&context, "flagged.hfstol").await.unwrap();
    let second = load_lookup(&context, "flagged.hfstol").await.unwrap();
    assert!(Arc::ptr_eq(&first, &second));
    assert_eq!(lookup_tags(&first, "ab", false), ["xy"]);

    for name in ["junk.hfstol", "absent.hfstol"] {
        let Err(error) = load_lookup(&context, name).await else {
            panic!("{name} loaded");
        };
        let help = miette::Diagnostic::help(&error).map(|h| h.to_string());
        let shown = format!("{error} {}", help.unwrap_or_default());
        assert!(shown.contains(name), "{shown}");
    }
}
