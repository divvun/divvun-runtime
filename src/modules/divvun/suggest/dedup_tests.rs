use super::dedup_keep_first;

fn v(items: &[&str]) -> Vec<String> {
    items.iter().map(|s| s.to_string()).collect()
}

// [spec:drt:req:divvun.suggest.suggestions+1/test]
#[test]
fn drops_non_adjacent_repeats() -> Result<(), String> {
    fn step() -> Vec<String> {
        // The real shape: two analysis groups of one lemma generate the same
        // form with a third form between them. Vec::dedup keeps both.
        let mut items = v(&["háliidat", "háliidit", "háliidedjet", "háliidit"]);
        dedup_keep_first(&mut items);
        items
    }
    fn assert(items: Vec<String>) -> Result<(), String> {
        if items == ["háliidat", "háliidit", "háliidedjet"] {
            Ok(())
        } else {
            Err(format!("kept {items:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.suggest.suggestions+1/test]
#[test]
fn keeps_first_occurrence_position() -> Result<(), String> {
    fn step() -> Vec<String> {
        let mut items = v(&["b", "a", "b", "c"]);
        dedup_keep_first(&mut items);
        items
    }
    fn assert(items: Vec<String>) -> Result<(), String> {
        if items == ["b", "a", "c"] {
            Ok(())
        } else {
            Err(format!("kept {items:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.suggest.suggestions+1/test]
#[test]
fn leaves_a_list_without_repeats_alone() -> Result<(), String> {
    fn step() -> Vec<String> {
        let mut items = v(&["a", "b", "c"]);
        dedup_keep_first(&mut items);
        items
    }
    fn assert(items: Vec<String>) -> Result<(), String> {
        if items == ["a", "b", "c"] {
            Ok(())
        } else {
            Err(format!("kept {items:?}"))
        }
    }
    assert(step())
}
