//! The real binary, run as a player would run it.

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use kepler_sim::clock::YEAR;
use kepler_sim::customs::CustomKind;
use kepler_sim::ledger::Food;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::{EventId, EventKind, Far, Homeland};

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
    for (what, limit, above) in [
        ("cold", "100 years", "101"),
        ("fair", "100 years", "101"),
        ("open-stores", "24 months", "25"),
        ("gift-money", "100000 pounds", "100001"),
        ("settlers", "10 households", "11"),
        ("fever", "3 in severity", "4"),
    ] {
        for amount in ["0", above, "4294967295"] {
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
fn p3_every_power_is_ordered_and_explained_from_the_command_line() {
    let dir = Dir::new("powers");
    ok(&dir, "new --seed 3");
    ok(&dir, "run --years 1");
    for (order, told) in [
        ("fair 3", "3 years of fair weather"),
        (
            "open-stores 6",
            "opened the stores to the poor for 6 months",
        ),
        ("gift-money 50", "50 pounds of silver"),
        ("settlers 4", "4 households of settlers"),
        ("fever 2", "a hard fever"),
    ] {
        let line = ok(&dir, &format!("do {order}"));
        assert!(line.contains(told), "{line}");
    }
    ok(&dir, "run --days 20");
    let status = ok(&dir, "status");
    assert!(status.contains("open to the poor until"), "{status}");
    assert!(!status.contains(" 0 ill"), "{status}");
    ok(&dir, "run --days 100");
    for (kind, root) in [
        ("settlers-came", "settlers"),
        ("fell-ill", "a hard fever"),
        ("recovered", "a hard fever"),
    ] {
        let events = ok(&dir, &format!("events --last 1 --kind {kind}"));
        let id = events.split_whitespace().next().expect("an event");
        let why = ok(&dir, &format!("why {id}"));
        assert!(why.contains(root), "{why}");
    }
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

#[test]
fn l3_a_world_of_all_lands_from_the_command_line() {
    let dir = Dir::new("l3");
    let founded = ok(&dir, "new --seed 6 --land all");
    assert!(founded.contains("roads open"), "{founded}");
    assert!(refused(&dir, "do cold 2").contains("--land"));
    let told = ok(&dir, "do cold 2 --land snow");
    assert!(told.starts_with("snow:e"), "{told}");
    let run = ok(&dir, "run --years 12");
    assert_eq!(run.lines().filter(|l| l.contains("wall time")).count(), 1);
    ok(&dir, "branch dry --at-year 10");
    ok(&dir, "do drought 3 --land desert --branch dry");
    ok(&dir, "run --years 6 --branch dry");
    ok(&dir, "run --years 4");

    let status = ok(&dir, "status");
    for land in Homeland::ALL {
        assert!(status.contains(&format!("\n{land}:")), "{status}");
        let one = ok(&dir, &format!("status --land {land}"));
        assert!(one.starts_with("homeland:"), "{one}");
        assert!(one.contains("ledger audit:   ok"), "{one}");
        assert!(ok(&dir, "diff main dry").contains(&format!("homeland: {land}\n")));
    }
    assert!(status.contains("ledger audit:   ok"), "{status}");
    let diff = ok(&dir, "diff main dry --land desert");
    assert!(diff.contains("verdict: by year 16"), "{diff}");

    let archive = RealmArchive::read(&dir.0.join("world.kepler")).expect("readable");
    let realm = archive.sim(TRUNK).expect("trunk");
    let road = ok(&dir, "road");
    let lines = realm.road().under_way.len().max(1);
    assert_eq!(road.lines().count(), lines, "{road}");

    // Whatever came over the road is explained by its setting out over there.
    let sold = ok(&dir, "events --kind caravan-sold --last 1");
    let sold = sold.split_whitespace().next().expect("a caravan has sold");
    let full = ok(&dir, &format!("why {sold} --full"));
    let cause = full.lines().nth(1).expect("a cause").trim();
    let id = |line: &str| -> Far {
        let first = line.split_whitespace().next().expect("a word");
        first.parse().expect("an event of a land")
    };
    let (sold, sent) = (id(sold), id(cause));
    assert_ne!(sold.land, sent.land, "{full}");
    assert!(realm.causes(sold).contains(&sent));
    assert!(cause.contains("caravan set out for"), "{full}");
    let land = sold.land;
    let event = sold.event;
    let same = ok(&dir, &format!("why {event} --land {land} --full"));
    assert_eq!(same, full);
    refused(&dir, "why death");
    refused(&dir, "why woods:e99999999");
    refused(&dir, "events --person p1");
    ok(&dir, "events --person p1 --land woods");
    let customs = ok(&dir, "why custom --land woods");
    assert!(customs.contains("sharing: the village "), "{customs}");
    assert!(customs.contains("\nwoods:e"), "{customs}");

    ok(&dir, "save copy.kepler");
    ok(&dir, "run --days 3");
    let after = hash(&dir, "");
    ok(&dir, "load copy.kepler");
    ok(&dir, "run --days 3");
    assert_eq!(hash(&dir, ""), after);
}

#[test]
fn l3_closed_roads_stay_empty_and_one_land_has_none() {
    let dir = Dir::new("closed");
    ok(&dir, "new --seed 6 --land all --roads closed");
    ok(&dir, "run --years 2");
    assert!(ok(&dir, "road").contains("closed"));
    assert!(ok(&dir, "events --kind caravan-sent").is_empty());
    refused(
        &dir,
        "new --seed 6 --land woods --roads closed --file one.kepler",
    );
    ok(&dir, "new --seed 6 --land woods --file one.kepler");
    refused(&dir, "road --file one.kepler");
    refused(&dir, "status --land snow --file one.kepler");
    ok(&dir, "status --land woods --file one.kepler");
}

#[test]
fn f2_pointed_powers_and_works_from_the_command_line() {
    let dir = Dir::new("pointed");
    ok(&dir, "new --seed 3");
    ok(&dir, "run --years 1");

    let told = ok(&dir, "do strike store");
    assert!(told.contains("You struck the store"), "{told}");
    assert!(told.contains("of the common store burned"), "{told}");
    let told = ok(&dir, "do strike home:0");
    assert!(told.contains("Lightning struck the house"), "{told}");
    // Aimed at nothing: told, and nothing more.
    assert_eq!(ok(&dir, "do strike work:99").lines().count(), 1);
    assert_eq!(ok(&dir, "do heal p99999").lines().count(), 1);
    let told = ok(&dir, "do heal p0");
    assert!(told.contains("You healed"), "{told}");
    let told = ok(&dir, "do inspire p0 mill");
    assert!(told.contains("the idea of a mill"), "{told}");
    assert!(told.contains("wants the village to have a mill"), "{told}");
    let works = ok(&dir, "works");
    assert!(works.contains("wanted: a mill, the idea of"), "{works}");
    assert!(ok(&dir, "events --kind store-burned").contains("burned"));

    for (args, wanted) in [
        ("do strike roof", "home:<plot>"),
        ("do heal nobody", "is not a person"),
        ("do inspire p0", "a person and a work"),
        ("do inspire p0 tower", "is not a work"),
        ("do drought soon", "one whole number"),
        ("do drought 3 4", "one whole number"),
        ("works --land snow", "valley alone"),
    ] {
        let err = refused(&dir, args);
        assert!(err.contains(wanted), "{args}: {err}");
        assert_eq!(err.trim_end().lines().count(), 1, "{err}");
    }

    let realm = Dir::new("pointed-realm");
    ok(&realm, "new --seed 3 --land all");
    let told = ok(&realm, "do strike store --land desert");
    assert!(told.starts_with("desert:"), "{told}");
    let works = ok(&realm, "works");
    for land in ["valley", "desert", "woods", "snow"] {
        assert!(works.contains(&format!("homeland: {land}")), "{works}");
    }
}

#[test]
fn t4_stories_are_told_from_the_command_line() {
    let dir = Dir::new("stories");
    ok(&dir, "new --seed 1 --ties on");
    ok(&dir, "run --years 30");
    let told = ok(&dir, "stories --first 3");
    let count = told
        .lines()
        .last()
        .and_then(|l| l.strip_prefix("stories: "));
    let count: usize = count.expect("a count").parse().expect("a number");
    assert!(count > 0, "{told}");
    // The first event named is in the log.
    let events = told.lines().next().and_then(|l| l.split_once('('));
    let first = events.expect("events").1.split([' ', ')']).next();
    ok(&dir, &format!("why {}", first.expect("an event")));
    let life = ok(&dir, "stories --person p1");
    assert!(life.contains("(p1)"), "{life}");
    refused(&dir, "stories --person p999999");

    ok(&dir, "new --seed 1 --land all --ties on --force");
    ok(&dir, "run --years 2");
    assert!(ok(&dir, "stories").contains("homeland: woods"));
    refused(&dir, "stories --person p1");
    // Without ties nobody means anything to anybody.
    ok(&dir, "new --seed 1 --force");
    ok(&dir, "run --years 2");
    assert_eq!(ok(&dir, "events --kind befriended"), "");
}

#[test]
fn b1_favour_is_shown_and_spent_from_the_command_line() {
    let dir = Dir::new("b1");
    ok(&dir, "new --seed 7 --gods on");
    let status = ok(&dir, "status");
    assert!(
        status.contains("favour:         you 300, rival 300\n"),
        "{status}"
    );
    assert!(status.contains("believers:      you "), "{status}");
    assert!(ok(&dir, "do heal p3").contains("You healed "));
    assert!(ok(&dir, "status").contains("you 260, rival 300"));
    let refused = ok(&dir, "do gift-grain 60");
    assert!(
        refused.contains("had only 260 of the 480 favour that it takes for 60 t of grain"),
        "{refused}"
    );
    let told = ok(&dir, "faith");
    assert!(told.contains("you: 260 favour, "), "{told}");
    assert!(told.contains("rival: 300 favour, "), "{told}");
    assert_eq!(ok(&dir, "events --kind power-paid").lines().count(), 1);
    assert_eq!(ok(&dir, "events --kind power-refused").lines().count(), 1);

    ok(&dir, "new --seed 7 --land all --gods on --force");
    assert!(ok(&dir, "status").contains("you 300 favour and "));
    assert!(ok(&dir, "faith").contains("homeland: snow\nyou: 300 favour"));
    assert!(ok(&dir, "status --land snow").contains("you 300, rival 300"));

    ok(&dir, "new --seed 7 --force");
    assert!(!ok(&dir, "status").contains("favour"));
    assert_eq!(ok(&dir, "faith"), "this world was founded without gods\n");
}

#[test]
fn w1_a_planet_is_told_and_drawn() {
    let dir = Dir::new("w1");
    let told = ok(&dir, "planet --seed 3 --map planet.ppm");
    for what in [
        "land:",
        "highest mountain:",
        "longest river:",
        "sites, desert:",
        "first, snow:",
        "hash:",
    ] {
        assert!(told.contains(what), "{told}");
    }
    let map = std::fs::read(dir.0.join("planet.ppm")).expect("a map");
    let head = b"P6\n1800 900\n255\n";
    assert!(map.starts_with(head));
    assert_eq!(map.len(), head.len() + 1800 * 900 * 3);

    let json = ok(&dir, "planet --seed 3 --json");
    let hash = told
        .lines()
        .last()
        .and_then(|l| l.split_whitespace().last());
    assert!(json.contains(hash.expect("a hash")), "{json}");
    assert_eq!(json.matches('{').count(), json.matches('}').count());
    assert!(json.starts_with("{\"seed\":3,"), "{json}");
    assert!(!dir.0.join("world.kepler").exists());
    assert!(refused(&dir, "planet --seed 3 --map no/where.ppm").contains("cannot write"));
}

/// Whether it is fast enough depends on the machine, what it tells does not.
#[test]
fn w3_the_villages_of_a_planet_are_timed_and_their_books_agree() {
    let dir = Dir::new("bench-world");
    let told = |threads: u32| {
        let line = format!("bench --world --years 30 --threads {threads}");
        let out = String::from_utf8(cli(&dir, &line).stdout).expect("words");
        let same = |l: &&str| {
            ["settlements", "residents", "audit", "state"]
                .iter()
                .any(|w| l.starts_with(w))
        };
        out.lines()
            .filter(same)
            .map(String::from)
            .collect::<Vec<_>>()
    };
    let one = told(1);
    assert!(
        one.len() == 4 && one.contains(&"audit: clean".into()),
        "{one:?}"
    );
    assert_eq!(one, told(2));
    assert!(!cli(&dir, "bench --world --land snow").status.success());
}

#[test]
fn the_growth_of_the_villages_is_told_with_its_reasons() {
    let dir = Dir::new("cities");
    let told = |threads: u32, rules: &str| {
        let line = format!("cities --seed 2 --years 60 --every 30 --threads {threads}{rules}");
        ok(&dir, &line)
    };
    let one = told(1, " --moves --goods");
    for what in [
        "seed 2 year 30:",
        "seed 2 year 60:",
        "the largest, v",
        "Everyday goods:",
        "audit: clean",
    ] {
        assert!(one.contains(what), "{one}");
    }
    assert_eq!(one, told(2, " --moves --goods"));
    let hash = |text: &str| text.lines().last().map(String::from);
    assert_ne!(hash(&one), hash(&told(2, "")));
}

/// Whoever runs a gate by this command must see a miss in the exit code too.
#[test]
fn a_comparison_fails_openly_when_it_is_not_met() {
    let dir = Dir::new("compare");
    let out = cli(&dir, "bench --compare 2 --years 2 --threads 2");
    let text = String::from_utf8(out.stdout).expect("utf-8");
    for land in Homeland::ALL {
        let of_land = text.lines().filter(|l| l.starts_with(&land.to_string()));
        assert_eq!(of_land.count(), 3, "{text}");
    }
    let verdict = text.lines().last().expect("a verdict");
    let missed = text.lines().filter(|l| l.ends_with("NOT MET")).count();
    assert_eq!(verdict.starts_with("NOT MET"), missed > 0, "{text}");
    assert_eq!(out.status.success(), missed == 0, "{text}");
    // One land or one seed says nothing about the gate.
    assert!(!cli(&dir, "bench --compare 2 --land snow").status.success());
    assert!(!cli(&dir, "bench --compare 1").status.success());
}
