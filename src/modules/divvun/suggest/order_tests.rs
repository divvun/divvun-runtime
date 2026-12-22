// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::plain_report;

fn by_end_then_start_then_tag(errors: Vec<String>) -> Result<(), String> {
    let want = [
        "a a", "b a", "c a", "d a", "e a", "f a", "wide b c", "k b c", "m b c", "l d",
    ];
    if errors == want {
        Ok(())
    } else {
        Err(format!("the errors were {errors:?}"))
    }
}

// [spec:drt:req:divvun.suggest.error-order/test]
#[tokio::test]
async fn errors_come_in_one_order() -> Result<(), String> {
    /// The tag and the form of each error of a cohort with six in two
    /// readings, of one whose error reaches over the next, of that one, which
    /// has two of its own, and of a last cohort.
    async fn step() -> Vec<String> {
        let stream = "\"<a>\"\n\t\"a\" N &d &b &f &a\n\t\"a\" V &c &e\n: \n\
                      \"<b>\"\n\t\"b\" N &wide ID:1 R:RIGHT:2\n: \n\
                      \"<c>\"\n\t\"c\" N &m &k co&wide ID:2\n: \n\
                      \"<d>\"\n\t\"d\" N &l\n";
        (plain_report(stream, None).await.errors.iter())
            .map(|error| format!("{} {}", error.error_id, error.form))
            .collect()
    }
    by_end_then_start_then_tag(step().await)
}
