//! What the pages say of faith: the page of a shrine, what a person holds of the
//! gods, how the village holds with them, and whether what is credited to them
//! is so. Data only, like the rest of the pages.

use kepler_sim::clock::{Date, MONTH, Tick};
use kepler_sim::gods::{Faith, Feeling, God, Shrine, Verdict};
use kepler_sim::people::Person;
use kepler_sim::works::{SOUND, Stage, WHOLE};
use kepler_sim::{Event, EventId, EventKind, Far, Realm, World};

use super::super::{date_text, faith};
use super::pages::{Block, Index, Page, Tone, event_link, far_link};

/// Below this a feeling is not worth a word.
const FELT: i32 = 100;
/// Months the charts look back.
const CHART_MONTHS: i32 = 120;

/// How much of a feeling, after the verb.
fn how(level: i32) -> &'static str {
    match level {
        ..300 => " a little",
        300..600 => "",
        _ => " deeply",
    }
}

/// One or two plain sentences on what somebody holds of a god.
fn holds(name: &str, god: God, faith: Faith) -> String {
    let of = faith::name(god);
    let felt = [(faith.trust, "trusts"), (faith.fear, "fears")];
    let felt: Vec<String> = felt
        .iter()
        .filter(|(level, _)| *level >= FELT)
        .map(|(level, verb)| format!("{verb} {of}{}", how(*level)))
        .collect();
    if felt.is_empty() {
        return format!("{name} neither trusts nor fears {of}.");
    }
    let belief = if faith.believes() {
        "That makes a believer."
    } else {
        "That is not yet belief."
    };
    format!("{name} {}. {belief}", felt.join(" and "))
}

/// What a person believes of each god, and the events that made them.
pub fn of_person(world: &World, realm: Option<&Realm>, person: &Person, blocks: &mut Vec<Block>) {
    let Some(gods) = world.gods.as_ref().filter(|_| person.is_resident()) else {
        return;
    };
    blocks.push(Block::Heading("What they believe".into()));
    let name = person.name();
    let first = name.split(' ').next().unwrap_or(&name);
    for god in God::ALL {
        let Some(faith) = gods.faith(person.id, god).copied() else {
            let of = faith::name(god);
            let words = format!("{first} neither trusts nor fears {of}.");
            blocks.push(Block::Text(words, Tone::Ink));
            continue;
        };
        blocks.push(Block::Text(holds(first, god, faith), Tone::Ink));
        let mut shown = None;
        for feeling in [Feeling::Trust, Feeling::Fear] {
            let why = faith.why(feeling);
            if faith.of(feeling) < FELT || shown == Some(why) {
                continue;
            }
            shown = Some(why);
            blocks.extend(cited(world, realm, why));
        }
        let mut shown = None;
        for feeling in [Feeling::Trust, Feeling::Fear] {
            let Some((words, what)) = loss(first, god, &faith, feeling) else {
                continue;
            };
            if shown != Some(what) {
                shown = Some(what);
                blocks.push(Block::Text(words, Tone::Ink));
                blocks.extend(cited(world, realm, what));
            }
        }
    }
}

/// The way to an event of this land or of another.
fn cited(world: &World, realm: Option<&Realm>, at: Far) -> Option<Block> {
    if at.land == world.homeland {
        let event = world.events.get(at.event)?;
        Some(event_link(world, event))
    } else {
        far_link(realm?, at)
    }
}

/// Why somebody believes less, if the sim knows: what took their belief away,
/// or else what last lowered the feeling.
fn loss(first: &str, god: God, faith: &Faith, feeling: Feeling) -> Option<(String, Far)> {
    let of = faith::name(god);
    let ended = faith.ended(feeling).map(|what| {
        let out = match feeling {
            Feeling::Trust => "trust",
            Feeling::Fear => "fear",
        };
        (
            format!("{first} no longer believes in {of} out of {out}, for this:"),
            what,
        )
    });
    ended.or_else(|| {
        let did = match feeling {
            Feeling::Trust => format!("trust in {of} was last shaken"),
            Feeling::Fear => format!("fear of {of} was last eased"),
        };
        let what = faith.lost(feeling)?;
        Some((format!("{first}'s {did} by this:"), what))
    })
}

/// Trust and fear at the end of each month, from what the village was told had
/// turned, and the year it begins in. Nothing is drawn before the first
/// telling: how things stood then is not known.
fn course(world: &World, told: &[(Tick, i32, i32)], now: (i32, i32)) -> (Vec<f32>, Vec<f32>, i64) {
    let months = world.tick.div_euclid(MONTH) as i32;
    let mut trust = Vec::new();
    let mut fear = Vec::new();
    let first = told.first().map_or(world.tick, |t| t.0);
    let mut since = None;
    for month in (months - CHART_MONTHS).max(0)..months {
        let end = i64::from(month + 1) * MONTH;
        if end < first {
            continue;
        }
        since.get_or_insert(end);
        let last = told.iter().take_while(|t| t.0 <= end).last();
        let level = last.map_or(now, |t| (t.1, t.2));
        trust.push(level.0 as f32);
        fear.push(level.1 as f32);
    }
    trust.push(now.0 as f32);
    fear.push(now.1 as f32);
    (trust, fear, Date::at(since.unwrap_or(world.tick)).year)
}

/// How the village stands with both gods, and how that moved.
pub fn of_village(world: &World, index: &Index, blocks: &mut Vec<Block>) {
    let Some(gods) = &world.gods else {
        return;
    };
    blocks.push(Block::Heading("Faith".into()));
    for god in God::ALL {
        let now = gods.mean(god);
        let of = faith::name(god);
        let words = format!(
            "{}: trust {}%, fear {}%, {} believing.",
            faith::raised(of),
            now.0 / 10,
            now.1 / 10,
            gods.believers(god)
        );
        blocks.push(Block::Text(words, Tone::Ink));
        let (trust, fear, since) = course(world, index.turned(god), now);
        if trust.len() > 2 {
            let caption =
                format!("Trust in {of} (green) and fear (red) since year {since}, up to 100%");
            blocks.push(Block::FaithChart {
                trust,
                fear,
                caption,
            });
        }
    }
}

/// Whether what the village or somebody credits to a god is so.
pub fn verdict(event: &Event, who: &str) -> Option<[Block; 2]> {
    let EventKind::Credited {
        god,
        verdict,
        right,
        ..
    } = event.kind
    else {
        return None;
    };
    let did = match verdict {
        Verdict::Thanks => "thanks",
        Verdict::Blame => "blames",
    };
    let of = faith::name(god);
    let truth = match (right, god) {
        (true, God::You) => "They are right: you did this.",
        (true, God::Rival) => "They are right: the rival god did this.",
        (false, God::You) => "They are wrong: you had no hand in it.",
        (false, God::Rival) => "They are wrong: the rival god had no hand in it.",
    };
    let who = faith::raised(who.trim_end_matches(','));
    let tone = if right { Tone::Good } else { Tone::Bad };
    Some([
        Block::Text(format!("{who} {did} {of} for it."), Tone::Ink),
        Block::Text(truth.into(), tone),
    ])
}

/// Why a ruin is one, as far as its history (oldest first) tells.
fn fallen<'a>(
    get: impl Fn(EventId) -> Option<&'a Event> + Copy,
    history: &[EventId],
    forgotten: bool,
) -> &'static str {
    if forgotten {
        return "Its god is forgotten, and it fell. Nobody will raise it again.";
    }
    let events = history.iter().rev().filter_map(|id| get(*id));
    let mut events = events.skip_while(|e| !matches!(e.kind, EventKind::ShrineRuined { .. }));
    let Some(ruin) = events.next() else {
        return "It lies in ruins.";
    };
    let finished = events
        .find_map(|e| match e.kind {
            EventKind::ShrineFinished { .. } => Some(true),
            EventKind::ShrineBegun { .. } => Some(false),
            _ => None,
        })
        .unwrap_or(false);
    let hungry = ruin.causes.iter().any(|id| {
        get(*id).is_some_and(|e| {
            matches!(
                e.kind,
                EventKind::GranaryEmpty | EventKind::GranaryLow { .. }
            )
        })
    });
    match (finished, hungry) {
        (true, _) => "Nobody came, and it fell. It may rise again on its stones.",
        (false, true) => "Hunger stopped the work before it was done. It may be taken up again.",
        (false, false) => "The work stood still and was given up. It may be taken up again.",
    }
}

/// What a shrine is for, in words a new player needs once.
fn purpose(shrine: &Shrine) -> &'static str {
    match (shrine.god, shrine.built_of) {
        (God::You, Feeling::Trust) => {
            "Built by people who trust you. They come to pray here and leave food for you."
        }
        (God::You, Feeling::Fear) => {
            "Built by people who fear you. They keep fires here so that you will spare them."
        }
        (God::Rival, Feeling::Trust) => {
            "Built by people who trust the rival god. They come to pray and leave food here."
        }
        (God::Rival, Feeling::Fear) => {
            "Built by people who fear the rival god. They keep fires here so that it will spare them."
        }
    }
}

const SHOWN_EVENTS: usize = 12;

pub fn shrine_page(world: &World, index: &Index, at: u32) -> Option<Page> {
    let shrine = world.gods.as_ref()?.shrines.get(at as usize)?;
    let of = faith::name(shrine.god);
    let title = format!("Shrine of {} to {of}", shrine.built_of.name());
    let state = match shrine.stage {
        Stage::Building => "Being built",
        Stage::Standing if shrine.condition < SOUND => "Worn: hardly anybody comes",
        Stage::Standing => "Standing",
        Stage::Ruined => "In ruins",
    };
    let mut blocks = vec![Block::Text(purpose(shrine).into(), Tone::Ink)];
    match shrine.stage {
        Stage::Building => blocks.push(Block::Bar {
            name: "Built",
            permille: shrine.progress(),
            tone: Tone::Good,
        }),
        Stage::Standing => {
            blocks.push(Block::Bar {
                name: "Sound",
                permille: shrine.condition.clamp(0, WHOLE),
                tone: if shrine.condition < SOUND {
                    Tone::Bad
                } else {
                    Tone::Good
                },
            });
            blocks.push(Block::Fact {
                name: "Last visit",
                value: date_text(shrine.last_visit),
                tone: Tone::Ink,
            });
        }
        Stage::Ruined => {
            let forgotten = world
                .gods
                .as_ref()
                .is_some_and(|g| g.of(shrine.god).lost.is_some());
            let get = |id| world.events.get(id);
            let why = fallen(get, index.shrine(at), forgotten);
            blocks.push(Block::Note(why.into()));
        }
    }
    if let Some(begun) = world.events.get(shrine.begun_by) {
        blocks.push(Block::Heading("Why it was begun".into()));
        blocks.push(event_link(world, begun));
        let causes = begun.causes.iter();
        blocks.extend(causes.filter_map(|id| Some(event_link(world, world.events.get(*id)?))));
    }
    blocks.push(Block::Heading("History".into()));
    let events = index.shrine(at).iter().rev().take(SHOWN_EVENTS).copied();
    blocks.extend(events.filter_map(|id| Some(event_link(world, world.events.get(id)?))));
    Some(Page {
        title,
        subtitle: state.into(),
        follow: false,
        blocks,
    })
}

#[cfg(test)]
mod tests {
    use kepler_sim::{Far, Homeland, Sim, Tradition, WithGods};

    use super::*;

    fn read(world: &World) -> Index {
        let mut index = Index::default();
        index.update(&world.events);
        index
    }

    #[test]
    fn a_ruin_says_why_it_is_one() {
        let (god, built_of) = (God::You, Feeling::Trust);
        let shrine = 0;
        let mut log: Vec<Event> = Vec::new();
        let mut add = |kind: EventKind, causes: &[EventId]| {
            let id = EventId(log.len() as u32);
            log.push(Event {
                id,
                tick: 0,
                kind,
                causes: causes.to_vec(),
                people: Vec::new(),
                household: None,
                approximate: false,
            });
            id
        };
        let ruin = EventKind::ShrineRuined {
            shrine,
            god,
            built_of,
        };
        let hunger = add(EventKind::GranaryEmpty, &[]);
        let begun = add(
            EventKind::ShrineBegun {
                shrine,
                god,
                built_of,
            },
            &[],
        );
        let starved = add(ruin.clone(), &[hunger, begun]);
        let finished = add(
            EventKind::ShrineFinished {
                shrine,
                god,
                built_of,
                days: 9,
            },
            &[begun],
        );
        let left = add(ruin, &[finished]);
        let why = |history: &[EventId], forgotten| {
            fallen(|id| log.get(id.0 as usize), history, forgotten)
        };
        assert!(why(&[begun, starved], false).starts_with("Hunger"));
        assert!(why(&[begun, finished, left], false).starts_with("Nobody came"));
        assert!(why(&[begun, finished, left], true).contains("forgotten"));
    }

    #[test]
    fn the_chart_draws_nothing_before_the_first_thing_known() {
        let mut sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        sim.advance(10 * kepler_sim::clock::YEAR);
        let world = sim.world();
        let now = world.gods.as_ref().expect("gods").mean(God::You);
        let turned = |n: u32| {
            let event = world.events.get(EventId(n))?;
            let yours = matches!(
                event.kind,
                EventKind::VillageFaithTurned { god: God::You, .. }
            );
            yours.then_some(event)
        };
        let first = (0..world.events.len() as u32).find_map(turned);
        let first = first.expect("nothing turned in ten years");
        let (trust, fear, since) = course(world, read(world).turned(God::You), now);
        let months = (world.tick - first.tick) / MONTH;
        assert!(
            (trust.len() as i64 - months - 1).abs() <= 1,
            "{}",
            trust.len()
        );
        assert_eq!(trust.len(), fear.len());
        assert!(since >= Date::at(first.tick).year, "{since}");
    }

    #[test]
    fn a_shrine_has_a_page_that_says_whose_it_is_and_how_it_stands() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut world = sim.world().clone();
        assert!(shrine_page(&world, &read(&world), 0).is_none());
        let gods = world.gods.as_mut().expect("gods");
        gods.shrines.push(Shrine {
            god: God::Rival,
            built_of: Feeling::Fear,
            stage: Stage::Building,
            begun: 0,
            since: 0,
            condition: 0,
            done: 1,
            wanted: 4,
            last_visit: 0,
            begun_by: EventId(0),
            event: EventId(0),
        });
        let page = shrine_page(&world, &read(&world), 0).expect("a page");
        assert_eq!(page.title, "Shrine of fear to the rival god");
        assert_eq!(page.subtitle, "Being built");
        let built = |b: &Block| matches!(b, Block::Bar { permille: 250, .. });
        assert!(page.blocks.iter().any(built));
    }

    #[test]
    fn a_person_s_faith_is_said_plainly_and_leads_to_why() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut world = sim.world().clone();
        let id = world.residents[0];
        let why = Far {
            land: world.homeland,
            event: EventId(0),
        };
        // One the sim drew, with the levels and reasons under test.
        let drawn = *world
            .gods
            .as_ref()
            .and_then(|g| g.faith(id, God::You))
            .expect("drawn");
        let of = |trust, fear| {
            let mut faith = drawn;
            (faith.trust, faith.fear) = (trust, fear);
            (faith.trust_why, faith.fear_why) = (why, why);
            faith
        };
        let believer = of(800, 150);
        let unmoved = of(0, 0);
        let gods = world.gods.as_mut().expect("gods");
        gods.faith.insert(id, [believer, unmoved]);
        let mut blocks = Vec::new();
        of_person(&world, None, world.person(id), &mut blocks);
        let said = |words: &str| {
            let is = |b: &Block| matches!(b, Block::Text(t, _) if t.contains(words));
            blocks.iter().any(is)
        };
        assert!(said(
            "trusts you deeply and fears you a little. That makes a believer."
        ));
        assert!(said("neither trusts nor fears the rival god."));
        assert!(blocks.iter().any(|b| matches!(b, Block::Link { .. })));

        let mut village = Vec::new();
        of_village(&world, &read(&world), &mut village);
        assert!(village.len() >= 3);
        let without = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::Off);
        let mut none = Vec::new();
        of_village(without.world(), &read(without.world()), &mut none);
        of_person(without.world(), None, without.world().person(id), &mut none);
        assert!(none.is_empty());
    }

    #[test]
    fn a_credit_says_whether_it_is_right() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut event = sim
            .world()
            .events
            .get(EventId(0))
            .expect("founding")
            .clone();
        assert!(verdict(&event, "the village").is_none());
        event.kind = EventKind::Credited {
            what: EventId(0),
            god: God::You,
            verdict: Verdict::Blame,
            right: false,
        };
        let [who, truth] = verdict(&event, "the village").expect("a verdict");
        assert!(matches!(who, Block::Text(t, _) if t == "The village blames you for it."));
        assert!(matches!(truth, Block::Text(t, Tone::Bad) if t.starts_with("They are wrong")));
    }

    #[test]
    fn who_lost_faith_is_told_what_took_it() {
        let mut sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::On);
        let mut found = None;
        for _ in 0..8 * 360 {
            sim.advance(kepler_sim::clock::DAY);
            let world = sim.world();
            let gods = world.gods.as_ref().expect("gods");
            found = world.residents.iter().find_map(|id| {
                let faith = gods.faith(*id, God::You)?;
                faith.ended(Feeling::Trust).map(|what| (*id, what))
            });
            if found.is_some() {
                break;
            }
        }
        let (id, what) = found.expect("nobody lost faith in eight years");
        let world = sim.world();
        let mut blocks = Vec::new();
        of_person(world, None, world.person(id), &mut blocks);
        let told = blocks.iter().position(|b| {
            let words = "no longer believes in you out of trust";
            matches!(b, Block::Text(t, _) if t.contains(words))
        });
        let told = told.expect("said why");
        let link = world.events.get(what.event).map(|e| event_link(world, e));
        assert_eq!(blocks.get(told + 1), link.as_ref());
    }
}
