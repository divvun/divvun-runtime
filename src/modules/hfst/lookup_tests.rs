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
fn lookup_obeys_flags_and_splits_them_off() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let transducer = AnyTransducer::OlW(from_att(FLAGGED));
        Vec::from([
            lookup_tags(&transducer, "ab", false),
            lookup_tags(&transducer, "ab", true),
            lookup_tags(&transducer, "c", false),
        ])
    }
    fn assert(found: Vec<Vec<String>>) -> Result<(), String> {
        let want: [&[&str]; 3] = [&["xy"], &["@P.F.ON@@R.F.ON@"], &[]];
        if found == want {
            Ok(())
        } else {
            Err(format!("looked up {found:?}, not {want:?}"))
        }
    }
    assert(step())
}

fn shares_and_names_what_fails(seen: Vec<String>) -> Result<(), String> {
    let refused = |shown: &str, name: &str| shown.starts_with("error: ") && shown.contains(name);
    match seen.as_slice() {
        [shared, found, junk, absent]
            if shared == "one transducer"
                && found == r#"ab: ["xy"]"#
                && refused(junk, "junk.hfstol")
                && refused(absent, "absent.hfstol") =>
        {
            Ok(())
        }
        _ => Err(format!("saw {seen:?}")),
    }
}

// [spec:drt:req:hfst.lookup/test]
#[tokio::test(flavor = "multi_thread")]
async fn commands_over_one_file_share_its_transducer() -> Result<(), String> {
    /// Whether two loads of one file give one transducer, what it gives for
    /// `ab`, then what loading a file that is no transducer and one that is
    /// missing gives.
    async fn step() -> Vec<String> {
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
        let shared = if Arc::ptr_eq(&first, &second) {
            "one transducer"
        } else {
            "two transducers"
        };
        let mut seen = vec![
            shared.to_string(),
            format!("ab: {:?}", lookup_tags(&first, "ab", false)),
        ];
        for name in ["junk.hfstol", "absent.hfstol"] {
            seen.push(match load_lookup(&context, name).await {
                Ok(_) => format!("{name} loaded"),
                Err(error) => {
                    let help = miette::Diagnostic::help(&error).map(|h| h.to_string());
                    format!("error: {error} {}", help.unwrap_or_default())
                }
            });
        }
        seen
    }
    shares_and_names_what_fails(step().await)
}
