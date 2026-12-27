//! Stories: what a village tells of its past, and what becomes of it.
//!
//! Gates Y1 and Y2 ask for 40 villages. There are four today, one in each land, and
//! the road between them, so these tests measure them over those and claim nothing
//! for 40. All else is as the gates have it: seeds 1..=10, 600 years, the players of
//! milestone 5 in turn.

mod players;

use std::collections::BTreeMap;
use std::ops::RangeInclusive;

use kepler_sim::clock::{Date, YEAR};
use kepler_sim::customs::{CustomKind, Form};
use kepler_sim::events::Refusal;
use kepler_sim::gods::{Feeling, God};
use kepler_sim::life::Choice;
use kepler_sim::save::{Archive, RealmArchive, TRUNK};
use kepler_sim::systems::customs::speaks_for;
use kepler_sim::systems::tales::{BETWEEN_CHANGES, behind_it, leaves, lesson_here};
use kepler_sim::tales::{
    About, Doer, Facts, Held, Moral, Named, Root, Slot, Spot, Tale, TaleId, When, descent,
};
use kepler_sim::{
    Bonds, Command, Event, EventId, EventKind, Homeland, HouseholdId, PersonId, Realm, Roads, Sim,
    Tradition, WithGods, WithMyths, World, narrate,
};
use players::Player;

/// A world of one land with everything there is, stories as asked for.
fn found(land: Homeland, seed: u64, myths: WithMyths) -> Sim {
    let sim = Sim::found_among(land, seed, Tradition::Living, WithGods::On);
    sim.with_ties(Bonds::On).with_myths(myths)
}

/// The same of all four lands.
fn realm(seed: u64, myths: WithMyths) -> Realm {
    let realm = Realm::found_among(seed, Tradition::Living, Roads::Open, WithGods::On);
    realm.with_ties(Bonds::On).with_myths(myths)
}

// ---- worlds without myths --------------------------------------------------

#[test]
fn without_myths_the_world_is_as_it_was() {
    let founded = Sim::found_among(Homeland::Valley, 1, Tradition::Living, WithGods::On);
    let mut plain = founded.with_ties(Bonds::On);
    let mut off = plain.clone().with_myths(WithMyths::Off);
    plain.advance_years(5);
    off.advance_years(5);
    assert_eq!(plain.hash(), off.hash());
    assert!(off.world().tales.is_none() && off.world().lives.is_none());
}

/// `new --seed 3 --land woods --gods on --ties on`, `run --days 40`, `do gift-grain
/// 5`, `run --days 25` by the build that wrote version 9.
#[test]
fn a_save_from_before_myths_has_none_and_the_same_hash() {
    let old = include_bytes!("data/woods.v9");
    assert_eq!(old[8..12], 9_u32.to_le_bytes());
    let archive = Archive::from_bytes(old).expect("an older save loads");
    let loaded = archive.sim(TRUNK).expect("the trunk");
    // What that build said of it.
    assert_eq!(loaded.hash().to_string(), "432fdfa2f62fcd29");
    let mut then = found(Homeland::Woods, 3, WithMyths::Off);
    then.advance_days(40);
    then.apply(Command::GiftGrain { tons: 5 });
    then.advance_days(25);
    assert_eq!(loaded, then);
    assert!(loaded.world().ties.is_some() && loaded.world().tales.is_none());
    let again = Archive::from_bytes(&archive.to_bytes()).expect("a newer save");
    assert_eq!(again, archive);
}

/// `new --seed 4 --land all --gods on --ties on`, `run --days 780` by the same build.
#[test]
fn a_realm_from_before_myths_has_none_and_the_same_hash() {
    let old = include_bytes!("data/realm.v9");
    assert_eq!(old[8..12], 9_u32.to_le_bytes());
    let archive = RealmArchive::from_bytes(old).expect("an older save loads");
    let loaded = archive.sim(TRUNK).expect("the trunk");
    assert_eq!(loaded.hash().to_string(), "a6e649c847d7e5f9");
    let mut then = realm(4, WithMyths::Off);
    then.advance_days(780);
    assert!(loaded == then);
    let again = RealmArchive::from_bytes(&archive.to_bytes()).expect("a newer save");
    assert!(again == archive);
}

// ---- lives, which cannot be lived yet --------------------------------------

#[test]
fn a_life_is_refused_with_the_reason() {
    let person = PersonId(9_999);
    let choice = Choice::Stay;
    let commands = [
        (Command::Live { person }, Refusal::NobodyToLive),
        (Command::Choose { choice }, Refusal::NotLiving),
        (Command::LeaveLife, Refusal::NotLiving),
    ];
    for myths in [WithMyths::Off, WithMyths::On] {
        let mut sim = found(Homeland::Valley, 2, myths);
        let favour = |sim: &Sim| sim.world().gods.as_ref().map(|g| g.standing[0].held());
        let before = favour(&sim);
        for (command, why) in commands {
            let without = myths == WithMyths::Off;
            let reason = if without { Refusal::NoMyths } else { why };
            let event = sim.apply(command);
            let kind = &sim.world().events.get(event).expect("logged").kind;
            assert_eq!(
                *kind,
                EventKind::CommandRefused {
                    command,
                    why: reason
                }
            );
        }
        assert_eq!(favour(&sim), before);
        assert_eq!(sim.world().audit(), Vec::<String>::new());
    }
}

#[test]
fn myths_survive_saving_and_are_kept_in_the_past() {
    let mut sim = found(Homeland::Woods, 3, WithMyths::On);
    sim.advance_years(3);
    let bytes = Archive::new(sim.clone()).to_bytes();
    let mut loaded = Archive::from_bytes(&bytes).expect("loaded");
    assert_eq!(loaded.sim(TRUNK).expect("the trunk"), sim);
    let past = loaded.branch(TRUNK, "past", Some(kepler_sim::clock::YEAR));
    past.expect("the same past");
    let past = loaded.sim("past").expect("the past");
    assert!(past.world().tales.is_some() && past.world().lives.is_some());
}

#[test]
fn the_same_stories_are_told_on_one_thread_and_four() {
    let lived = |threads: usize| {
        let mut realm = realm(7, WithMyths::On);
        realm.advance_on(threads, 8 * YEAR);
        let told: Vec<_> = realm.lands().iter().map(|w| w.tales.clone()).collect();
        (realm.hash(), told)
    };
    let (one, four) = (lived(1), lived(4));
    assert!(one.1.iter().flatten().any(|t| !t.held.is_empty()));
    assert!(one == four);
}

// ---- dreams ----------------------------------------------------------------

#[test]
fn a_dream_puts_a_story_right_where_people_listen_to_the_dreamer() {
    // Without gods a dream costs nothing.
    let sim = Sim::found_with(Homeland::Woods, 3, Tradition::Living);
    let mut sim = sim.with_ties(Bonds::On).with_myths(WithMyths::On);
    // The first year in which a story is no longer told as it was at first.
    let (tale, slot) = (0..200)
        .find_map(|_| {
            sim.advance_years(1);
            let mut held = held(sim.world());
            held.find_map(|(_, id, tale, facts)| {
                Some((id, facts.first.differs(&tale.telling).next()?))
            })
        })
        .expect("a story changes in 200 years");
    let world = sim.world();
    let person = |ages: RangeInclusive<i32>| {
        let mut here = world.residents.iter();
        let person = here.find(|p| ages.contains(&world.person(**p).age(world.tick)));
        *person.expect("young and old")
    };
    let refused = |person, tale, slot| {
        let command = Command::Dream { person, tale, slot };
        let mut sim = sim.clone();
        let event = sim.apply(command);
        match sim.world().events.get(event).expect("logged").kind {
            EventKind::CommandRefused { why, .. } => Some(why),
            _ => None,
        }
    };
    let elsewhere = TaleId {
        home: Homeland::Snow,
        ..tale
    };
    let grown = person(30..=99);
    assert_eq!(
        refused(person(0..=8), tale, slot),
        Some(Refusal::NobodyThere)
    );
    assert_eq!(refused(grown, elsewhere, slot), Some(Refusal::NotTold));
    assert_eq!(refused(grown, tale, Slot::Doer), Some(Refusal::AlreadySo));
    let (mut followed, mut passed_over) = (0, 0);
    for person in world.residents.clone() {
        if world.person(person).age(world.tick) < 20 {
            continue;
        }
        let mut sim = sim.clone();
        let deed = sim.apply(Command::Dream { person, tale, slot });
        let world = sim.world();
        let tales = world.tales.as_ref().expect("stories");
        let after = world.events.iter().skip(deed.index() + 1);
        for event in after {
            match event.kind {
                EventKind::TaleChanged { tale: new, .. } => {
                    let new = tales.get(new.nth).expect("made");
                    let first = tales.facts(new).expect("facts").first;
                    assert!(first.differs(&new.telling).all(|s| s != slot));
                    followed += 1;
                }
                EventKind::DreamPassedOver { .. } => passed_over += 1,
                _ => continue,
            }
            assert!(event.causes.contains(&deed));
        }
    }
    println!("{followed} dreamers were followed, {passed_over} were not");
    assert!(followed > 0 && passed_over > 0);
}

// ---- Y1 and Y2, over four lands and their road ------------------------------

const YEARS: i64 = 600;
/// From this age on stories may not all end alike.
const OLD: i64 = 200 * YEAR;
const PLAYERS: [Player; 3] = [Player::Kind, Player::Cruel, Player::Absent];

/// What was counted in one world, or in all of them.
#[derive(Clone, Debug, Default)]
struct Counted {
    /// Tellings held at year ends, by what their root is about, and those made up.
    held: usize,
    about: BTreeMap<&'static str, usize>,
    made_up: usize,
    found: usize,
    /// Changes by slot, and dreams, which nothing has to make possible.
    changes: BTreeMap<Slot, usize>,
    dreams: usize,
    /// Changes of doer or lesson held against the three other villages, and how many
    /// would have been possible there.
    elsewhere: usize,
    possible_elsewhere: usize,
    /// Pairs of tellings of one root in two villages, of which nobody lives who was
    /// born within 300 years of it, and the slots in which they differ.
    pairs: usize,
    differ: usize,
    by_slot: BTreeMap<Slot, usize>,
    heard: usize,
    merged: usize,
    taught: usize,
    /// Finds, and those read wrongly.
    finds: usize,
    misread: usize,
    /// Tellings held at year ends of what was more than 200 years ago, and what they
    /// have in the slots of which most could end alike.
    old: usize,
    ends: BTreeMap<(Slot, String), usize>,
    /// Some of them as people tell them, from the last year.
    words: Vec<String>,
    /// Sentences about stories in which something other than plain words is.
    odd: Vec<String>,
    wrong: Vec<String>,
}

impl Counted {
    fn add(&mut self, other: Self) {
        self.held += other.held;
        self.made_up += other.made_up;
        self.found += other.found;
        self.dreams += other.dreams;
        self.elsewhere += other.elsewhere;
        self.possible_elsewhere += other.possible_elsewhere;
        self.pairs += other.pairs;
        self.differ += other.differ;
        self.heard += other.heard;
        self.merged += other.merged;
        self.taught += other.taught;
        self.finds += other.finds;
        self.misread += other.misread;
        self.old += other.old;
        self.wrong.extend(other.wrong);
        self.odd.extend(other.odd);
        for (about, n) in other.about {
            *self.about.entry(about).or_default() += n;
        }
        for (slot, n) in other.changes {
            *self.changes.entry(slot).or_default() += n;
        }
        for (end, n) in other.ends {
            *self.ends.entry(end).or_default() += n;
        }
        for (slot, n) in other.by_slot {
            *self.by_slot.entry(slot).or_default() += n;
        }
    }
}

fn percent(part: usize, of: usize) -> f64 {
    100.0 * part as f64 / of.max(1) as f64
}

fn kind_of(about: About) -> &'static str {
    match about {
        About::Founding => "founding",
        About::Hunger => "hunger",
        About::Fever => "fever",
        About::Fire => "fire",
        About::Gift => "gift",
        About::Newcomers => "newcomers",
        About::Leaving => "leaving",
        About::Raised(_) => "work raised",
        About::Lost(_) => "work lost",
        About::ShrineRaised(_) => "shrine raised",
        About::ShrineLost(_) => "shrine lost",
        About::Way(_) => "way",
    }
}

fn held(world: &World) -> impl Iterator<Item = (Held, TaleId, Tale, Facts)> {
    let tales = world.tales.as_ref().expect("a world with stories");
    tales.held.iter().map(|h| {
        let tale = *tales.get(h.tale).expect("held");
        let id = TaleId {
            home: world.homeland,
            nth: h.tale,
        };
        (*h, id, tale, *tales.facts(&tale).expect("facts"))
    })
}

/// What is wrong with the way from the root of a telling to what is held.
fn unrooted(lands: &[World], id: TaleId, facts: &Facts) -> Option<String> {
    let land = |home: Homeland| lands.iter().find(|w| w.homeland == home);
    let line = descent(lands, id);
    let (first, root) = line.last()?;
    if root.from[0].is_some() || *first != root.first {
        return Some(format!("{id} ends at {first}, which is no beginning"));
    }
    if root.telling != facts.first {
        return Some(format!("{id} was first told otherwise than the facts say"));
    }
    let born = land(first.home)?.events.get(root.event)?;
    let cites = |e: &EventId| born.causes.contains(e);
    let marked = matches!(born.kind, EventKind::TaleMadeUp { .. });
    if facts.at.land != first.home
        || !cites(&facts.at.event)
        || marked != (facts.root == Root::MadeUp)
    {
        return Some(format!("{id} does not go back to {}", facts.at));
    }
    if let Some(wrong) = not_as_it_was(land(first.home)?, facts, &born.causes) {
        return Some(format!("{id}: {wrong}"));
    }
    line.windows(2).find_map(|step| {
        let ((id, now), (_, before)) = (step[0], step[1]);
        let made = &land(id.home)?.events.get(now.event)?.kind;
        let slots: Vec<Slot> = before.telling.differs(&now.telling).collect();
        let sound = match made {
            EventKind::TaleHeard { .. } => slots.is_empty(),
            EventKind::TaleChanged { slot, .. } => slots == [*slot],
            EventKind::TalesMerged { .. } => now.from[1].is_some_and(|other| {
                let tales = land(other.home).and_then(|w| w.tales.as_ref());
                let other = tales.and_then(|t| t.get(other.nth));
                other.is_some_and(|o| before.telling.merged(&o.telling) == now.telling)
            }),
            _ => false,
        };
        (!sound).then(|| format!("{id} was made by {made:?} and differs in {slots:?}"))
    })
}

/// Whether a story of this kind can go back to this event.
fn is_of(about: About, event: &Event) -> bool {
    match about {
        About::Founding => event.kind == EventKind::Founding,
        About::Hunger => matches!(event.kind, EventKind::GranaryEmpty | EventKind::WentHungry),
        About::Fever => event.kind == EventKind::FellIll,
        About::Fire => event.kind == EventKind::HouseBurned,
        About::Gift => matches!(event.kind, EventKind::Command(_) | EventKind::RivalDeed(_)),
        About::Newcomers => {
            matches!(
                event.kind,
                EventKind::Arrived { .. } | EventKind::Settled { .. }
            )
        }
        About::Leaving => matches!(event.kind, EventKind::Left { .. }),
        About::Raised(k) => {
            matches!(event.kind, EventKind::WorkFinished { work, .. } if work == k)
        }
        About::Lost(k) => matches!(event.kind, EventKind::WorkRuined { work, .. } if work == k),
        About::ShrineRaised(g) => {
            matches!(event.kind, EventKind::ShrineFinished { god, .. } if god == g)
        }
        About::ShrineLost(g) => {
            matches!(event.kind, EventKind::ShrineRuined { god, .. } if god == g)
        }
        About::Way(form) => {
            matches!(event.kind, EventKind::CustomChanged { to, .. } if to == form)
        }
    }
}

/// What a first telling says that its root does not. By the log, without the rules.
fn not_as_it_was(world: &World, facts: &Facts, causes: &[EventId]) -> Option<String> {
    let told = &facts.first;
    let root = world.events.get(facts.at.event)?;
    let causes = || causes.iter().filter_map(|c| world.events.get(*c));
    let credited = |god: God| {
        causes().any(|e| matches!(e.kind, EventKind::Credited { god: by, .. } if by == god))
    };
    if told.place.land != world.homeland {
        return Some("it did not happen here".into());
    }
    if facts.root != Root::Lived {
        return None;
    }
    if !is_of(facts.about, root) {
        return Some(format!("{:?} is not {:?}", root.kind, facts.about));
    }
    if told.when != When::Year(Date::at(root.tick).year as i32) || facts.tick != root.tick {
        return Some("the year is another".into());
    }
    if told.doer != told.god().map(Doer::God) || told.god().is_some_and(|god| !credited(god)) {
        return Some("nobody held that god to it".into());
    }
    let named = told.hero.is_none_or(|hero| {
        let raised = matches!(facts.about, About::Raised(_) | About::Lost(_));
        let first = facts.about == About::Founding;
        causes().any(|e| match hero.who {
            Named::Person(p) => e.people.contains(&p) || raised || first,
            Named::House(h) => e.household == Some(h),
        })
    });
    (!named).then(|| "the hero was not in it".into())
}

/// Whether a change of doer or lesson to this could happen in this village today. By
/// what the village holds, not by asking the rules for a list.
fn could_be(world: &World, facts: &Facts, before: &Tale, now: &Tale, slot: Slot) -> bool {
    match slot {
        Slot::Doer => {
            let here = behind_it(world, facts.about, &before.telling);
            here.map(|b| b.0) == now.telling.doer
        }
        Slot::Lesson => {
            let here = lesson_here(world, facts.about, before.telling.lesson);
            here.map(|l| l.0) == Some(now.telling.lesson)
        }
        _ => false,
    }
}

/// Whether today, right after it, everything is there that this change needed.
fn was_possible(world: &World, facts: &Facts, before: &Tale, now: &Tale, slot: Slot) -> bool {
    let nobody_born_by = |t| world.residents.iter().all(|p| world.person(*p).born > t);
    let told = &now.telling;
    match slot {
        Slot::Doer => {
            let gods = world.gods.as_ref().expect("gods");
            let good = leaves(facts.about) == Feeling::Trust;
            let at_feud = |home: HouseholdId| {
                let mut feuds = world.ties.iter().flat_map(|t| &t.feuds);
                let of = |p: &PersonId| world.person(*p).household == home;
                feuds.any(|f| f.is_open() && f.heads.iter().any(of))
            };
            told.doer.is_some_and(|doer| match doer {
                Doer::God(god) => gods.believers(god) > 0,
                Doer::Somebody(who) if who.land != world.homeland => false,
                Doer::Somebody(who) => match who.who {
                    Named::Person(p) => world.person(p).is_dead(),
                    Named::House(home) => !good && at_feud(home),
                },
                Doer::Luck => God::ALL.iter().all(|g| {
                    gods.of(*g).lost.is_some() || gods.believers(*g) < world.residents.len()
                }),
                Doer::Ourselves => match told.lesson {
                    Moral::Keep(form) => (world.customs.form(form.kind()) == form) == good,
                    Moral::Nothing | Moral::Shun(_) => false,
                },
            })
        }
        Slot::Hero => {
            let old = before.telling.hero;
            let gone = old.is_none_or(|h| match h.who {
                _ if h.land != world.homeland => true,
                Named::Person(p) => !world.person(p).is_resident(),
                Named::House(h) => !world.household(h).is_resident(),
            });
            gone && told.hero.is_some()
        }
        Slot::Number => {
            let was = before.telling.number;
            let step = [was.more(), was.fewer()].contains(&Some(told.number));
            let made = world.events.get(now.event).expect("logged");
            let causes = made.causes.iter().filter_map(|c| world.events.get(*c));
            let mut like = causes.filter(|e| e.tick > facts.tick);
            step || like.any(|e| is_of(facts.about, e))
        }
        Slot::When => nobody_born_by(facts.tick) && told.when > before.telling.when,
        Slot::Place => {
            let gods = world.gods.as_ref().expect("gods");
            told.place.land == world.homeland
                && match told.place.spot {
                    Spot::Ruin(k) => {
                        let mut built = world.works.built.iter();
                        built.any(|w| w.kind == k && !w.stands())
                    }
                    Spot::Work(k) => world.works.built.iter().any(|w| w.kind == k && w.stands()),
                    Spot::Shrine => gods.shrines.iter().any(|s| s.stands()),
                    _ => true,
                }
        }
        Slot::Lesson => match told.lesson {
            Moral::Keep(form) => speaks_for(world, form) > 0,
            Moral::Nothing | Moral::Shun(_) => false,
        },
    }
}

fn is_told(kind: &EventKind) -> bool {
    use EventKind::*;
    matches!(
        kind,
        TaleBorn { .. }
            | TaleMadeUp { .. }
            | TaleHeard { .. }
            | TaleChanged { .. }
            | TalesMerged { .. }
            | TaleTaught { .. }
            | TeachingRenewed { .. }
            | TeachingSplit { .. }
            | TaleForgotten { .. }
            | DreamPassedOver { .. }
            | RuinFound { .. }
    )
}

/// Whether a sentence is one that a person could have said: no key or name of the code,
/// no gap, and no name told twice.
fn is_plain(words: &str) -> bool {
    let of_words = |c: char| c.is_alphanumeric() || " ,;:.'\"()-".contains(c);
    let letters: Vec<char> = words.chars().collect();
    let mut twos = letters.windows(2);
    let glued = twos.any(|two| two[0].is_lowercase() && two[1].is_uppercase());
    let gap = ["  ", " ,", " ;", "one of us were"];
    words.chars().all(of_words) && !glued && !gap.iter().any(|g| words.contains(g))
}

/// Everything about the stories of a year, right at its end.
fn look(realm: &Realm, heard: &mut [usize; 4], counted: &mut Counted) {
    let (lands, now) = (realm.lands(), realm.tick());
    for (n, world) in lands.iter().enumerate() {
        for (held, id, tale, facts) in held(world) {
            counted.held += 1;
            let words = narrate::told(world, &tale);
            if !is_plain(&words) {
                counted.odd.push(words.clone());
            }
            if now - facts.tick > OLD {
                counted.old += 1;
                if now == YEARS * YEAR {
                    counted.words.push(words);
                }
                let told = &tale.telling;
                for (slot, end) in [
                    (
                        Slot::Doer,
                        match told.doer {
                            // Everybody named is somebody else, but not every kind of blame.
                            Some(Doer::Somebody(who)) => match who.who {
                                Named::Person(_) => "a dead one".into(),
                                Named::House(_) => "a house".into(),
                            },
                            other => format!("{other:?}"),
                        },
                    ),
                    (Slot::Number, format!("{:?}", told.number)),
                    (Slot::Place, format!("{:?}", told.place.spot)),
                ] {
                    *counted.ends.entry((slot, end)).or_default() += 1;
                }
            }
            let tales = world.tales.as_ref().expect("stories");
            // Families are seen off after the stories of the year were told.
            let left_before = |p: &PersonId| {
                let last = world.events.history(*p).last().copied();
                let last = last.and_then(|e| world.events.get(e)).map(|e| e.tick);
                !world.person(*p).is_resident() && last != Some(now)
            };
            let everybody = (0..world.people.len() as u32).map(PersonId);
            let mut knowing = everybody.filter(|p| tales.knows(*p, held.seat));
            if let Some(gone) = knowing.find(left_before) {
                let what = format!("{id} is still known to {gone}, who is gone");
                counted.wrong.push(what);
            }
            *counted.about.entry(kind_of(facts.about)).or_default() += 1;
            counted.made_up += usize::from(facts.root == Root::MadeUp);
            counted.found += usize::from(facts.root == Root::Found);
            counted.wrong.extend(unrooted(lands, id, &facts));
        }
        let tales = world.tales.as_ref().expect("stories");
        for event in world.events.iter().skip(heard[n]) {
            if is_told(&event.kind) {
                let words = narrate::describe(world, event);
                if !is_plain(&words) {
                    counted.odd.push(words);
                }
            }
            let (tale, slot) = match &event.kind {
                EventKind::TaleChanged { tale, slot } => (*tale, *slot),
                other => {
                    match other {
                        EventKind::TaleHeard { .. } => counted.heard += 1,
                        EventKind::TalesMerged { .. } => counted.merged += 1,
                        EventKind::TaleTaught { .. } => counted.taught += 1,
                        EventKind::RuinFound { right, .. } => {
                            counted.finds += 1;
                            counted.misread += usize::from(!right);
                        }
                        _ => {}
                    }
                    continue;
                }
            };
            let dreamt = event.causes.iter().any(|c| {
                let deed = world.events.get(*c).and_then(|e| e.kind.deed());
                matches!(deed, Some((_, Command::Dream { .. })))
            });
            if dreamt {
                counted.dreams += 1;
                continue;
            }
            let after = tales.get(tale.nth).expect("made");
            let before = after.from[0].expect("a telling before");
            let before = tales.get(before.nth).expect("made");
            let facts = tales.facts(after).expect("facts");
            *counted.changes.entry(slot).or_default() += 1;
            let last = world.events.get(before.event).expect("logged").tick;
            let patient = event.tick - last >= BETWEEN_CHANGES;
            let possible = was_possible(world, facts, before, after, slot);
            if event.tick != now || !patient || !possible {
                let what = (&before.telling, &after.telling);
                counted
                    .wrong
                    .push(format!("{tale}: {slot:?} could not be: {what:?}"));
            }
            if matches!(slot, Slot::Doer | Slot::Lesson) {
                if !could_be(world, facts, before, after, slot) {
                    let told = &after.telling;
                    let what = format!("{tale}: {slot:?} is not what the village holds: {told:?}");
                    counted.wrong.push(what);
                }
                let others = lands.iter().filter(|w| w.homeland != world.homeland);
                for other in others.filter(|w| !w.residents.is_empty()) {
                    counted.elsewhere += 1;
                    let could = could_be(other, facts, before, after, slot);
                    counted.possible_elsewhere += usize::from(could);
                }
            }
        }
        heard[n] = world.events.len();
    }
    // One root in two villages, more than 300 years on.
    let mut by_root: BTreeMap<TaleId, Vec<Tale>> = BTreeMap::new();
    for (_, _, tale, facts) in lands.iter().flat_map(held) {
        if now - facts.tick >= 300 * YEAR {
            by_root.entry(tale.first).or_default().push(tale);
        }
    }
    for told in by_root.values() {
        for (n, a) in told.iter().enumerate() {
            for b in &told[n + 1..] {
                counted.pairs += 1;
                for slot in a.telling.differs(&b.telling) {
                    counted.differ += 1;
                    *counted.by_slot.entry(slot).or_default() += 1;
                }
            }
        }
    }
}

/// One world of all lands, looked at every year and saved and loaded once a century.
fn lived(seed: u64, years: i64) -> Counted {
    let player = PLAYERS[seed as usize % PLAYERS.len()];
    let mut realm = realm(seed, WithMyths::On);
    let mut counted = Counted::default();
    let mut heard = [0; 4];
    for year in 1..=years {
        for _ in 0..360 {
            for land in Homeland::ALL {
                if let Some(command) = player.acts(realm.land(land)) {
                    realm.apply(land, command);
                }
            }
            realm.advance_days(1);
        }
        look(&realm, &mut heard, &mut counted);
        if year % 100 == 0 {
            let bytes = RealmArchive::new(realm.clone()).to_bytes();
            let loaded = RealmArchive::from_bytes(&bytes).expect("a save loads");
            let loaded = loaded.sim(TRUNK).expect("the trunk");
            assert!(loaded == realm, "seed {seed}: another world after loading");
            realm = loaded;
        }
    }
    counted
        .wrong
        .iter_mut()
        .for_each(|w| w.insert_str(0, &format!("seed {seed}: ")));
    counted
}

fn show(name: &str, all: &Counted) {
    println!("{name}: {} tellings held at year ends", all.held);
    println!(
        "  made up {:.1} %, found {:.1} %",
        percent(all.made_up, all.held),
        percent(all.found, all.held)
    );
    for (about, n) in &all.about {
        println!("  about {about}: {:.1} %", percent(*n, all.held));
    }
    println!("  changes {:?}, dreams {}", all.changes, all.dreams);
    println!(
        "  heard {}, merged {}, taught {}, finds {} of which misread {}",
        all.heard, all.merged, all.taught, all.finds, all.misread
    );
    println!(
        "  doer and lesson possible in another village: {} of {} = {:.1} %",
        all.possible_elsewhere,
        all.elsewhere,
        percent(all.possible_elsewhere, all.elsewhere)
    );
    println!(
        "  {} pairs of one root after 300 years differ in {:.2} of 6 slots: {:?}",
        all.pairs,
        all.differ as f64 / all.pairs.max(1) as f64,
        all.by_slot
    );
    println!("  of {} older than 200 years:", all.old);
    for ((slot, end), n) in &all.ends {
        println!("    {slot:?} {end}: {:.1} %", percent(*n, all.old));
    }
    for words in &all.words {
        println!("  \"{words}\"");
    }
    println!("  wrong: {}, odd: {}", all.wrong.len(), all.odd.len());
}

/// These worlds one after the other. The gate asks for all ten together; here each half
/// of them has to pass by itself, which is no easier, and two tests can run at once.
fn worlds(seeds: RangeInclusive<u64>) -> Counted {
    let mut all = Counted::default();
    let name = format!("seeds {seeds:?}");
    for seed in seeds {
        let counted = lived(seed, YEARS);
        show(&format!("seed {seed}"), &counted);
        all.add(counted);
    }
    show(&name, &all);
    all
}

fn y1(all: &Counted) {
    assert!(
        all.wrong.is_empty(),
        "{:#?}",
        &all.wrong[..all.wrong.len().min(20)]
    );
    assert!(
        percent(all.made_up, all.held) <= 30.0,
        "too much is made up"
    );
    let founding = all.about.get("founding").copied().unwrap_or(0);
    assert!(percent(founding, all.held) <= 10.0, "too many foundings");
    for (about, n) in &all.about {
        assert!(percent(*n, all.held) <= 40.0, "too much about {about}");
    }
    let odd = &all.odd[..all.odd.len().min(20)];
    assert!(odd.is_empty(), "{odd:#?}");
}

/// Old stories do not all end alike.
fn y3_ends(all: &Counted) {
    for ((slot, end), n) in &all.ends {
        let share = percent(*n, all.old);
        assert!(
            share <= 40.0,
            "{slot:?} is {end} in {share:.1} % of old stories"
        );
    }
}

fn y2(all: &Counted) {
    assert!(all.pairs > 0, "no story lived so long in two villages");
    let differ = all.differ as f64 / all.pairs as f64;
    assert!((2.0..=4.0).contains(&differ), "{differ:.2} slots differ");
    let elsewhere = percent(all.possible_elsewhere, all.elsewhere);
    assert!(
        elsewhere <= 60.0,
        "{elsewhere:.1} % would have been possible anywhere"
    );
}

fn y1_and_y2(seeds: RangeInclusive<u64>) {
    let all = worlds(seeds);
    y1(&all);
    y2(&all);
    y3_ends(&all);
}

#[test]
fn y1_and_y2_hold_in_four_lands_and_on_their_road_with_seeds_1_to_5() {
    y1_and_y2(1..=5);
}

#[test]
fn y1_and_y2_hold_in_four_lands_and_on_their_road_with_seeds_6_to_10() {
    y1_and_y2(6..=10);
}

// ---- Y3, its first half -----------------------------------------------------

/// For so long after it was first taught a form is watched.
const WATCHED: usize = 40;

/// The form of every custom in every land at each year end, and what was taught first
/// in which land and year although it was not in force.
type Forms = Vec<[Vec<Form>; 4]>;

fn forms(seed: u64, years: usize, myths: WithMyths) -> (Forms, Vec<(usize, usize, Form)>) {
    let mut realm = realm(seed, myths);
    let (mut forms, mut taught) = (Forms::new(), Vec::new());
    let mut read = [0; 4];
    for year in 0..years {
        realm.advance(YEAR);
        let all = |w: &World| CustomKind::ALL.map(|k| w.customs.form(k)).to_vec();
        for (n, world) in realm.lands().iter().enumerate() {
            for event in world.events.iter().skip(read[n]) {
                let EventKind::TaleTaught { tale } = event.kind else {
                    continue;
                };
                let tales = world.tales.as_ref().expect("stories");
                let tale = tales.get(tale.nth).expect("made");
                if let Moral::Keep(form) = tale.telling.lesson
                    && world.customs.form(form.kind()) != form
                {
                    taught.push((n, year, form));
                }
            }
            read[n] = world.events.len();
        }
        let lands = realm.lands();
        forms.push([0, 1, 2, 3].map(|n| all(&lands[n])));
    }
    (forms, taught)
}

/// What was taught that was not in force, the years after it, and in how many of them
/// the form was kept with stories and without.
fn kept(seeds: RangeInclusive<u64>) -> [usize; 4] {
    let mut sum = [0; 4];
    for seed in seeds {
        let (told, taught) = forms(seed, 200, WithMyths::On);
        let (plain, _) = forms(seed, 200, WithMyths::Off);
        let mut here = [taught.len(), 0, 0, 0];
        for (land, year, form) in taught {
            for year in (year + 1)..(year + 1 + WATCHED).min(told.len()) {
                here[1] += 1;
                here[2] += usize::from(told[year][land].contains(&form));
                here[3] += usize::from(plain[year][land].contains(&form));
            }
        }
        println!("seed {seed}: taught, years after, kept with and without: {here:?}");
        sum.iter_mut().zip(here).for_each(|(s, h)| *s += h);
    }
    sum
}

/// Over 200 years instead of 600. Splits, the other half of the gate, are for the time
/// when villages found others. The rules were set by seeds 1 to 4. When all ten were
/// first run, on gods and ties not yet finished, those four gave 1.62, seeds 5 to 10
/// by themselves 1.49 and all together 1.53: the margin is thin.
#[test]
fn y3_what_is_taught_is_kept_more_often_than_without_stories() {
    let halves = std::thread::scope(|s| {
        let halves = [1..=5, 6..=10].map(|seeds| s.spawn(move || kept(seeds)));
        halves.map(|h| h.join().expect("a world failed"))
    });
    let [teachings, years, with, without] = [0, 1, 2, 3].map(|n| halves[0][n] + halves[1][n]);
    println!(
        "{teachings} taught that were not in force: kept in {:.1} % of the {years} years after, {:.1} % without stories",
        percent(with, years),
        percent(without, years)
    );
    assert!(teachings > 0);
    assert!(2 * with >= 3 * without, "{with} against {without} years");
}
