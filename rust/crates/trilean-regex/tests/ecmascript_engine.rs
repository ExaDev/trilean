//! `compile_ecmascript` reads a pattern and answers as an unflagged ECMAScript `RegExp` does. `ecmascript-agreement.txt` holds what Node's own engine does with a spread of patterns and subjects, written by `ecmascript-agreement.mjs` beside it, whose header gives the command; the tests below also hold the limits this engine has and a JavaScript one does not.

use trilean_regex::{
    EcmaScriptError, EcmaScriptTestError, MAX_INPUT_UNITS, MAX_PATTERN_UNITS, compile_ecmascript,
    compile_ecmascript_utf16,
};

const AGREEMENT: &str = include_str!("ecmascript-agreement.txt");

fn units(hex: &str) -> Vec<u16> {
    if hex == "-" {
        return Vec::new();
    }
    hex.as_bytes()
        .chunks(4)
        .map(|unit| {
            let unit = std::str::from_utf8(unit).expect("ASCII");
            u16::from_str_radix(unit, 16).expect("hexadecimal")
        })
        .collect()
}

struct Table {
    subjects: Vec<Vec<u16>>,
    patterns: Vec<(Vec<u16>, String)>,
}

fn read(table: &str) -> Table {
    let mut read = Table {
        subjects: Vec::new(),
        patterns: Vec::new(),
    };
    for line in table.lines() {
        let mut parts = line.split(' ');
        match (parts.next(), parts.next(), parts.next()) {
            (Some("s"), Some(subject), None) => read.subjects.push(units(subject)),
            (Some("p"), Some(pattern), Some(answers)) => {
                read.patterns.push((units(pattern), answers.to_owned()));
            }
            _ => panic!("a line is a subject or a pattern with its answers: {line}"),
        }
    }
    read
}

#[test]
fn the_table_is_large_and_holds_both_answers_and_refusals() {
    let table = read(AGREEMENT);
    assert!(table.patterns.len() > 1_000, "{}", table.patterns.len());
    assert!(table.subjects.len() > 50, "{}", table.subjects.len());
    let refused = table
        .patterns
        .iter()
        .filter(|(_, answers)| answers == "!")
        .count();
    assert!(refused > 100, "{refused}");
    let matched = table
        .patterns
        .iter()
        .filter(|(_, answers)| answers.contains('1'))
        .count();
    assert!(matched > 500, "{matched}");
}

#[test]
fn every_pattern_is_read_and_answered_as_the_engine_reads_and_answers_it() {
    // A larger table from the same script, to search further than the committed one does.
    let other = std::env::var("ECMASCRIPT_AGREEMENT")
        .ok()
        .map(|path| std::fs::read_to_string(path).expect("the table named is readable"));
    let table = read(other.as_deref().unwrap_or(AGREEMENT));
    let mut wrong = Vec::new();
    for (pattern, answers) in &table.patterns {
        let shown = String::from_utf16_lossy(pattern);
        match compile_ecmascript_utf16(pattern) {
            Err(EcmaScriptError::Invalid { .. }) if answers == "!" => {}
            Err(error) => wrong.push(format!("{shown:?}: {error}, the engine answers {answers}")),
            Ok(_) if answers == "!" => {
                wrong.push(format!("{shown:?}: compiled, and the engine refuses it"));
            }
            Ok(compiled) => {
                for (subject, answer) in table.subjects.iter().zip(answers.chars()) {
                    let found = compiled.test_utf16(subject);
                    if found != Ok(answer == '1') {
                        wrong.push(format!(
                            "{shown:?} against {:?}: {found:?}, the engine answers {answer}",
                            String::from_utf16_lossy(subject)
                        ));
                        break;
                    }
                }
            }
        }
    }
    assert!(
        wrong.is_empty(),
        "{} differ, the first: {:#?}",
        wrong.len(),
        &wrong[..wrong.len().min(20)]
    );
}

#[test]
fn a_class_in_a_later_alternative_of_a_modifier_group_keeps_the_group_s_flags() {
    // Node's V8 drops `i` from such a class, against the specification, so these are not in the table Node writes.
    for (pattern, text) in [("(?i:x|[A-Z])", "a"), ("(?i:x|[A-Z])b", "ab")] {
        let compiled = compile_ecmascript(pattern).expect("pattern");
        assert_eq!(compiled.test(text), Ok(true), "{pattern} against {text}");
    }
}

#[test]
fn a_backtracking_pattern_that_would_run_for_ever_stops_at_the_work_limit() {
    let compiled = compile_ecmascript("^(a*)*\\1b$").expect("pattern");
    let text = format!("{}c", "a".repeat(64));
    assert_eq!(compiled.test(&text), Err(EcmaScriptTestError::Steps));
}

#[test]
fn a_backtracking_pattern_over_a_long_text_does_not_use_the_call_stack() {
    let compiled = compile_ecmascript("^(?=a)(?:a|b)*$").expect("pattern");
    assert_eq!(compiled.test(&"a".repeat(100_000)), Ok(true));
}

#[test]
fn a_backtracking_pattern_stops_at_the_limit_on_alternatives() {
    let compiled = compile_ecmascript("^(?=a)(?:a|b)*$").expect("pattern");
    assert_eq!(
        compiled.test(&"a".repeat(MAX_INPUT_UNITS)),
        Err(EcmaScriptTestError::Backtracking)
    );
}

#[test]
fn a_text_past_the_limit_is_refused_whichever_machine_the_pattern_takes() {
    let text = "a".repeat(MAX_INPUT_UNITS + 1);
    for pattern in ["a.", "(a)\\1"] {
        let found = compile_ecmascript(pattern).expect(pattern).test(&text);
        assert!(
            matches!(found, Err(EcmaScriptTestError::Input(_))),
            "{found:?}"
        );
    }
}

#[test]
fn a_pattern_past_a_limit_is_refused_as_past_a_limit_and_not_as_invalid() {
    let deep = format!("{}a{}", "(".repeat(1_000), ")".repeat(1_000));
    let long = "a".repeat(MAX_PATTERN_UNITS + 1);
    for pattern in [deep.as_str(), long.as_str(), "(?<a\u{B7}>a)"] {
        assert!(matches!(
            compile_ecmascript(pattern),
            Err(EcmaScriptError::Limit { .. })
        ));
    }
}

#[test]
fn a_count_too_large_to_lay_out_is_still_answered() {
    let compiled = compile_ecmascript("^a{200000}$").expect("pattern");
    assert_eq!(compiled.test(&"a".repeat(200_000)), Ok(true));
    assert_eq!(compiled.test(&"a".repeat(199_999)), Ok(false));
}
