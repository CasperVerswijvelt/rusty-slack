//! A dry run of the run sheet in docs/live-testing.md: every command in it passes the check the
//! tool makes before it reads the session, so none is refused in front of Casper.

use slack_live::cli::plan;
use slack_live::policy::Refusal;

/// What the reader fills in by hand or the shell computes, as a value of the right kind.
const FILLED: [(&str, &str); 7] = [
    ("<video ts>", "1700000000.000001"),
    ("<voice ts>", "1700000000.000002"),
    ("<ts>", "1700000000.000003"),
    ("'$mid'", "1700000000.000004"),
    ("'$at'", "1800000000"),
    ("'$(( at + 3600 ))'", "1800003600"),
    ("'$(( $(date +%s) - 600 ))'", "1700000000"),
];

/// The shell words of one command: quotes joined, ending at a newline, pipe or redirect.
fn words(command: &str) -> Vec<String> {
    let (mut out, mut word, mut quote) = (Vec::new(), None::<String>, None);
    for c in command.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.get_or_insert_default().push(c),
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            None if matches!(c, '\n' | '|' | '>' | '&') => break,
            None if c == ' ' => out.extend(word.take()),
            None => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}

#[test]
fn every_command_of_the_sitting_passes_the_policy() {
    let doc = include_str!("../../../../docs/live-testing.md").replace("\r\n", "\n");
    let (_, sheet) = doc.split_once("## The sitting with Casper").unwrap();
    let (with, alone) = sheet
        .split_once("## Part B: afterwards, the agent alone")
        .unwrap();
    let (_, with) = with.split_once("## Part A: with Casper").unwrap();
    // The press needs him, so it is never in the agent's part.
    assert!(!alone.contains("\"$live\" press"));
    for (part, least) in [(with, 20), (alone, 20)] {
        let checked = check(part);
        assert!(checked >= least, "only {checked} commands found");
    }
}

/// Checks every command in the fenced blocks of `sheet`; how many there were.
fn check(sheet: &str) -> usize {
    let mut checked = 0;
    // Every second piece between fences is a block.
    for block in sheet.split("```").skip(1).step_by(2) {
        let mut block = block.to_owned();
        for (from, to) in FILLED {
            block = block.replace(from, to);
        }
        let calls = block.match_indices("\"$live\" ").map(|(i, m)| i + m.len());
        let paths = block
            .match_indices("bin/slack-live\" ")
            .map(|(i, m)| i + m.len());
        for start in calls.chain(paths) {
            let args = words(&block[start..]);
            let read = plan(&args, || Err(Refusal::new("no stdin")));
            assert!(read.is_ok(), "{args:?}: {:?}", read.err());
            checked += 1;
        }
    }
    checked
}
