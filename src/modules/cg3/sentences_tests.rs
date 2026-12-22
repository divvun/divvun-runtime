use std::collections::BTreeMap;
use std::str::FromStr;

use super::*;

const SOUTH_SAMI: &str = "\"<Gïelejarngi>\"\n\t\"gïelejarnge\" N Sem/Plc Pl Gen <W:0.0> @>N #1->2 \"gïelejarngi\"phon\n: \n\"<darjomh>\"\n\t\"darjome\" N Sem/Feat Pl Nom <W:0.0> @SUBJ> #2->3 \"darjomh\"phon\n: \n\"<viehkiehtieh>\"\n\t\"viehkiehtidh\" <mv> V TV Ind Prs Pl3 <W:0.0> @FMV #3->0 \"viehkiehtieh\"phon\n: \n\"<saemien>\"\n\t\"saemien\" A Attr <W:0.0> @>N #4->5 \"saemien\"phon\n: \n\"<gïelem>\"\n\t\"gïele\" N Sem/Lang_Tool Sg Acc <W:0.0> @<OBJ #5->3 \"gïelem\"phon\n: \n\"<våajnoes>\"\n\t\"våajnoes\" Adv <W:0.0> @<ADVL #6->3 \"våajnoes\"phon\n: \n\"<darjodh>\"\n\t\"darjodh\" <mv> V TV Inf <W:0.0> @IMV #7->3 \"darjodh\"phon\n: \n\"<voengesne>\"\n\t\"voenge\" N Sem/Plc-abstr Sg Ine <W:0.0> @<ADVL #8->7 \"voengesne\"phon\n\"<.>\"\n\t\".\" CLB <W:0.0> #9->3 \".\"phon\n: \n\"<Gïelejarngh>\"\n\t\"gïelejarnge\" N Sem/Plc Pl Nom <W:0.0> @SUBJ> #1->5 \"gïelejarngh\"phon\n: \n\"<sijjen>\"\n\t\"sijjieh\" Pron Logo Pl3 Gen <W:0.0> @>N #2->3 \"sijjen\"phon\n: \n\"<gïeledajvh>\"\n\t\"gïeledajve\" N Sem/Plc Pl Nom <W:0.0> @SUBJ> #3->5 \"gïeledajvh\"phon\n: \n\"<våaroeminie>\"\n\t\"våarome\" N Sem/Semcon Ess <W:0.0> @ADVL> #4->5 \"våaroeminie\"phon\n: \n\"<utnieh>\"\n\t\"utnedh\" <mv> V <TH-Acc-Any><RO-Ess-Any> TV Ind Prs Pl3 <W:0.0> @FMV #5->0 \"utnieh\"phon\n\"<,>\"\n\t\",\" CLB <W:0.0> #6->7 \",\"phon\n: \n\"<jïh>\"\n\t\"jïh\" CC <W:0.0> @CNP #7->5 \"jïh\"phon\n: \n\"<råajvarimmiejgujmie>\"\n\t\"råajvarimmie\" N Sem/Act Pl Com NoUml <W:0.0> @<ADVL #8->5 \"råajvarimmiejgujmie\"phon\n: \n\"<nierhkieh>\"\n\t\"nïerhkedh\" <mv> V TV Ind Prs Pl3 Uml <W:0.0> @FMV #9->5 \"nierhkieh\"phon\n: \n\"<mah>\"\n\t\"mij\" Pron Interr Pl Nom <W:0.0> @SUBJ> #10->11 \"mah\"phon\n: \n\"<leah>\"\n\t\"lea\" <aux> V IV Ind Prs Pl3 <W:0.0> @FAUX #11->5 \"leah\"phon\n: \n\"<daerpiesvoetide>\"\n\t\"daerpiesvoete\" N Sem/Perc-phys Pl Acc <W:0.0> @OBJ> #12->13 \"daerpiesvoetide\"phon\n: \n\"<sjïehtedamme>\"\n\t\"sjïehtedidh\" v1 <mv> V TV PrfPrc <W:0.0> @IMV #13->11 \"sjïehtedamme\"phon\n: \n\"<dejnie>\"\n\t\"dïhte\" Pron Dem Pl Ine <W:0.0> @>N #14->16 \"dejnie\"phon\n: \n\"<ovmessie>\"\n\t\"ovmessie\" A Attr <W:0.0> @>N #15->16 \"ovmessie\"phon\n: \n\"<dajvine>\"\n\t\"dajve\" N Sem/Plc Pl Ine <W:0.0> @<ADVL #16->13 \"dajvine\"phon\n\"<?>\"\n\t\"?\" CLB <W:0.0> #17->5 \"?\"phon\n";

fn first_cohort<'a>(output: &'a Output<'a>) -> Cohort<'a> {
    (output.iter().filter_map(Result::ok))
        .find_map(|block| match block {
            Block::Cohort(cohort) => Some(cohort),
            Block::Escaped(..) | Block::StreamCmd(..) | Block::Text(..) => None,
        })
        .expect("cohort")
}

fn sentences_are(sentences: &[String], want: &[&str]) -> Result<(), String> {
    if sentences == want {
        Ok(())
    } else {
        Err(format!("got: {sentences:#?}\nwant: {want:#?}"))
    }
}

// [spec:drt:sem:cg3.sentences+1/test]
#[test]
fn south_sami_splits_into_two_sentences_surface() -> Result<(), String> {
    fn step() -> Vec<String> {
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(SOUTH_SAMI, SentenceMode::SurfaceForm, &breakers)
    }
    split_at_stop_and_question(step())
}

fn split_at_stop_and_question(sentences: Vec<String>) -> Result<(), String> {
    let [first, second] = sentences.as_slice() else {
        return Err(format!(
            "expected 2 sentences (split on . and ?), got: {sentences:#?}"
        ));
    };
    if !first.ends_with('.') {
        return Err(format!(
            "sentence 1 should retain its boundary '.', got: {first:?}"
        ));
    }
    if !second.ends_with('?') {
        return Err(format!(
            "sentence 2 should retain its boundary '?', got: {second:?}"
        ));
    }
    if !second.contains(',') {
        return Err(format!(
            "comma should be retained mid-sentence, not split on, got: {second:?}"
        ));
    }
    Ok(())
}

// [spec:drt:req:cg3.sentences.mode+1/test]
#[test]
fn south_sami_splits_into_two_sentences_phonological() -> Result<(), String> {
    fn step() -> Vec<String> {
        let mode = SentenceMode::from_str("phonological").expect("a mode");
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(SOUTH_SAMI, mode, &breakers)
    }
    two_phonological_sentences(step())
}

fn two_phonological_sentences(sentences: Vec<String>) -> Result<(), String> {
    match sentences.as_slice() {
        [first, second] if first.ends_with('.') && second.ends_with('?') => Ok(()),
        other => Err(format!(
            "expected 2 sentences in phonological mode, got: {other:#?}"
        )),
    }
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_tag_emits_sentinel() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-BREAK-AFTER:500>\n\"<world>\"\n\t\"world\" N <W:0.0>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_pause_follows_hello(step())
}

fn the_pause_follows_hello(sentences: Vec<String>) -> Result<(), String> {
    sentences_are(&sentences, &["Hello", "\x1FBREAK:500\x1F", "world ."])?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_tag_without_sentence_punct_still_flushes() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<foo>\"\n\t\"foo\" N <W:0.0> <DRT-BREAK-AFTER:250>\n\"<bar>\"\n\t\"bar\" N <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_pause_ends_foo(step())
}

fn the_pause_ends_foo(sentences: Vec<String>) -> Result<(), String> {
    sentences_are(&sentences, &["foo", "\x1FBREAK:250\x1F", "bar"])?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn break_ms_reads_only_its_tag() -> Result<(), String> {
    fn step() -> Vec<Option<u32>> {
        let output = Output::new("\"<x>\"\n\t\"x\" N <W:0.0> <DRT-BREAK-AFTER:1234>\n");
        let cohort = first_cohort(&output);
        let after = break_ms(&cohort, "<DRT-BREAK-AFTER:");
        vec![after, break_ms(&cohort, "<DRT-BREAK-BEFORE:")]
    }
    a_pause_after_and_none_before(step())
}

fn a_pause_after_and_none_before(pauses: Vec<Option<u32>>) -> Result<(), String> {
    if pauses == [Some(1234), None] {
        Ok(())
    } else {
        Err(format!("got {pauses:?}"))
    }
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn prosody_rate_synthesises_pace_in_opts() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n\"<world>\"\n\t\"world\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n\"<.>\"\n\t\".\" CLB <W:0.0> <DRT-PROSODY-RATE:fast>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_pace_and_the_rate_lead(step())
}

fn the_pace_and_the_rate_lead(sentences: Vec<String>) -> Result<(), String> {
    // Both pace=1.25 (computed) and prosody-rate=fast (raw) appear.
    match sentences.as_slice() {
        [s] if s.starts_with("\x1FOPTS:pace=1.25;prosody-rate=fast\x1F")
            && s.ends_with("Hello world .") =>
        {
            Ok(())
        }
        other => Err(format!("got: {other:?}")),
    }
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn no_drt_tag_means_no_opts_prefix() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_sentence_alone(step())
}

fn the_sentence_alone(sentences: Vec<String>) -> Result<(), String> {
    sentences_are(&sentences, &["Hello ."])?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn prosody_rate_and_break_combine() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-PROSODY-RATE:slow> <DRT-BREAK-AFTER:500>\n\"<world>\"\n\t\"world\" N <W:0.0>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    a_slow_hello_then_a_pause(step())
}

fn a_slow_hello_then_a_pause(sentences: Vec<String>) -> Result<(), String> {
    let want = [
        "\x1FOPTS:pace=0.75;prosody-rate=slow\x1FHello",
        "\x1FBREAK:500\x1F",
        "world .",
    ];
    sentences_are(&sentences, &want)?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn cohort_opts_collects_many_drt_tags() -> Result<(), String> {
    fn step() -> BTreeMap<String, String> {
        let output = Output::new(
            "\"<a>\"\n\t\"a\" N <W:0.0> <DRT-PROSODY-RATE:fast> <DRT-VOICE-GENDER:female> <DRT-EMPHASIS:strong> <DRT-BREAK-AFTER:500>\n",
        );
        cohort_opts(&first_cohort(&output))
    }
    every_tag_but_the_break(step())
}

fn every_tag_but_the_break(opts: BTreeMap<String, String>) -> Result<(), String> {
    let found = |key: &str| opts.get(key).map(String::as_str);
    let read = found("prosody-rate") == Some("fast")
        && found("voice-gender") == Some("female")
        && found("emphasis") == Some("strong");
    // DRT-BREAK-AFTER is consumed separately, not surfaced through cohort_opts.
    if read && !opts.contains_key("break-after") {
        Ok(())
    } else {
        Err(format!("got {opts:?}"))
    }
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn cohort_opts_percent_decodes() -> Result<(), String> {
    fn step() -> BTreeMap<String, String> {
        let output = Output::new(
            "\"<a>\"\n\t\"a\" N <W:0.0> <DRT-PROSODY-CONTOUR:(0%25,+20Hz)%20(50%25,+30Hz)>\n",
        );
        cohort_opts(&first_cohort(&output))
    }
    the_contour_is_decoded(step())
}

fn the_contour_is_decoded(opts: BTreeMap<String, String>) -> Result<(), String> {
    match opts.get("prosody-contour").map(String::as_str) {
        Some("(0%,+20Hz) (50%,+30Hz)") => Ok(()),
        other => Err(format!("got {other:?} in {opts:?}")),
    }
}

// [spec:drt:req:cg3.sentences.drt+2/test]
#[test]
fn multi_attr_opts_emits_sorted_keys() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = "\"<Hello>\"\n\t\"Hello\" N <W:0.0> <DRT-VOICE-GENDER:female> <DRT-PROSODY-RATE:fast> <DRT-EMPHASIS:strong>\n\"<.>\"\n\t\".\" CLB <W:0.0>\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_keys_are_sorted(step())
}

fn the_keys_are_sorted(sentences: Vec<String>) -> Result<(), String> {
    // BTreeMap → alphabetical key order, with synthesised `pace` inserted first.
    let opts = "\x1FOPTS:pace=1.25;emphasis=strong;prosody-rate=fast;voice-gender=female\x1F";
    match sentences.as_slice() {
        [s] if s.starts_with(opts) => Ok(()),
        other => Err(format!("got: {other:?}")),
    }
}

// [spec:drt:sem:cg3.sentences+1/test]
/// A CLB the grammar removed must not still break the sentence — that is
/// exactly the disambiguation the rule just rejected.
#[test]
fn a_removed_clb_does_not_split_the_sentence() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = concat!(
            "\"<foo>\"\n",
            "\t\"foo\" N Sg Nom\n",
            ": \n",
            "\"<.>\"\n",
            ";\t\".\" CLB\n",
            "\t\".\" N Sg Nom\n",
            ": \n",
            "\"<bar>\"\n",
            "\t\"bar\" N Sg Nom\n",
        );
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    one_sentence_across_the_removed_clb(step())
}

fn one_sentence_across_the_removed_clb(sentences: Vec<String>) -> Result<(), String> {
    // Treating the removed CLB as live would split this into two.
    sentences_are(&sentences, &["foo . bar"])?;
    Ok(())
}

// [spec:drt:req:cg3.sentences.drt+2/test]
/// `cohort_opts` is first-wins, so a removed reading's `<DRT-*>` tag could
/// otherwise shadow the kept reading's value.
#[test]
fn a_removed_reading_does_not_shadow_drt_opts() -> Result<(), String> {
    fn step() -> Vec<String> {
        let cg3 = concat!(
            "\"<Hello>\"\n",
            ";\t\"Hello\" N <DRT-PROSODY-RATE:slow>\n",
            "\t\"Hello\" N <W:0.0> <DRT-PROSODY-RATE:fast>\n",
            "\"<.>\"\n",
            "\t\".\" CLB <W:0.0>\n",
        );
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        extract_sentences(cg3, SentenceMode::SurfaceForm, &breakers)
    }
    the_kept_rate_wins(step())
}

fn the_kept_rate_wins(sentences: Vec<String>) -> Result<(), String> {
    match sentences.as_slice() {
        [s] if s.starts_with("\x1FOPTS:pace=1.25;prosody-rate=fast\x1F") => Ok(()),
        other => Err(format!("got: {other:?}")),
    }
}

// [spec:drt:req:cg3.sentences-mode-optional/test]
#[cfg(feature = "fs")]
#[tokio::test]
async fn sentences_mode_is_optional_in_typescript_too() -> Result<(), String> {
    async fn step() -> Vec<String> {
        let dir = tempfile::tempdir().unwrap();
        let context = Arc::new(Context {
            data: crate::modules::DataRef::Path(dir.path().to_path_buf()),
            dev: false,
            base_path: None,
        });
        let built = Sentences::new(context, HashMap::new()).await.is_ok();
        let sentences = crate::modules::get_modules()
            .iter()
            .filter(|module| module.name == "cg3")
            .flat_map(|module| module.commands)
            .find(|command| command.name == "sentences")
            .expect("cg3.sentences is registered");
        let mode = sentences
            .args
            .iter()
            .find(|arg| arg.name == "mode")
            .expect("it takes a mode");

        crate::ts::generate(dir.path()).unwrap();
        let ts = std::fs::read_to_string(dir.path().join("cg3.ts")).unwrap();
        let options = ts
            .split("export interface SentencesOptions {")
            .nth(1)
            .and_then(|rest| rest.split('}').next())
            .expect("cg3.ts declares SentencesOptions");
        vec![
            format!("built: {built}"),
            format!("optional: {}", mode.optional),
            options.to_string(),
        ]
    }
    mode_is_optional_in_both(step().await)
}

#[cfg(feature = "fs")]
fn mode_is_optional_in_both(seen: Vec<String>) -> Result<(), String> {
    let [built, optional, options] = seen.as_slice() else {
        return Err(format!("{seen:?}"));
    };
    if built != "built: true" {
        return Err(format!("building without mode failed: {built}"));
    }
    if optional != "optional: true" {
        return Err("mode is declared required".into());
    }
    if !options.contains("    mode?: string;") {
        return Err(options.clone());
    }
    Ok(())
}

// [spec:drt:req:cg3.stream.text/test]
#[test]
fn whitespace_in_a_word_form_is_one_space() -> Result<(), String> {
    fn step() -> Vec<Vec<String>> {
        let stream = "\"<10\u{a0}000>\"\n\t\"10 000\" Num\n\"<ja \t nu>\"\n\t\"ja nu\" CC\n";
        let breakers = crate::modules::cg3_util::default_sentence_breakers();
        [SentenceMode::SurfaceForm, SentenceMode::PhonologicalForm]
            .map(|mode| extract_sentences(stream, mode, &breakers))
            .to_vec()
    }
    spoken_with_single_spaces(step())
}

fn spoken_with_single_spaces(sentences: Vec<Vec<String>>) -> Result<(), String> {
    if sentences == [["10 000 ja nu"], ["10 000 ja nu"]] {
        Ok(())
    } else {
        Err(format!("the sentences were {sentences:?}"))
    }
}
