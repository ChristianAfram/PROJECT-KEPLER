//! What the pages of a person and of a house say of their ties and feuds.
//!
//! Every word is from `World::ties`, `stories::ties_of`, `stories::life_of` or
//! the log; nothing about anybody is made up here.

use kepler_sim::clock::Date;
use kepler_sim::events::EventKind;
use kepler_sim::people::Person;
use kepler_sim::stories::{life_of, ties_of};
use kepler_sim::ties::{Feud, TieKind, Trait};
use kepler_sim::{EventId, HouseholdId, PersonId, World};

use super::super::faith;
use super::pages::{Block, Section, Tone, count, household_link, link_to, person_link};
use crate::ui::{Selection, date_text};

/// As many of those close to somebody as their page names.
pub const MOST_CLOSE: usize = 6;

/// The friends, loves and grudges of somebody, the strongest first.
pub fn close_to(world: &World, person: PersonId) -> Vec<(PersonId, TieKind, i32)> {
    let close = |k: TieKind| matches!(k, TieKind::Friend | TieKind::Love | TieKind::Grudge);
    ties_of(world, person)
        .into_iter()
        .filter(|felt| close(felt.tie.kind))
        .take(MOST_CLOSE)
        .map(|felt| (felt.tie.to, felt.tie.kind, felt.tie.warmth))
        .collect()
}

/// What they are to each other, and how much of it.
fn degree(kind: TieKind, warmth: i32) -> &'static str {
    let strength = warmth.abs();
    match kind {
        TieKind::Friend if strength >= 800 => "a close friend",
        TieKind::Friend if strength >= 600 => "a good friend",
        TieKind::Friend => "a friend",
        TieKind::Love if strength >= 700 => "deeply loved",
        TieKind::Love if strength >= 450 => "loved",
        TieKind::Love => "still dear",
        TieKind::Grudge if strength >= 700 => "bitterly resented",
        TieKind::Grudge if strength >= 550 => "resented",
        _ => "not forgiven",
    }
}

fn meaning(of: Trait) -> &'static str {
    match of {
        Trait::Generous => "gives even to those who mean nothing to them",
        Trait::Stubborn => "never forgets a wrong",
        Trait::Restless => "is the first to leave",
        Trait::Proud => "takes every slight hard",
    }
}

/// Somebody's temper, a sentence for each thing in their nature.
fn temper(world: &World, person: PersonId) -> Option<String> {
    let nature = world.ties.as_ref()?.nature(person);
    let traits: Vec<Trait> = nature.traits().collect();
    if traits.is_empty() {
        return Some("Of an even temper.".into());
    }
    let each = |t: &Trait| format!("{}: {}.", faith::raised(t.name()), meaning(*t));
    let sentences: Vec<String> = traits.iter().map(each).collect();
    Some(sentences.join(" "))
}

/// What brought a tie about: what its event cites first, if that tells more
/// than how the village began.
fn reason(world: &World, why: EventId) -> String {
    let event = world.events.get(why);
    let cause = event
        .and_then(|e| world.events.get(*e.causes.first()?))
        .filter(|c| !matches!(c.kind, EventKind::Founding));
    match cause {
        Some(cause) => format!("After this: {}", faith::told(world, cause)),
        None => "The day it began".into(),
    }
}

/// The nature of a person, who is close to them and the feud of their house.
pub fn of_person(world: &World, person: &Person, blocks: &mut Vec<Block>) {
    let Some(temper) = temper(world, person.id) else {
        return;
    };
    blocks.push(Block::Text(temper, Tone::Ink));
    blocks.push(Block::Heading("Close to them".into()));
    let close = close_to(world, person.id);
    if close.is_empty() {
        blocks.push(Block::Note("Nobody in particular.".into()));
    }
    let ties = world.ties.as_ref();
    for (to, kind, warmth) in close {
        let other = world.person(to);
        let gone = if other.is_resident() {
            ""
        } else if other.is_dead() {
            ", now dead"
        } else {
            ", now gone"
        };
        let Some(tie) = ties.and_then(|t| t.get(person.id, to)) else {
            continue;
        };
        let what = degree(kind, warmth);
        let since = Date::at(tie.since).year;
        blocks.push(Block::Bond {
            what: faith::raised(&format!("{what} since year {since}{gone}")),
            name: other.name(),
            person: to,
            why: reason(world, tie.why),
            event: tie.why,
        });
    }
    let feud = ties.and_then(|t| Some(&t.feuds[t.feud_of(world, person.household)?]));
    if let Some(feud) = feud {
        blocks.push(Block::Heading("Their house is in a feud".into()));
        if let Some(other) = against(world, feud, person.household) {
            blocks.push(household_link(world, other, Some("With")));
        }
        blocks.extend(link_to(world, feud.latest));
    }
}

/// The other house of a feud.
fn against(world: &World, feud: &Feud, home: HouseholdId) -> Option<HouseholdId> {
    let houses = feud.heads.map(|head| world.person(head).household);
    houses.into_iter().find(|h| *h != home)
}

/// The feud of a house: with whom, since when, over what and who carries it.
pub fn of_household(world: &World, home: HouseholdId, blocks: &mut Vec<Block>) {
    let Some(ties) = &world.ties else { return };
    let theirs = |f: &&Feud| f.heads.iter().any(|h| world.person(*h).household == home);
    // The open one, or else the last that was.
    let open = ties.feuds.iter().filter(theirs).find(|f| f.is_open());
    let Some(feud) = open.or_else(|| ties.feuds.iter().rfind(theirs)) else {
        return;
    };
    let heading = if feud.is_open() {
        "Feud"
    } else {
        "A feud that is over"
    };
    blocks.push(Block::Heading(heading.into()));
    if let Some(other) = against(world, feud, home) {
        blocks.push(household_link(world, other, Some("With")));
    }
    blocks.push(Block::Note(format!("Since {}", date_text(feud.since))));
    blocks.push(Block::Note("What started it:".into()));
    blocks.extend(link_to(world, feud.began));
    let cause = world.events.get(feud.began).and_then(|e| e.causes.first());
    blocks.extend(cause.and_then(|c| link_to(world, *c)));
    if feud.latest != feud.began {
        blocks.push(Block::Note("Taken up:".into()));
        blocks.extend(link_to(world, feud.latest));
    }
    if let Some(ended) = feud.ended {
        blocks.push(Block::Note("How it ended:".into()));
        blocks.extend(link_to(world, ended));
    } else {
        for head in feud.heads {
            blocks.push(person_link(world, head, Some("Carried by")));
        }
    }
}

/// The sentences of somebody's life, oldest first, the latest `limit` of them.
pub fn their_life(world: &World, person: PersonId, limit: usize, blocks: &mut Vec<Block>) {
    let life = life_of(world, person);
    let title = format!("Their life ({})", count(life.len(), "event", "events"));
    blocks.push(Block::Fold(Section::Life, title));
    if life.len() > limit {
        blocks.push(Block::More);
    }
    let from = life.len().saturating_sub(limit);
    blocks.extend(life[from..].iter().map(|sentence| Block::Link {
        lead: None,
        words: sentence.text.clone(),
        to: Selection::Event(sentence.event),
    }));
    blocks.push(Block::FoldEnd);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::inspector::pages::{Index, page};
    use kepler_sim::clock::YEAR;
    use kepler_sim::{Bonds, Homeland, Sim, Tradition, WithGods};

    fn lived() -> &'static Sim {
        static SIM: std::sync::OnceLock<Sim> = std::sync::OnceLock::new();
        SIM.get_or_init(|| forty_years(7))
    }

    fn forty_years(seed: u64) -> Sim {
        let sim = Sim::found_among(Homeland::Valley, seed, Tradition::Living, WithGods::Off);
        let mut sim = sim.with_ties(Bonds::On);
        sim.advance(40 * YEAR);
        sim
    }

    fn of(world: &World, selection: Selection) -> Vec<Block> {
        let mut index = Index::default();
        index.update(&world.events);
        page(world, None, &index, selection, 20)
            .expect("a page")
            .blocks
    }

    fn links(blocks: &[Block]) -> Vec<(&str, Selection)> {
        let mut links = Vec::new();
        for block in blocks {
            match block {
                Block::Link { words, to, .. } => links.push((words.as_str(), *to)),
                Block::Bond {
                    name,
                    person,
                    why,
                    event,
                    ..
                } => links.extend([
                    (name.as_str(), Selection::Person(*person)),
                    (why.as_str(), Selection::Event(*event)),
                ]),
                _ => {}
            }
        }
        links
    }

    #[test]
    fn a_person_s_page_names_their_nature_and_who_is_close_to_them() {
        let world = lived().world();
        let friendly = |p: &&PersonId| close_to(world, **p).len() >= 2;
        let id = *world.residents.iter().find(friendly).expect("friends");
        let blocks = of(world, Selection::Person(id));
        let temper = temper(world, id).expect("ties");
        assert!(blocks.contains(&Block::Text(temper, Tone::Ink)));
        let links = links(&blocks);
        for (to, kind, warmth) in close_to(world, id) {
            // One entry says all of it.
            let words = faith::raised(degree(kind, warmth));
            let of_them: Vec<&Block> = blocks
                .iter()
                .filter(|b| matches!(b, Block::Bond { person, .. } if *person == to))
                .collect();
            let [
                Block::Bond {
                    what, name, why, ..
                },
            ] = of_them[..]
            else {
                panic!("one entry, not {of_them:?}");
            };
            assert!(
                what.starts_with(&words) && what.contains(" since year "),
                "{what}"
            );
            assert_eq!(*name, world.person(to).name());
            assert!(!why.contains("became friends"), "{why}");
            let why = world
                .ties
                .as_ref()
                .and_then(|t| t.get(id, to))
                .expect("tie");
            assert!(links.iter().any(|l| l.1 == Selection::Event(why.why)));
        }
        let life = life_of(world, id);
        let last = life.last().expect("a life");
        assert!(links.contains(&(last.text.as_str(), Selection::Event(last.event))));
        // Long lists are folded; what they are and whom they love is not.
        let at = |wanted: &dyn Fn(&Block) -> bool| blocks.iter().position(wanted);
        let close = at(&|b| *b == Block::Heading("Close to them".into()));
        let family = at(&|b| matches!(b, Block::Fold(Section::Family, _)));
        assert!(close.expect("close") < family.expect("folded family"));
    }

    #[test]
    fn each_thing_in_a_nature_has_a_sentence_of_its_own() {
        let world = lived().world();
        let ties = world.ties.as_ref().expect("ties");
        let many = |p: &&PersonId| ties.nature(**p).traits().count() >= 2;
        let id = *world.residents.iter().find(many).expect("two natures");
        let text = temper(world, id).expect("ties");
        let count = ties.nature(id).traits().count();
        assert_eq!(text.matches(": ").count(), count, "{text}");
        assert_eq!(text.matches('.').count(), count, "{text}");
        assert!(!text.contains(", and "), "{text}");
    }

    #[test]
    fn a_house_in_a_feud_says_with_whom_since_when_and_why() {
        let has_a_feud = |sim: &Sim| {
            let ties = sim.world().ties.as_ref().expect("ties");
            ties.feuds.iter().any(|f| f.is_open())
        };
        let sim = (7..=12).map(forty_years).find(has_a_feud);
        let sim = sim.expect("a feud in one of six valleys");
        let world = sim.world();
        let ties = world.ties.as_ref().expect("ties");
        let feud = ties.feuds.iter().find(|f| f.is_open()).expect("a feud");
        let homes = feud.heads.map(|h| world.person(h).household);
        let blocks = of(world, Selection::Household(homes[0]));
        let links = links(&blocks);
        let to = |wanted: Selection| links.iter().any(|(_, t)| *t == wanted);
        assert!(blocks.contains(&Block::Heading("Feud".into())));
        assert!(to(Selection::Household(homes[1])));
        assert!(to(Selection::Event(feud.began)));
        assert!(to(Selection::Person(feud.heads[1])));
        assert!(blocks.contains(&Block::Note(format!("Since {}", date_text(feud.since)))));
        let member = world.household(homes[0]).members.first();
        if let Some(member) = member {
            let theirs = of(world, Selection::Person(*member));
            assert!(theirs.contains(&Block::Heading("Their house is in a feud".into())));
        }
    }

    #[test]
    fn without_ties_the_pages_are_as_they_were() {
        let sim = Sim::found_among(Homeland::Valley, 7, Tradition::Living, WithGods::Off);
        let world = sim.world();
        let blocks = of(world, Selection::Person(world.residents[0]));
        assert!(blocks.contains(&Block::Heading("History".into())));
        assert!(!blocks.iter().any(|b| matches!(b, Block::Fold(..))));
    }
}
