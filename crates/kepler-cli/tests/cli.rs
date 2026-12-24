//! The real binary, run as a player would run it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use kepler_sim::clock::YEAR;
use kepler_sim::customs::CustomKind;
use kepler_sim::ledger::Food;
use kepler_sim::save::{Archive, TRUNK};
use kepler_sim::{EventId, EventKind};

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

    // The worlds differ in what matters, not only in their hashes.
    let archive = Archive::read(&dir.0.join("world.kepler")).expect("readable");
    let measure = |branch: &str| {
        let sim = archive.sim(branch).expect("branch");
        let w = sim.world();
        let left = w.events.iter().filter(|e| e.tick >= 10 * YEAR);
        let left = left.filter(|e| matches!(e.kind, EventKind::Left { .. }));
        (
            w.residents.len(),
            w.food.balance(Food::Granary),
            left.map(|e| e.people.len()).sum::<usize>(),
        )
    };
    let (main, dry) = (measure(TRUNK), measure("dry"));
    assert!(
        main.0 != dry.0 && main.1 != dry.1 && main.2 != dry.2,
        "(residents, granary g, departures since the split): {main:?} and {dry:?}"
    );
    let row = |status: &str, label: &str| {
        let line = status.lines().find(|l| l.starts_with(label));
        line.expect("status row").to_string()
    };
    let (a, b) = (ok(&dir, "status"), ok(&dir, "status --branch dry"));
    for label in ["people:", "granary:"] {
        assert_ne!(row(&a, label), row(&b, label));
    }
}

#[test]
fn amounts_without_sense_are_refused_and_change_nothing() {
    let dir = Dir::new("amounts");
    ok(&dir, "new --seed 1");
    let before = hash(&dir, "");
    for (what, limit) in [
        ("drought", "100 years"),
        ("rain", "1000 mm"),
        ("gift-grain", "10000 t"),
    ] {
        for amount in ["0", "10001", "4294967295"] {
            let err = refused(&dir, &format!("do {what} {amount}"));
            assert!(err.contains(limit) && err.contains(amount), "{err}");
        }
    }
    assert_eq!(hash(&dir, ""), before);
    for _ in 0..3 {
        ok(&dir, "do gift-grain 10000");
    }
    ok(&dir, "run --years 4");
    assert!(ok(&dir, "status").contains("ledger audit:   ok"));
}

#[test]
fn branch_names_are_plain_words() {
    let dir = Dir::new("names");
    ok(&dir, "new --seed 1");
    let long = "x".repeat(41);
    for bad in ["", "a\nb", "a b", "a/b", "caf\u{e9}", "all", &long] {
        let out = command(&dir, "branch").arg(bad).output().expect("runs");
        let err = String::from_utf8(out.stderr).expect("utf-8");
        assert_eq!(out.status.code(), Some(1), "{bad:?}");
        assert_eq!(err.trim_end().lines().count(), 1, "{err}");
    }
    ok(&dir, &format!("branch {}", &long[..40]));
    ok(&dir, "branch dry_2-b");
}

#[test]
fn commands_at_the_same_time_all_count() {
    let dir = Dir::new("parallel");
    ok(&dir, "new --seed 1");
    let children: Vec<_> = (0..8)
        .map(|_| command(&dir, "do gift-grain 1").spawn().expect("runs"))
        .collect();
    for mut child in children {
        assert!(child.wait().expect("ends").success());
    }
    let archive = Archive::read(&dir.0.join("world.kepler")).expect("readable");
    let commands = &archive.branches[TRUNK].world.commands;
    assert_eq!(commands.len(), 8);
    assert!(!dir.0.join("world.kepler.lock").exists());
}

#[test]
fn a_lock_left_behind_is_reported_with_the_way_out() {
    let dir = Dir::new("stale");
    ok(&dir, "new --seed 1");
    let lock = dir.0.join("world.kepler.lock");
    std::fs::write(&lock, "12345").expect("write");
    let err = refused(&dir, "do gift-grain 1");
    assert!(err.contains("delete world.kepler.lock"), "{err}");
    assert!(err.contains("12345"), "{err}");
    // Looking needs no lock, and nobody else's lock is removed.
    ok(&dir, "status");
    assert!(lock.exists());
    std::fs::remove_file(&lock).expect("remove");
    ok(&dir, "do gift-grain 1");
    refused(&dir, "do gift-grain 0");
    assert!(!lock.exists(), "kept after an error");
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

#[test]
fn l2_customs_are_told_from_the_command_line() {
    let dir = Dir::new("l2");
    ok(&dir, "new --seed 7");
    assert!(ok(&dir, "customs").contains("no custom has changed"));
    ok(&dir, "run --years 10");
    ok(&dir, "branch dry");
    ok(&dir, "do drought 3 --branch dry");
    ok(&dir, "run --years 10 --branch all");

    let changes = ok(&dir, "customs");
    assert!(changes.contains(", the village "), "{changes}");
    assert_eq!(
        changes,
        ok(&dir, "events --kind custom-changed --last 1000")
    );
    let status = ok(&dir, "status");
    assert!(status.contains("customs:        living"), "{status}");
    assert!(status.contains("(since the founding)"), "{status}");
    assert!(status.contains("(since Y"), "{status}");

    // One chain per custom in force, each with an end that explains it.
    let why = ok(&dir, "why custom --branch dry");
    for kind in CustomKind::ALL {
        assert!(
            why.contains(&format!("{}: the village ", kind.name())),
            "{why}"
        );
    }
    assert!(why.contains("ordered 3 years of drought"), "{why}");
    let diff = ok(&dir, "diff main dry");
    assert!(diff.contains("sharing: main "), "{diff}");
    assert!(diff.contains("sharing: dry "), "{diff}");

    ok(&dir, "new --seed 7 --customs fixed --file fixed.kepler");
    ok(&dir, "run --years 20 --file fixed.kepler");
    let none = ok(&dir, "customs --file fixed.kepler");
    assert_eq!(none, "customs were fixed at the founding\n");
    assert_ne!(hash(&dir, ""), hash(&dir, "--file fixed.kepler"));
}

#[test]
fn l1_every_homeland_is_founded_and_told_from_the_command_line() {
    let dir = Dir::new("l1");
    for (land, food) in [
        ("valley", None),
        ("desert", Some("dates:")),
        ("woods", Some("game:")),
        ("snow", Some("herds:")),
    ] {
        let file = format!("--file {land}.kepler");
        ok(&dir, &format!("new --seed 7 --land {land} {file}"));
        ok(&dir, &format!("do cold 1 {file}"));
        ok(&dir, &format!("run --years 1 {file}"));
        let status = ok(&dir, &format!("status {file}"));
        let homeland = status.lines().next().expect("a first line");
        assert_eq!(
            homeland.split_whitespace().collect::<Vec<_>>(),
            ["homeland:", land]
        );
        assert!(status.contains("ledger audit:   "), "{status}");
        assert!(!status.contains("FAILED"), "{status}");
        if let Some(food) = food {
            assert!(status.contains(food), "{status}");
            let won = ok(&dir, &format!("events --kind food-won {file}"));
            assert!(!won.is_empty(), "{land} won no food");
        }
    }
    ok(&dir, "new --seed 7 --file plain.kepler");
    ok(&dir, "new --seed 7 --land valley --file same.kepler");
    assert_eq!(
        hash(&dir, "--file plain.kepler"),
        hash(&dir, "--file same.kepler")
    );
    let out = cli(&dir, "new --seed 7 --land moon --file moon.kepler");
    assert!(!out.status.success());
}
