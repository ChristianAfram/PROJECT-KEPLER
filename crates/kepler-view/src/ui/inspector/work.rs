//! What the pages say about what a village builds, and the powers that are
//! pointed at something. Data only, like the rest of the pages.
//!
//! What a work is worth is asked of `Works::gains`, never written here. What an
//! idea waits for is asked of the sim as well: the rules of who builds when are
//! its own.

use kepler_sim::customs::Tradition;
use kepler_sim::ledger::Money;
use kepler_sim::narrate::grouped;
use kepler_sim::people::{Occupation, Person, Place, Status};
use kepler_sim::systems::fire::REBUILD_MINUTES;
use kepler_sim::systems::works::waits_for;
use kepler_sim::works::{Gains, SOUND, Stage, WHOLE, Wait, Work, WorkKind, Works};
use kepler_sim::{Command, Event, EventKind, HouseholdId, Mark, PersonId, World};

use super::super::{Selection, date_text};
use super::pages::{Block, Index, Page, Tone, count, event_link, history, link_to, person_link};

/// Builders named on the page of a work.
const MAX_BUILDERS: usize = 8;

/// A power pointed at something, as a button on its page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Deed {
    Strike(Mark),
    Heal(PersonId),
    /// Opens the choice of what to whisper.
    Whisper(PersonId),
    /// Not a power: takes the camera to a work.
    Look(WorkKind, u32),
}

impl Deed {
    pub fn words(self) -> &'static str {
        match self {
            Self::Strike(_) => "Strike with lightning",
            Self::Heal(_) => "Heal",
            Self::Whisper(_) => "Whisper an idea",
            Self::Look(..) => "Look at it",
        }
    }

    /// What will happen.
    pub fn tip(self) -> &'static str {
        match self {
            Self::Strike(Mark::Home(_)) => "Lightning on this house. It may burn down.",
            Self::Strike(Mark::Work(_)) => "Lightning on this work. It may burn or fall.",
            Self::Strike(Mark::Store) => "Lightning on the old store. Food in it may burn.",
            Self::Heal(_) => "Give them back their health",
            Self::Whisper(_) => "Put something to build into their head",
            Self::Look(..) => "Take the view there",
        }
    }

    /// A command of the power behind it, for its price.
    pub fn priced_as(self) -> Option<Command> {
        match self {
            Self::Strike(at) => Some(Command::Strike { at }),
            Self::Heal(person) => Some(Command::Heal { person }),
            Self::Whisper(person) => Some(Command::Inspire {
                person,
                work: WorkKind::ALL[0],
            }),
            Self::Look(..) => None,
        }
    }

    /// The command it sends at once; `None` where there is more to ask first.
    pub fn command(self) -> Option<Command> {
        match self {
            Self::Heal(person) => Some(Command::Heal { person }),
            Self::Strike(_) | Self::Whisper(_) | Self::Look(..) => None,
        }
    }
}

/// What it is for, and what that does.
pub fn about(kind: WorkKind) -> &'static str {
    match kind {
        WorkKind::Storehouse => {
            "Stone walls keep the common store dry and free of mice, so less of it spoils."
        }
        WorkKind::Channel => {
            "It leads river water to the fields, so a dry summer takes less of the crop."
        }
        WorkKind::Mill => {
            "It grinds by water, or by oxen where the river gives none. More of each harvest is eaten, and flour sells."
        }
        WorkKind::Smithy => "Iron for ploughs, axes and hooks, so an hour of work gets more done.",
        WorkKind::Clearing => {
            "Woods, scrub and stones are cleared away, so there is more to plough and graze."
        }
        WorkKind::Healer => {
            "The sick are nursed and children born there, so fewer die of illness or birth."
        }
        WorkKind::Barn => {
            "Hay, shelter, smoke and salt, so more animals live through the winter and less meat spoils."
        }
        WorkKind::Hall => {
            "The village meets, learns and trades there, so its craft and timber sell better."
        }
        WorkKind::Kiln => {
            "Bricks and tiles that do not burn, and jars that keep food from going bad."
        }
        WorkKind::DungYard => "The dung of the herd rots there and feeds the fields.",
        WorkKind::SaltPans => "Salt keeps meat and fish through the year.",
        WorkKind::Wells => "They reach water that a dry summer does not.",
        WorkKind::Boatyard => "Boats that go out beyond the shallows for fish.",
        WorkKind::CartShed => "Where there is a path, a driver takes two loads instead of one.",
        WorkKind::Walls => "They are twice as hard to storm.",
        WorkKind::TallyHouse => "Who owes what is written down there.",
    }
}

/// The same in a few words, to choose by.
fn good_for(kind: WorkKind) -> &'static str {
    match kind {
        WorkKind::Storehouse => "Less of the store spoils",
        WorkKind::Channel => "Water for the fields in dry years",
        WorkKind::Mill => "More food from each harvest",
        WorkKind::Smithy => "Iron tools, more done in an hour",
        WorkKind::Clearing => "More fields and grazing",
        WorkKind::Healer => "Fewer die of illness and birth",
        WorkKind::Barn => "More hay, fewer animals lost",
        WorkKind::Hall => "Craft and timber sell better",
        WorkKind::Kiln => "Fewer fires, less food spoiled",
        WorkKind::DungYard => "More from each field",
        WorkKind::SaltPans => "Less of the store spoils",
        WorkKind::Wells => "Water for the fields in dry years",
        WorkKind::Boatyard => "Fish from beyond the shallows",
        WorkKind::CartShed => "Two loads for every driver",
        WorkKind::Walls => "Harder to storm",
        WorkKind::TallyHouse => "Debts are written down",
    }
}

fn which(nth: u32) -> &'static str {
    match nth {
        0 => "",
        1 => "second ",
        _ => "third ",
    }
}

/// "the second clearing".
pub fn name(work: &Work) -> String {
    format!("the {}{}", which(work.nth), work.kind.title())
}

fn capital(mut words: String) -> String {
    if let Some(first) = words.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    words
}

fn state(work: &Work) -> &'static str {
    match work.stage {
        Stage::Building => "being built",
        Stage::Standing if work.condition < SOUND => "worn",
        Stage::Standing => "standing",
        Stage::Ruined => "in ruins",
    }
}

pub fn link(world: &World, index: usize, lead: Option<String>) -> Option<Block> {
    let work = world.works.built.get(index)?;
    Some(Block::Link {
        lead,
        words: format!("{} ({})", capital(name(work)), state(work)),
        to: Selection::Work(index as u32),
    })
}

/// What `work` is worth by itself, as it is or, unbuilt, as it will be.
fn gains(work: &Work) -> Gains {
    let mut alone = *work;
    if !alone.stands() {
        (alone.stage, alone.condition) = (Stage::Standing, WHOLE);
    }
    Works {
        built: vec![alone],
        ..Works::default()
    }
    .gains()
}

fn worth(world: &World, work: &Work, blocks: &mut Vec<Block>) {
    let gains = gains(work);
    // With whether more of it is better.
    let all = [
        ("Land and grazing", gains.land, true),
        ("Harvests", gains.harvest, true),
        ("Work in the fields", gains.toil, true),
        ("Lost to bad summers", gains.drought_loss, false),
        ("Store that spoils", gains.spoiling, false),
        ("Craft and timber pay", gains.craft, true),
        ("Risk of dying", gains.risk, false),
        ("Animals lost", gains.herd_loss, false),
        ("Hay made", gains.hay, true),
    ];
    let changed: Vec<_> = all.into_iter().filter(|g| g.1 != 1000).collect();
    if changed.is_empty() {
        return;
    }
    blocks.push(Block::Heading(if work.stands() {
        "What it gives now".into()
    } else {
        "What it will give".into()
    }));
    blocks.extend(changed.into_iter().map(|(name, value, more)| Block::Fact {
        name,
        value: format!("{:+}%", ((value - 1000) as f64 / 10.0).round()),
        tone: if (value > 1000) == more {
            Tone::Good
        } else {
            Tone::Bad
        },
    }));
    if gains.caravans > 1 && world.homeland.profile().caravans.is_some() {
        blocks.push(Block::Fact {
            name: "Caravans at a time",
            value: gains.caravans.to_string(),
            tone: Tone::Good,
        });
    }
}

/// Those at a building site in the hour last recorded.
fn builders(world: &World) -> Vec<PersonId> {
    let there = |id: &PersonId| world.person(*id).place == Place::Site;
    world.residents.iter().copied().filter(there).collect()
}

fn at_work(world: &World, blocks: &mut Vec<Block>) {
    let there = builders(world);
    if there.is_empty() {
        blocks.push(Block::Note("Nobody is at work there just now.".into()));
        return;
    }
    let mut words = format!(
        "{} at work in the past hour",
        count(there.len(), "person", "people")
    );
    // The sim sends them to one place, whatever they build there.
    if !world.works.burnt.is_empty() {
        words += ", some of them on burnt houses";
    }
    blocks.push(Block::Note(words));
    let named = there.iter().take(MAX_BUILDERS);
    blocks.extend(named.map(|p| person_link(world, *p, None)));
}

fn when(world: &World, id: Option<&kepler_sim::EventId>) -> String {
    let event = id.and_then(|id| world.events.get(*id));
    event.map_or_else(|| "not yet".into(), |e| date_text(e.tick))
}

/// The idea that a work came of: a cause of its beginning.
fn idea_of<'w>(world: &'w World, begun: &Event) -> Option<&'w Event> {
    let causes = begun.causes.iter().filter_map(|id| world.events.get(*id));
    let mut ideas = causes.filter(|c| matches!(c.kind, EventKind::IdeaCame { .. }));
    ideas.next()
}

pub fn page(world: &World, index: &Index, at: u32, limit: usize) -> Option<Page> {
    let work = world.works.built.get(at as usize)?;
    let mut blocks = vec![Block::Text(about(work.kind).into(), Tone::Ink)];
    match work.stage {
        Stage::Building => {
            blocks.push(Block::Bar {
                name: "Built",
                permille: work.progress(),
                tone: Tone::Good,
            });
            at_work(world, &mut blocks);
        }
        Stage::Standing => {
            let worn = work.condition < SOUND;
            blocks.push(Block::Bar {
                name: "Sound",
                permille: work.condition.clamp(0, WHOLE),
                tone: if worn { Tone::Bad } else { Tone::Good },
            });
            if worn {
                blocks.push(Block::Text(
                    "It is worn and gives less than it did.".into(),
                    Tone::Bad,
                ));
            }
        }
        Stage::Ruined => blocks.push(Block::Text(
            "It is a ruin and gives nothing. It can be built again on its stones.".into(),
            Tone::Bad,
        )),
    }
    let mut deeds = vec![Deed::Look(work.kind, work.nth)];
    if work.stage != Stage::Ruined {
        deeds.insert(0, Deed::Strike(Mark::Work(at)));
    }
    blocks.push(Block::Deeds(deeds));
    worth(world, work, &mut blocks);

    blocks.push(Block::Heading("Whose idea".into()));
    match work.champion {
        Some(id) => blocks.push(person_link(world, id, None)),
        None => blocks.push(Block::Note("Nobody's in particular.".into())),
    }
    blocks.push(Block::Heading("Why".into()));
    if let Some(begun) = world.events.get(work.begun) {
        match idea_of(world, begun) {
            Some(idea) => {
                blocks.push(event_link(world, idea));
                let causes = idea.causes.iter();
                blocks.extend(causes.filter_map(|id| link_to(world, *id)));
            }
            None => {
                let causes = begun.causes.iter();
                blocks.extend(causes.filter_map(|id| link_to(world, *id)));
            }
        }
    }

    let events = index.work(work, at);
    let finished = events.iter().rev().find(|id| {
        let event = world.events.get(**id);
        **id > work.begun && event.is_some_and(|e| matches!(e.kind, EventKind::WorkFinished { .. }))
    });
    blocks.push(Block::Fact {
        name: "Begun",
        value: when(world, Some(&work.begun)),
        tone: Tone::Ink,
    });
    blocks.push(Block::Fact {
        name: "Finished",
        value: when(world, finished),
        tone: Tone::Ink,
    });
    history(world, &mut blocks, &events, limit);
    Some(Page {
        title: capital(name(work)),
        subtitle: capital(state(work).into()),
        follow: false,
        blocks,
    })
}

/// What somebody would have to choose from: all that the village can still
/// build.
pub fn buildable(works: &Works) -> Vec<WorkKind> {
    let room = |kind: &WorkKind| {
        let up = works.built.iter();
        let up = up.filter(|w| w.kind == *kind && w.stage != Stage::Ruined);
        (up.count() as u32) < kind.most()
    };
    WorkKind::ALL.into_iter().filter(room).collect()
}

/// Whether ideas can lead anywhere here.
fn builds(world: &World) -> bool {
    world.customs.tradition == Tradition::Living
}

/// What the village page says about building and burning.
pub fn in_the_village(world: &World, blocks: &mut Vec<Block>) {
    blocks.push(Block::Heading("What they have built".into()));
    let built = world.works.built.len();
    blocks.extend((0..built).filter_map(|n| link(world, n, None)));
    if built == 0 {
        blocks.push(Block::Note(if builds(world) {
            "Nothing yet but their houses.".into()
        } else {
            "They keep the founders' ways and build nothing but houses.".into()
        }));
    }
    if let Some(idea) = world.works.idea {
        blocks.push(Block::Heading("An idea".into()));
        blocks.push(Block::Link {
            lead: Some(format!("Since {}", date_text(idea.since))),
            words: format!(
                "{} wants a {}",
                world.person(idea.person).name(),
                idea.kind.title()
            ),
            to: Selection::Person(idea.person),
        });
        blocks.push(Block::Note(waiting(waits_for(world))));
        blocks.push(Block::Fact {
            name: "Village chest",
            value: format!("{} pence", grouped(world.money.balance(Money::Treasury))),
            tone: Tone::Ink,
        });
    }
    if !world.works.burnt.is_empty() {
        blocks.push(Block::Heading("Burnt houses".into()));
        for burnt in &world.works.burnt {
            let home = world.last_holder(burnt.plot);
            let Some(home) = home.and_then(|h| world.households.get(h.index())) else {
                continue;
            };
            blocks.push(Block::Link {
                lead: world.events.get(burnt.event).map(|e| date_text(e.tick)),
                words: format!(
                    "The {} household's house, {} to rebuild",
                    home.surname,
                    work_left(burnt.left)
                ),
                to: Selection::Household(home.id),
            });
        }
    }
}

/// What stands in the way of the idea there is, as the sim itself judges it.
fn waiting(wait: Option<Wait>) -> String {
    match wait {
        None => "Nothing stands in its way. They decide as the month ends.".into(),
        Some(Wait::Homes) => "It waits: burnt houses are built up first.".into(),
        Some(Wait::Work { kind, nth }) => format!(
            "It waits: the {}{} is being built.",
            which(nth),
            kind.title()
        ),
        Some(Wait::Shrine) => "It waits: a shrine is being built.".into(),
        Some(Wait::Hunger) => "It waits: too many are short of food.".into(),
        Some(Wait::Hands { people }) => format!(
            "It waits: the village has {} too few to keep it up.",
            count(people, "person", "people")
        ),
        Some(Wait::Money { pence }) => {
            format!("It waits for {} pence more in the chest.", grouped(pence))
        }
    }
}

/// How far a burnt house stands again.
fn rebuilt(left: i64) -> Block {
    let whole = REBUILD_MINUTES;
    Block::Bar {
        name: "Rebuilt",
        permille: ((whole - left) * 1000 / whole).clamp(0, 1000) as i32,
        tone: Tone::Good,
    }
}

/// "12 hours of work", from minutes.
fn work_left(minutes: i64) -> String {
    let hours = (minutes.max(0) + 59) / 60;
    count(hours as usize, "hour of work", "hours of work")
}

/// What the page of a person says about building.
pub fn of_person(world: &World, person: &Person, blocks: &mut Vec<Block>) {
    let idea = world.works.idea.filter(|i| i.person == person.id);
    if let Some(idea) = idea {
        blocks.push(Block::Heading("Carries an idea".into()));
        blocks.push(Block::Link {
            lead: Some(format!("Since {}", date_text(idea.since))),
            words: format!("The village should have a {}", idea.kind.title()),
            to: Selection::Event(idea.event),
        });
    }
    let theirs: Vec<_> = world
        .works
        .built
        .iter()
        .enumerate()
        .filter(|(_, w)| w.champion == Some(person.id))
        .collect();
    if !theirs.is_empty() {
        blocks.push(Block::Heading("Built on their idea".into()));
        blocks.extend(theirs.iter().filter_map(|(n, _)| link(world, *n, None)));
    }
}

/// The powers that can be pointed at this person.
pub fn for_person(world: &World, person: &Person) -> Option<Block> {
    if person.status != Status::Resident {
        return None;
    }
    let mut deeds = vec![Deed::Heal(person.id)];
    if person.occupation != Occupation::Child && builds(world) {
        deeds.push(Deed::Whisper(person.id));
    }
    Some(Block::Deeds(deeds))
}

/// The house of a household: burnt, or open to lightning.
pub fn of_household(world: &World, id: HouseholdId, blocks: &mut Vec<Block>) {
    let Some(plot) = world.households.get(id.index()).and_then(|h| h.plot) else {
        return;
    };
    let Some(burnt) = world.works.burnt.iter().find(|b| b.plot == plot) else {
        blocks.push(Block::Deeds(vec![Deed::Strike(Mark::Home(plot))]));
        return;
    };
    blocks.push(Block::Text(
        format!(
            "Their house is burnt and they live with the neighbours. {} will see it stand again.",
            capital(work_left(burnt.left))
        ),
        Tone::Bad,
    ));
    blocks.push(rebuilt(burnt.left));
    blocks.extend(link_to(world, burnt.event));
}

/// Put the question a button asks where the button was.
pub fn ask(page: &mut Page, world: &World, asked: Deed) {
    let holds = |b: &Block| matches!(b, Block::Deeds(d) if d.contains(&asked));
    let Some(at) = page.blocks.iter().position(holds) else {
        return;
    };
    let mut question = Vec::new();
    match asked {
        Deed::Strike(mark) => {
            let words = match mark {
                Mark::Home(plot) => {
                    let home = world.last_holder(plot);
                    let home = home.and_then(|h| world.households.get(h.index()));
                    let whose = home.map_or("this", |h| h.surname.as_str());
                    format!("Strike the {whose} house? They will live, the house may not.")
                }
                Mark::Work(index) => {
                    let work = world.works.built.get(index as usize);
                    let what = work.map_or_else(|| "it".into(), name);
                    format!("Strike {what}? It may not come through.")
                }
                Mark::Store => "Strike the old store? Food in it may burn.".into(),
            };
            question.push(Block::Text(words, Tone::Bad));
            question.push(Block::Confirm(Command::Strike { at: mark }));
        }
        Deed::Whisper(person) => {
            let Some(known) = world.people.get(person.index()) else {
                return;
            };
            question.push(Block::Heading(format!("Whisper to {}", known.given)));
            // Above the choices, where it is seen without scrolling.
            question.push(Block::Cancel);
            if let Some(idea) = world.works.idea {
                question.push(Block::Note(format!(
                    "{} already wants a {}. A whisper takes its place.",
                    world.person(idea.person).name(),
                    idea.kind.title()
                )));
            }
            let kinds = buildable(&world.works);
            if kinds.is_empty() {
                question.push(Block::Note("There is nothing left to build.".into()));
            }
            question.extend(kinds.into_iter().map(|work| Block::Choice {
                command: Command::Inspire { person, work },
                title: capital(work.title().into()),
                about: good_for(work),
            }));
        }
        Deed::Heal(_) | Deed::Look(..) => return,
    }
    page.blocks.splice(at..=at, question);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bridge::world_at;
    use kepler_sim::EventId;
    use kepler_sim::clock::{DAY, Tick};
    use kepler_sim::works::{Burnt, Idea};
    use kepler_sim::world::StoreBand;

    use super::super::pages::{PAGE, page};

    /// The works are made by hand, to know what the pages have to say, in a copy of a
    /// lived-in world.
    fn world() -> World {
        world_at(7, 3, [5, 1], 9, false).world().clone()
    }

    fn work(world: &World, kind: WorkKind, stage: Stage) -> Work {
        Work {
            kind,
            nth: 0,
            stage,
            since: DAY as Tick,
            condition: WHOLE,
            done: 30,
            wanted: 120,
            champion: Some(world.residents[0]),
            begun: EventId(5),
            event: EventId(5),
        }
    }

    fn shown(world: &World, selection: Selection) -> Page {
        let mut index = Index::default();
        index.update(&world.events);
        page(world, None, &index, selection, PAGE).expect("a page")
    }

    fn says(page: &Page, part: &str) -> bool {
        page.blocks.iter().any(|b| match b {
            Block::Heading(w) | Block::Note(w) | Block::Text(w, _) => w.contains(part),
            Block::Link { words, .. } => words.contains(part),
            _ => false,
        })
    }

    fn deeds(page: &Page) -> Vec<Deed> {
        let blocks = page.blocks.iter();
        blocks
            .filter_map(|b| match b {
                Block::Deeds(d) => Some(d.clone()),
                _ => None,
            })
            .flatten()
            .collect()
    }

    fn links(page: &Page) -> Vec<Selection> {
        let blocks = page.blocks.iter();
        blocks
            .filter_map(|b| match b {
                Block::Link { to, .. } => Some(*to),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_page_of_a_work_says_what_for_whose_why_and_how_far() {
        let mut world = world();
        let mill = work(&world, WorkKind::Mill, Stage::Building);
        world.works.built = vec![mill];
        let builder = world.residents[1];
        world.people[builder.index()].place = Place::Site;
        let got = shown(&world, Selection::Work(0));
        assert_eq!(
            (got.title.as_str(), got.subtitle.as_str()),
            ("The mill", "Being built")
        );
        assert!(says(&got, about(WorkKind::Mill)));
        assert!(got.blocks.contains(&Block::Bar {
            name: "Built",
            permille: 250,
            tone: Tone::Good,
        }));
        assert!(says(&got, "1 person at work"));
        let to = links(&got);
        assert!(to.contains(&Selection::Person(builder)));
        assert!(to.contains(&Selection::Person(world.residents[0])), "whose");
        for cause in &world.events.get(EventId(5)).expect("logged").causes {
            assert!(to.contains(&Selection::Event(*cause)), "why");
        }
        assert!(got.blocks.contains(&Block::Fact {
            name: "Finished",
            value: "not yet".into(),
            tone: Tone::Ink,
        }));
        let look = Deed::Look(WorkKind::Mill, 0);
        assert_eq!(deeds(&got), [Deed::Strike(Mark::Work(0)), look]);

        world.works.built[0].stage = Stage::Standing;
        world.works.built[0].condition = SOUND - 1;
        let worn = shown(&world, Selection::Work(0));
        assert_eq!(worn.subtitle, "Worn");
        assert!(says(&worn, "gives less"));
        world.works.built[0].stage = Stage::Ruined;
        let ruin = shown(&world, Selection::Work(0));
        assert_eq!(ruin.subtitle, "In ruins");
        assert_eq!(deeds(&ruin), [look], "a ruin cannot be struck");
        assert!(page(&world, None, &Index::default(), Selection::Work(1), PAGE).is_none());
    }

    #[test]
    fn an_idea_waits_for_what_the_sim_waits_for() {
        let mut world = world();
        world.works.idea = Some(Idea {
            kind: WorkKind::Mill,
            person: world.residents[2],
            since: DAY as Tick,
            event: EventId(5),
        });
        let says_waiting = |w: &World, words: &str| {
            let village = shown(w, Selection::Village);
            assert!(says(&village, words), "{words}: {:?}", waits_for(w));
        };
        let poor = waiting(Some(Wait::Money { pence: 1200 }));
        assert_eq!(poor, "It waits for 1,200 pence more in the chest.");
        world.residents.truncate(50);
        says_waiting(&world, "the village has 10 people too few to keep it up");
        world.economy.store_band = StoreBand::Empty;
        says_waiting(&world, "too many are short of food");
    }

    #[test]
    fn village_person_and_household_tell_of_works_ideas_and_burnt_houses() {
        let mut world = world();
        let (maker, thinker) = (world.residents[0], world.residents[2]);
        let barn = work(&world, WorkKind::Barn, Stage::Standing);
        let hall = work(&world, WorkKind::Hall, Stage::Building);
        world.works.built = vec![barn, hall];
        world.works.idea = Some(Idea {
            kind: WorkKind::Mill,
            person: thinker,
            since: DAY as Tick,
            event: EventId(5),
        });
        let home = world.person(thinker).household;
        let plot = world.household(home).plot.expect("a house");
        world.works.burnt = vec![Burnt {
            plot,
            left: 90,
            event: EventId(5),
        }];

        let village = shown(&world, Selection::Village);
        let name = world.person(thinker).name();
        assert!(says(&village, "The great barn (standing)"));
        assert!(says(&village, &format!("{name} wants a mill")));
        assert!(says(&village, "burnt houses are built up first"));
        assert!(says(&village, "2 hours of work to rebuild"));
        assert!(links(&village).contains(&Selection::Work(1)));
        assert_eq!(deeds(&village), [Deed::Strike(Mark::Store)]);

        assert!(says(
            &shown(&world, Selection::Person(thinker)),
            "should have a mill"
        ));
        let made = shown(&world, Selection::Person(maker));
        assert!(says(&made, "Built on their idea") && links(&made).contains(&Selection::Work(0)));

        let house = shown(&world, Selection::Household(home));
        assert!(says(&house, "Their house is burnt"));
        assert!(deeds(&house).is_empty(), "what is burnt cannot be struck");
        let bar = |b: &Block| {
            matches!(
                b,
                Block::Bar {
                    name: "Rebuilt",
                    permille: 998,
                    ..
                }
            )
        };
        assert!(house.blocks.iter().any(bar));
        world.works.burnt.clear();
        let village = shown(&world, Selection::Village);
        assert!(says(&village, "the village hall is being built"));
        let house = shown(&world, Selection::Household(home));
        assert_eq!(deeds(&house), [Deed::Strike(Mark::Home(plot))]);
    }

    #[test]
    fn a_strike_asks_once_and_a_whisper_offers_what_can_still_be_built() {
        let mut world = world();
        world.works.built = vec![work(&world, WorkKind::Mill, Stage::Standing)];
        let grown = *world
            .residents
            .iter()
            .find(|p| world.person(**p).occupation != Occupation::Child)
            .expect("a grown person");
        let child = *world
            .residents
            .iter()
            .find(|p| world.person(**p).occupation == Occupation::Child)
            .expect("a child");
        let of = |id| deeds(&shown(&world, Selection::Person(id)));
        assert_eq!(of(grown), [Deed::Heal(grown), Deed::Whisper(grown)]);
        assert_eq!(of(child), [Deed::Heal(child)]);

        let mut choosing = shown(&world, Selection::Person(grown));
        ask(&mut choosing, &world, Deed::Whisper(grown));
        let offered: Vec<_> = choosing
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Choice { command, .. } => Some(*command),
                _ => None,
            })
            .collect();
        let expected: Vec<_> = WorkKind::ALL
            .into_iter()
            .filter(|k| *k != WorkKind::Mill)
            .map(|work| Command::Inspire {
                person: grown,
                work,
            })
            .collect();
        assert_eq!(offered, expected);
        let person = grown;
        world.works.idea = Some(Idea {
            kind: WorkKind::Barn,
            person,
            since: 0,
            event: EventId(0),
        });
        let mut over = shown(&world, Selection::Person(grown));
        ask(&mut over, &world, Deed::Whisper(grown));
        assert!(says(
            &over,
            "already wants a great barn. A whisper takes its place."
        ));
        world.works.idea = None;
        // A ruin can be built again.
        world.works.built[0].stage = Stage::Ruined;
        assert!(buildable(&world.works).contains(&WorkKind::Mill));

        world.works.built[0].stage = Stage::Standing;
        let mut struck = shown(&world, Selection::Work(0));
        assert!(!struck.blocks.iter().any(|b| matches!(b, Block::Confirm(_))));
        ask(&mut struck, &world, Deed::Strike(Mark::Work(0)));
        assert!(says(&struck, "Strike the mill?"));
        let at = Mark::Work(0);
        assert!(
            struck
                .blocks
                .contains(&Block::Confirm(Command::Strike { at }))
        );
    }
}
