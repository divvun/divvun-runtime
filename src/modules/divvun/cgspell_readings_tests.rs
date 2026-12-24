use divvun_fst::speller::suggestion::Suggestion;

use super::cgspell::{TagSymbols, print_readings};

/// Tags as a Giella acceptor stores them: the leading space is part of the
/// symbol.
fn tags() -> TagSymbols {
    TagSymbols::new([
        "@_EPSILON_SYMBOL_@",
        " N",
        " V",
        " IV",
        " Sg",
        " Nom",
        " Acc",
        " Sem/Hum",
        " Sem/Lang",
        " NomAg",
        "+N",
        "+Sg",
        "+Nom",
        "a",
        "b",
        " ",
    ])
}

fn sugg(value: &str, weight: f32) -> Suggestion {
    Suggestion::new(value.into(), divvun_fst::types::Weight(weight), None)
}

fn lemma_then_tags((lemma, tags): (&str, Vec<&str>)) -> Vec<String> {
    std::iter::once(lemma)
        .chain(tags)
        .map(String::from)
        .collect()
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn splits_lemma_from_tags() -> Result<(), String> {
    fn step() -> Vec<String> {
        lemma_then_tags(tags().split_lemma("boahtti N NomAg Sem/Hum Sg Acc"))
    }
    fn assert(split: Vec<String>) -> Result<(), String> {
        if split == ["boahtti", " N", " NomAg", " Sem/Hum", " Sg", " Acc"] {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn keeps_multiword_lemma_intact() -> Result<(), String> {
    fn step() -> Vec<String> {
        lemma_then_tags(tags().split_lemma("Divvun speller for Northern Sami"))
    }
    // #50: " N" is a tag, but the space before "Northern" is literal, so the
    // tail has to fail to parse as tags and stay part of the lemma.
    fn assert(split: Vec<String>) -> Result<(), String> {
        if split == ["Divvun speller for Northern Sami"] {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn splits_multiword_lemma_from_its_tags() -> Result<(), String> {
    fn step() -> Vec<String> {
        lemma_then_tags(tags().split_lemma("Northern Sami N Sem/Lang Sg Nom"))
    }
    fn assert(split: Vec<String>) -> Result<(), String> {
        if split == ["Northern Sami", " N", " Sem/Lang", " Sg", " Nom"] {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn handles_tags_without_a_leading_space() -> Result<(), String> {
    fn step() -> Vec<String> {
        lemma_then_tags(tags().split_lemma("viessu+N+Sg+Nom"))
    }
    fn assert(split: Vec<String>) -> Result<(), String> {
        if split == ["viessu", "+N", "+Sg", "+Nom"] {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn treats_everything_as_lemma_without_a_symbol_table() -> Result<(), String> {
    fn step() -> Vec<String> {
        lemma_then_tags(TagSymbols::new(["a", "b"]).split_lemma("Built using HFST 3.17.1"))
    }
    fn assert(split: Vec<String>) -> Result<(), String> {
        if split == ["Built using HFST 3.17.1"] {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn keeps_letters_of_several_characters_in_the_lemma() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let tags = TagSymbols::new(["к", "е\u{304}", "a", "ng", " N", " Sg"]);
        ["ке\u{304}", "ке\u{304} N Sg", "aang", "aang N"]
            .map(|analysis| lemma_then_tags(tags.split_lemma(analysis)))
            .into()
    }
    fn assert(split: Vec<Vec<String>>) -> Result<(), String> {
        let want: [&[&str]; 4] = [
            &["ке\u{304}"],
            &["ке\u{304}", " N", " Sg"],
            &["aang"],
            &["aang", " N"],
        ];
        if split == want {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn splits_on_multibyte_boundaries() -> Result<(), String> {
    fn step() -> Vec<String> {
        lemma_then_tags(tags().split_lemma("sámegiella N Sem/Lang Sg Nom"))
    }
    fn assert(split: Vec<String>) -> Result<(), String> {
        if split == ["sámegiella", " N", " Sem/Lang", " Sg", " Nom"] {
            Ok(())
        } else {
            Err(format!("split into {split:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn prints_reading_with_multiword_lemma() -> Result<(), String> {
    fn step() -> String {
        let form = sugg("Divvun speller for Northern Sami", 1.0);
        let analyses = [form.clone()];
        print_readings(&analyses, &form, &tags())
    }
    fn assert(printed: String) -> Result<(), String> {
        let want = "\t\"Divvun speller for Northern Sami\" <W:1> <WA:1> <spelled> \
                    \"Divvun speller for Northern Sami\"S\n";
        if printed == want {
            Ok(())
        } else {
            Err(format!("printed {printed:?}, not {want:?}"))
        }
    }
    assert(step())
}

// [spec:drt:req:divvun.cgspell.readings+1/test]
#[test]
fn prints_subreadings_deepest_first() -> Result<(), String> {
    fn step() -> String {
        let form = sugg("boazodoallu", 2.0);
        let analyses = [sugg("boazu N Sg Nom#doallu N Sg Nom", 3.0)];
        print_readings(&analyses, &form, &tags())
    }
    fn assert(printed: String) -> Result<(), String> {
        let want = "\t\"doallu\" N Sg Nom <W:2> <WA:3> <spelled> \"boazodoallu\"S\n\
                    \t\t\"boazu\" N Sg Nom\n";
        if printed == want {
            Ok(())
        } else {
            Err(format!("printed {printed:?}, not {want:?}"))
        }
    }
    assert(step())
}
