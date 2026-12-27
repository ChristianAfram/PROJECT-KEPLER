//! What a village tells, in words. A telling is six slots, and every word here comes
//! from them.

use super::{capitalise, one_work, place, title};
use crate::events::{Event, EventKind, Find};
use crate::gods::God;
use crate::tales::{
    About, Crowd, Facts, Hero, Moral, Named, Root, Scene, Slot, Spot, Tale, TaleId, Tales, Telling,
    When,
};
use crate::world::World;

/// A story as it is told here, one sentence without a full stop: "Many of us went hungry
/// in the village; Ada Holm died of it; it was the doing of the rival god; a village does
/// well that shares its store by head; this was in year 34".
pub fn told(world: &World, tale: &Tale) -> String {
    let Some(facts) = world.tales.as_ref().and_then(|t| t.facts(tale)) else {
        return "a story nobody remembers".into();
    };
    telling(world, facts.about, &tale.telling)
}

/// The same of a telling by itself, as somebody knows it who was told no more.
pub fn telling(world: &World, about: About, told: &Telling) -> String {
    let mut words = format!(
        "{} {}",
        capitalise(what(about, told.number)),
        scene(world, about, told.place)
    );
    if let Some(hero) = told.hero {
        words += &format!("; {}", deed(about, &called(world, hero)));
    }
    if let Some(god) = told.doer {
        words += &format!("; it was {}", behind(god));
    }
    match told.lesson {
        Moral::Nothing => {}
        lesson => words += &format!("; {}", moral(lesson)),
    }
    words += &format!("; this was {}", when(told.when));
    words
}

/// A story in a few words, to be told from others in a list: what it is of, who is
/// named or how many, and when, last. With `changed`, what that slot now says, as
/// somebody would tell it who tells it otherwise.
pub fn headline(world: &World, about: About, told: &Telling, changed: Option<Slot>) -> String {
    let who = || match told.hero {
        Some(hero) => deed(about, &called(world, hero)),
        None => format!("{} of us", number(told.number).trim_end_matches(" of us")),
    };
    let mut words = capitalise(subject(about));
    words += ": ";
    words += &match changed {
        None | Some(Slot::When) => who(),
        Some(Slot::Hero) => format!("your way, {}", who()),
        Some(Slot::Doer) => match told.doer {
            Some(god) => format!("your way, it was {}", behind(god)),
            None => "your way, no god had a hand in it".into(),
        },
        Some(Slot::Number) => format!(
            "your way, {} of us",
            number(told.number).trim_end_matches(" of us")
        ),
        Some(Slot::Place) => format!("your way, {}", scene(world, about, told.place)),
        Some(Slot::Lesson) => match told.lesson {
            Moral::Nothing => "your way, it teaches nothing".into(),
            lesson => format!("your way, {}", moral(lesson)),
        },
    };
    if told.place.land != world.homeland && changed != Some(Slot::Place) {
        words += &format!(", {}", told.place.land.profile().place);
    }
    words += &match told.when {
        When::Year(year) => format!(", year {year}"),
        other => format!(", {}", when(other)),
    };
    words
}

/// What a god did, as those who tell it say. The reader is the player.
fn behind(god: God) -> &'static str {
    match god {
        God::You => "your doing",
        God::Rival => "the doing of the rival god",
    }
}

fn when(when: When) -> String {
    match when {
        When::Year(year) => format!("in year {year}"),
        When::Grandparents => "in our grandparents' time".into(),
        When::LongAgo => "long ago".into(),
    }
}

fn spot(spot: Spot) -> String {
    match spot {
        Spot::Village => "in the village".into(),
        Spot::Houses => "among the houses".into(),
        Spot::Store => "at the common store".into(),
        Spot::Fields => "in the fields".into(),
        Spot::River => "by the river".into(),
        Spot::Work(work) => format!("at the {}", work.title()),
        Spot::Ruin(work) => format!("by the ruin of the {}", work.title()),
        Spot::Shrine => "at the shrine".into(),
    }
}

fn scene(world: &World, about: About, at: Scene) -> String {
    let mut words = spot(at.spot);
    // Everybody knows that the first day was here.
    if at.land != world.homeland || about == About::Founding {
        words += &format!(" of {}", at.land.profile().place);
    }
    words
}

fn number(number: Crowd) -> &'static str {
    match number {
        Crowd::One => "one of us",
        Crowd::Few => "a few of us",
        Crowd::Many => "many of us",
        Crowd::Most => "most of us",
        Crowd::All => "all of us",
    }
}

fn what(about: About, heads: Crowd) -> String {
    let who = number(heads);
    match about {
        About::Founding => format!("{who} came and built the first houses"),
        About::Hunger => format!("{who} went hungry"),
        About::Fever => format!("{who} lay ill with fever"),
        About::Fire => format!("{who} lost a home to fire"),
        About::Gift => format!("{who} were given what no neighbour had"),
        About::Newcomers => {
            let who = who.trim_end_matches(" of us");
            format!("{who} came from far away to live with us")
        }
        About::Leaving => format!("{who} left and did not turn round"),
        About::Raised(work) => format!("{who} saw the {} finished", work.title()),
        About::Lost(work) => format!("{who} saw the {} fall to ruin", work.title()),
        About::ShrineRaised(god) => format!("{who} saw a shrine to {} finished", title(god)),
        About::ShrineLost(god) => format!("{who} saw the shrine to {} fall to ruin", title(god)),
        About::Way(_) => format!("{who} began to live as we do"),
    }
}

/// The part somebody had in it.
fn deed(about: About, name: &str) -> String {
    match about {
        About::Founding => format!("{name} was among the first"),
        About::Hunger | About::Fever => format!("{name} died of it"),
        About::Fire => format!("{name} lost theirs first"),
        About::Gift => format!("{name} was the first to give thanks"),
        About::Newcomers => format!("{name} came first"),
        About::Leaving => format!("{name} went first"),
        About::Raised(_) => format!("{name} had thought of it"),
        About::Lost(_) => format!("{name} had once thought of it"),
        About::ShrineRaised(_) | About::ShrineLost(_) => format!("{name} prayed there"),
        About::Way(_) => format!("{name} was the first to want it so"),
    }
}

/// What somebody in a story is called here, "somebody" if nobody could say.
pub(crate) fn hero_name(world: &World, tales: &Tales, hero: Hero) -> String {
    let here = hero.land == world.homeland;
    let from_afar = tales.names.get(&hero);
    let name = match hero.who {
        _ if !here => from_afar.cloned(),
        Named::Person(id) => world.people.get(id.index()).map(|p| p.name()),
        Named::House(id) => super::household_name(world, Some(id)),
    };
    name.unwrap_or("somebody".into())
}

fn called(world: &World, hero: Hero) -> String {
    let tales = world.tales.as_ref();
    tales.map_or("somebody".into(), |t| hero_name(world, t, hero))
}

fn moral(lesson: Moral) -> String {
    match lesson {
        Moral::Nothing => "nothing".into(),
        Moral::Keep(form) => format!("a village does well that {}", form.practice()),
        Moral::Shun(work) => format!("{} brings no luck", one_work(work)),
    }
}

/// "the hunger", to follow "the story of".
fn subject(about: About) -> String {
    match about {
        About::Founding => "the founding".into(),
        About::Hunger => "the hunger".into(),
        About::Fever => "the fever".into(),
        About::Fire => "the fire".into(),
        About::Gift => "the gift".into(),
        About::Newcomers => "the newcomers".into(),
        About::Leaving => "those who left".into(),
        About::Raised(work) => format!("how the {} was built", work.title()),
        About::Lost(work) => format!("how the {} was lost", work.title()),
        About::ShrineRaised(god) => format!("how the shrine to {} was built", title(god)),
        About::ShrineLost(god) => format!("how the shrine to {} was lost", title(god)),
        About::Way(form) => format!("why the village {}", form.practised()),
    }
}

/// What one slot says, to follow "is now".
fn value(world: &World, about: About, told: &Telling, slot: Slot) -> String {
    match slot {
        Slot::Doer => told.doer.map_or("nobody", title).into(),
        Slot::Hero => told.hero.map_or("nobody".into(), |h| called(world, h)),
        Slot::Number => number(told.number).trim_end_matches(" of us").into(),
        Slot::When => when(told.when),
        Slot::Place => scene(world, about, told.place),
        Slot::Lesson => match told.lesson {
            Moral::Nothing => "nothing".into(),
            lesson => format!("that {}", moral(lesson)),
        },
    }
}

/// What a slot stands for, to come before "was".
fn meaning(slot: Slot) -> &'static str {
    match slot {
        Slot::Doer => "who was behind it",
        Slot::Hero => "who is named in it",
        Slot::Number => "how many it befell",
        Slot::When => "when it was",
        Slot::Place => "where it was",
        Slot::Lesson => "what it teaches",
    }
}

fn look_up(world: &World, id: TaleId) -> Option<(&Tale, &Facts)> {
    let tales = world.tales.as_ref()?;
    let tale = tales.get(id.nth).filter(|_| id.home == world.homeland)?;
    Some((tale, tales.facts(tale)?))
}

fn story_of(world: &World, id: TaleId) -> String {
    let about = look_up(world, id).map(|(_, facts)| facts.about);
    about.map_or("an old story".into(), |a| {
        format!("the story of {}", subject(a))
    })
}

/// A dream as a thing.
pub(super) fn dreamt(world: &World, tale: TaleId, slot: Slot) -> String {
    let story = story_of(world, tale);
    format!("a dream of {story}, and of {}", meaning(slot))
}

/// What somebody decided to tell, to follow their name.
pub(super) fn chosen(world: &World, tale: TaleId, change: Option<Slot>) -> String {
    let story = story_of(world, tale);
    match change {
        None => format!("chose to tell {story} as it was told to them"),
        Some(slot) => format!("chose to tell {story}, and another way {}", meaning(slot)),
    }
}

/// Every event that is about a story.
pub(super) fn happened(world: &World, event: &Event) -> String {
    match event.kind {
        EventKind::TaleBorn { tale } => match look_up(world, tale) {
            Some((t, f)) => {
                let words = telling(world, f.about, &t.telling);
                let of = subject(f.about);
                format!("the village began to tell of {of}: \"{words}\"")
            }
            None => "the village began to tell a story".into(),
        },
        EventKind::TaleMadeUp { tale } => match look_up(world, tale) {
            Some((t, f)) => {
                let words = telling(world, f.about, &t.telling);
                let of = subject(f.about);
                format!("the village made up a story of {of} that never was: \"{words}\"")
            }
            None => "the village made up a story".into(),
        },
        EventKind::TaleHeard { tale, from, .. } => format!(
            "people from {} brought {}",
            from.profile().place,
            story_of(world, tale)
        ),
        EventKind::TaleChanged { tale, slot } => changed(world, tale, slot),
        EventKind::TalesMerged { tale } => {
            let story = story_of(world, tale);
            format!("two stories of one kind became one, {story}")
        }
        EventKind::TaleTaught { tale } => {
            let story = story_of(world, tale);
            format!(
                "the village began to bring its children up on {story}{}",
                taught(world, tale)
            )
        }
        EventKind::TeachingRenewed { tale } => {
            let story = story_of(world, tale);
            format!(
                "the village went on teaching {story}{}",
                taught(world, tale)
            )
        }
        EventKind::TeachingSplit { tale, from, .. } => {
            let (story, place) = (story_of(world, tale), from.profile().place);
            format!("the village began to teach {story} otherwise than {place} does")
        }
        EventKind::TaleForgotten { tale } => {
            format!("nobody told {} any more", story_of(world, tale))
        }
        EventKind::DreamPassedOver { tale, slot } => {
            let story = story_of(world, tale);
            let who = super::whose(world, event);
            let other = event.people.get(1).map(|p| super::named(world, *p));
            format!(
                "{who}, had dreamt of {}, but the village went by what {} says of {story}",
                meaning(slot),
                other.unwrap_or("an elder".into())
            )
        }
        EventKind::RuinFound {
            find,
            read_as,
            right,
        } => found(world, find, read_as, right),
        // Only stories come here, see `narrate::sentence`.
        _ => format!("something is told in {}", place(world)),
    }
}

/// ", that a village does well that ...", if there is a lesson in it.
fn taught(world: &World, id: TaleId) -> String {
    match look_up(world, id).map(|(tale, _)| tale.telling.lesson) {
        None | Some(Moral::Nothing) => String::new(),
        Some(lesson) => format!(": {}", moral(lesson)),
    }
}

fn changed(world: &World, id: TaleId, slot: Slot) -> String {
    let now = look_up(world, id);
    let before = now.and_then(|(tale, _)| look_up(world, tale.from[0]?));
    let (Some((now, facts)), Some((before, _))) = (now, before) else {
        return format!("{} changed", story_of(world, id));
    };
    let value = |told| value(world, facts.about, told, slot);
    let says = match slot {
        Slot::Doer => "now has it that behind it was",
        Slot::Hero => "now names",
        Slot::Number => "now has it that it befell",
        Slot::When => "now has it that it was",
        Slot::Place => "now has it that it happened",
        Slot::Lesson => "now teaches",
    };
    let (story, new) = (story_of(world, id), value(&now.telling));
    match value(&before.telling).as_str() {
        "nobody" | "nothing" => format!("{story} {says} {new}"),
        old => format!("{story} {says} {new}, and no longer {old}"),
    }
}

fn found(world: &World, find: Find, read_as: About, right: bool) -> String {
    let what = match find {
        Find::Work(at) => world.works.built.get(at as usize).map(|w| w.kind.title()),
        Find::Shrine(_) => Some("shrine"),
    };
    let rightly = if right { "rightly" } else { "wrongly" };
    format!(
        "people came upon the ruin of the {} and {rightly} saw in it the story of {}",
        what.unwrap_or("houses"),
        subject(read_as)
    )
}

/// What a story goes back to, as the log knows it, for whoever may know.
pub fn root(facts: &Facts) -> &'static str {
    match facts.root {
        Root::Lived => "lived",
        Root::Found => "found",
        Root::MadeUp => "made up",
    }
}
