//! The real binary, run as a player would run it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use kepler_sim::EventId;
use kepler_sim::save::{Archive, TRUNK};

/// A directory of its own for one test, removed afterwards.
struct Dir(PathBuf);

impl Dir {
    fn new(test: &str) -> Self {
        let path = std::env::temp_dir().join(format!("kepler-cli-{}-{test}", std::process::id()));
        std::fs::create_dir_all(&path).expect("temp dir");
        Self(path)
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn command(dir: &Dir, args: &str) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_kepler-cli"));
    command.args(args.split_whitespace()).current_dir(&dir.0);
    command
}

fn cli(dir: &Dir, args: &str) -> Output {
    command(dir, args).output().expect("binary runs")
}

/// Run and expect success; returns stdout.
fn ok(dir: &Dir, args: &str) -> String {
    let out = cli(dir, args);
    assert!(
        out.status.success(),
        "`{args}` failed: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout).expect("utf-8")
}

/// Run and expect a reported error of one line; returns stderr.
fn refused(dir: &Dir, args: &str) -> String {
    let out = cli(dir, args);
    let err = String::from_utf8(out.stderr).expect("utf-8");
    assert_eq!(out.status.code(), Some(1), "`{args}`: {err}");
    assert_eq!(err.trim_end().lines().count(), 1, "`{args}`: {err}");
    err
}

fn hash(dir: &Dir, args: &str) -> String {
    let status = ok(dir, &format!("status {args}"));
    let line = status.lines().find(|l| l.starts_with("state hash:"));
    line.expect("status prints the hash").to_string()
}

/// The event id on a `why` line.
fn event_id(line: &str) -> EventId {
    let line = line.trim_start().trim_start_matches("because ");
    let word = line.split_whitespace().next().expect("an id");
    word.parse().expect("an event id")
}

#[test]
fn g6_why_reaches_the_weather() {
    let dir = Dir::new("g6");
    ok(&dir, "new --seed 7");
    ok(&dir, "run --years 50");
    let archive = Archive::read(&Path::new(&dir.0).join("world.kepler")).expect("readable");
    let sim = archive.sim(TRUNK).expect("trunk");
    let log = &sim.world().events;

    let mut explained = 0;
    for question in ["death", "migration"] {
        let out = cli(&dir, &format!("why {question}"));
        if !out.status.success() {
            continue;
        }
        let text = String::from_utf8(out.stdout).expect("utf-8");
        let chain: Vec<EventId> = text.lines().map(event_id).collect();
        for pair in chain.windows(2) {
            let effect = log.get(pair[0]).expect("event");
            assert!(effect.causes.contains(&pair[1]), "{text}");
        }
        let root = log.get(*chain.last().expect("a chain")).expect("event");
        assert!(root.kind.is_outside_force(), "{text}");
        let full = ok(&dir, &format!("why {question} --full"));
        assert!(full.lines().count() <= 201, "{full}");
        explained += 1;
    }
    assert!(explained > 0, "no hunger death or departure in 50 years");
}

#[test]
fn g7_branch_and_diff() {
    let dir = Dir::new("g7");
    ok(&dir, "new --seed 7");
    ok(&dir, "run --years 10");
    ok(&dir, "branch dry --at-year 10");
    ok(&dir, "do drought 3 --branch dry");
    ok(&dir, "run --years 10 --branch all");

    let diff = ok(&dir, "diff main dry");
    assert!(diff.contains("dry: branched from main"), "{diff}");
    assert!(diff.contains("verdict: by year 20"), "{diff}");

    ok(&dir, "new --seed 7 --file straight.kepler");
    ok(&dir, "run --years 20 --file straight.kepler");
    assert_eq!(hash(&dir, ""), hash(&dir, "--file straight.kepler"));
    assert_ne!(hash(&dir, ""), hash(&dir, "--branch dry"));
}

#[test]
fn new_does_not_overwrite_without_force() {
    let dir = Dir::new("overwrite");
    ok(&dir, "new --seed 1");
    let before = hash(&dir, "");
    assert!(refused(&dir, "new --seed 2").contains("--force"));
    assert_eq!(hash(&dir, ""), before);
    ok(&dir, "new --seed 2 --force");
    assert_ne!(hash(&dir, ""), before);
}

#[test]
fn damaged_files_are_refused_and_never_loaded() {
    let dir = Dir::new("damaged");
    ok(&dir, "new --seed 1");
    let before = hash(&dir, "");
    let mut bytes = std::fs::read(dir.0.join("world.kepler")).expect("saved");
    let middle = bytes.len() / 2;
    bytes[middle] ^= 0xff;
    std::fs::write(dir.0.join("bad.kepler"), &bytes).expect("write");
    std::fs::write(dir.0.join("junk.kepler"), "not a world").expect("write");

    for bad in ["bad.kepler", "junk.kepler", "missing.kepler"] {
        refused(&dir, &format!("status --file {bad}"));
        refused(&dir, &format!("load {bad}"));
    }
    assert_eq!(hash(&dir, ""), before);
}

#[test]
fn save_and_load_round_trip() {
    let dir = Dir::new("roundtrip");
    ok(&dir, "new --seed 3");
    ok(&dir, "run --days 40");
    let saved = hash(&dir, "");
    ok(&dir, "save copy.kepler");
    ok(&dir, "run --days 40");
    assert_ne!(hash(&dir, ""), saved);
    ok(&dir, "load copy.kepler");
    assert_eq!(hash(&dir, ""), saved);
}

#[test]
fn mistakes_are_one_line_and_exit_1() {
    let dir = Dir::new("mistakes");
    refused(&dir, "status");
    ok(&dir, "new --seed 1");
    refused(&dir, "run");
    refused(&dir, "frobnicate");
    refused(&dir, "do drought");
    refused(&dir, "why e999999");
    refused(&dir, "why death");
    refused(&dir, "events --person p999999");
    refused(&dir, "status --branch nowhere");
    refused(&dir, "branch all");
}

#[test]
fn a_closed_pipe_is_not_a_panic() {
    let dir = Dir::new("pipe");
    ok(&dir, "new --seed 1");
    let mut child = command(&dir, "status")
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("binary runs");
    drop(child.stdout.take());
    let out = child.wait_with_output().expect("binary ends");
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success() && err.is_empty(), "{err}");
}
