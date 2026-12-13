// The context these tests read their bundle through is a directory.
#![cfg(feature = "fs")]

use super::test_support::plain_report;

/// A cohort whose readings suggest `viesut` at weight 9 and `viessu` at
/// weight 1, in that order, each tagged `extra` besides.
fn weighted(extra: &str) -> String {
    format!(
        "\"<viesu>\"\n\
         \t\"viesut\" N <W:9.0> {extra} \"viesut\"S SUGGESTWF &typo\n\
         \t\"viessu\" N <W:1.0> {extra} \"viessu\"S SUGGESTWF &typo\n"
    )
}

fn ordered_by_speller_weights_only(seen: Vec<Vec<Vec<String>>>) -> Result<(), String> {
    let want = vec![
        vec![vec!["viessu".to_string(), "viesut".to_string()]],
        vec![vec!["viesut".to_string(), "viessu".to_string()]],
    ];
    if seen == want {
        Ok(())
    } else {
        Err(format!("got {seen:?}, want {want:?}"))
    }
}

// [spec:drt:req:divvun.suggest.weights/test]
#[tokio::test]
async fn only_the_spellers_weights_order_suggestions() -> Result<(), String> {
    async fn step() -> Vec<Vec<Vec<String>>> {
        let mut out = Vec::new();
        for extra in ["<WA:1.0> <spelled>", "@N"] {
            let report = plain_report(&weighted(extra), None).await;
            out.push(report.errors.into_iter().map(|e| e.suggestions).collect());
        }
        out
    }
    ordered_by_speller_weights_only(step().await)
}
