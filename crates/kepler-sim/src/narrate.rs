//! Events as sentences. Every `EventKind` is matched explicitly, with no
//! catch-all, so a new kind fails to compile until it has a sentence.
//!
//! Units are shown in human terms: grams become tonnes, micrometres become
//! millimetres, permille becomes percent, and prices are in pence per kg.
//! People are named with their age at the event. Households are named by
//! surname. Only what the event records is said.
//!
//! What happened to people beyond the settlement comes from a coarser model. The
//! sentence says that they were away, and `line` marks it `(approximate)`;
//! whoever uses `describe` alone must do so too.

use crate::clock::Tick;
use crate::commands::{Command, Mark};
use crate::customs::{Form, Lesson};
use crate::events::{
    ArriveReason, DeathReason, Event, EventKind, FoodSource, LeaveReason, Refusal, StockBand,
};
use crate::gods::{Feeling, God, Verdict};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::life::Choice;
use crate::people::Occupation;
use crate::stories;
use crate::works::WorkKind;
use crate::world::{Regime, RiverBand, SoilBand, World};

mod tales;

pub(crate) use tales::hero_name;
pub use tales::{headline, root, telling, told};

/// One plain English sentence, no trailing full stop, no id or date.
pub fn describe(world: &World, event: &Event) -> String {
    let mut words = capitalise(sentence(world, event));
    if event.approximate && !event.people.is_empty() {
        words += &format!(", away from {}", place(world));
    }
    words
}

/// `describe` with id and date in front: `e123 Y4 M09 D30  The harvest ...`.
pub fn line(world: &World, id: EventId) -> String {
    let event = world.events.get(id).expect("event exists");
    let tag = if event.approximate {
        " (approximate)"
    } else {
        ""
    };
    format!(
        "{id} {}  {}{tag}",
        crate::clock::Date::at(event.tick),
        describe(world, event)
    )
}

fn place(world: &World) -> &'static str {
    world.homeland.profile().place
}

fn sentence(world: &World, event: &Event) -> String {
    match &event.kind {
        EventKind::Founding => format!("a village was founded in {}", place(world)),
        EventKind::Command(command) => command_sentence(world, event, God::You, *command),
        EventKind::RivalDeed(command) => command_sentence(world, event, God::Rival, *command),

        EventKind::WeatherTurned { regime } => match regime {
            Regime::Drought if event.causes.len() > 1 => {
                "the imposed drought was kept up".to_string()
            }
            Regime::Drought if !event.causes.is_empty() => {
                format!("Drought was imposed on {}", place(world))
            }
            Regime::Cold if event.causes.len() > 1 => "the imposed cold was kept up".to_string(),
            Regime::Cold if !event.causes.is_empty() => {
                format!("Cold was imposed on {}", place(world))
            }
            Regime::Normal | Regime::Wet if event.causes.len() > 1 => {
                "the fair weather was kept up".to_string()
            }
            Regime::Normal | Regime::Wet if !event.causes.is_empty() => {
                format!("Fair weather was given to {}", place(world))
            }
            Regime::Cold => "the weather turned cold".to_string(),
            Regime::Drought => "the rains failed: drought".to_string(),
            Regime::Dry => "the weather turned dry".to_string(),
            Regime::Normal => "the weather settled to normal".to_string(),
            Regime::Wet => "the weather turned wet".to_string(),
        },
        EventKind::HeavyRain { um } => format!("heavy rain fell, {}", millimetres(*um)),

        EventKind::SoilTurned { band, permille } => {
            let band = match band {
                SoilBand::Parched => "parched",
                SoilBand::Dry => "dry",
                SoilBand::Good => "good",
                SoilBand::Waterlogged => "waterlogged",
            };
            format!(
                "the soil turned {band} at {} of what it can hold",
                percent(*permille)
            )
        }
        EventKind::RiverTurned { band, level_mm } => match band {
            RiverBand::Low => format!("the river fell low at {level_mm} mm"),
            RiverBand::Normal => format!("the river settled to normal at {level_mm} mm"),
            RiverBand::Flood => format!("the river rose into flood at {level_mm} mm"),
        },

        EventKind::FieldsSown { ha, of_ha } => {
            format!("fields were sown on {ha} of {of_ha} ha")
        }
        EventKind::HarvestDone {
            grams,
            lost_grams,
            per_ha_permille,
        } => {
            let mut words = format!(
                "the harvest brought in {} of grain at {} of a perfect season",
                tonnes(*grams),
                percent(*per_ha_permille)
            );
            let lost = tonnes(*lost_grams);
            if lost != tonnes(0) {
                words += &format!(", with {lost} lost");
            }
            words
        }

        EventKind::GranaryLow { days } => {
            format!("the granary will last only {}", days_of(i64::from(*days)))
        }
        EventKind::GranaryEmpty => "the granary is empty".to_string(),
        EventKind::GranaryRecovered { days } => {
            format!(
                "the granary recovered and will last {}",
                days_of(i64::from(*days))
            )
        }
        EventKind::PriceRose { from, to } => {
            format!("the food price rose from {from} to {to} pence per kg")
        }
        EventKind::PriceFell { from, to } => {
            format!("the food price fell from {from} to {to} pence per kg")
        }
        EventKind::HouseholdShort { permille } => format!(
            "{} got only {} of the food it needed",
            house(world, event),
            percent(*permille)
        ),
        EventKind::HouseholdFed => format!("{} got enough food again", house(world, event)),
        EventKind::WorkScarce => format!(
            "{} found that work no longer paid for its food",
            house(world, event)
        ),
        EventKind::WorkReturned => format!(
            "{} found work that paid for food again",
            house(world, event)
        ),

        EventKind::WentHungry => format!("{} went hungry", who(world, event)),
        EventKind::HungerEnded => format!("{} stopped going hungry", who(world, event)),
        EventKind::Weakened => {
            let first = event.causes.first().and_then(|c| world.events.get(*c));
            let of_fever = first.is_some_and(|e| e.kind == EventKind::FellIll);
            let what = if of_fever { "fever" } else { "hunger" };
            format!("{} grew weak from {what}", who(world, event))
        }
        EventKind::Regained => format!("{} regained strength", who(world, event)),

        EventKind::Born => {
            let name = match event
                .people
                .first()
                .and_then(|id| world.people.get(id.index()))
            {
                Some(p) => p.name(),
                None => "someone".to_string(),
            };
            match household_name(world, event.household) {
                Some(h) => format!("{name} was born into {h}"),
                None => format!("{name} was born"),
            }
        }
        EventKind::CameOfAge { occupation } => {
            let who = who(world, event);
            match occupation {
                Occupation::Child => format!("{who} came of age and is still a child"),
                Occupation::Farmer => format!("{who} came of age and took up farming"),
                Occupation::Woodcutter => format!("{who} came of age and took up woodcutting"),
                Occupation::Crafter => format!("{who} came of age and took up crafting"),
                Occupation::Elder => format!("{who} came of age and became an elder"),
                Occupation::Hunter => format!("{who} came of age and took up hunting"),
                Occupation::Fisher => format!("{who} came of age and took up fishing"),
                Occupation::Herder => format!("{who} came of age and took up herding"),
            }
        }
        EventKind::Retired => format!("{} retired from work", who(world, event)),
        EventKind::Married => match (event.people.first(), event.people.get(1)) {
            (Some(a), Some(b)) => format!(
                "{}, married {}",
                aged(world, *a, event.tick),
                aged(world, *b, event.tick)
            ),
            _ => format!("{} married", who(world, event).trim_end_matches(',')),
        },
        EventKind::TakenIn => {
            let home = household_name(world, event.household);
            let home = home.unwrap_or_else(|| "another household".to_string());
            match event.people.len() {
                0 | 1 => format!("{} was taken in by {home}", who(world, event)),
                n => format!(
                    "{} and {} were taken in by {home}",
                    who(world, event),
                    plural(n as i64 - 1, "other", "others")
                ),
            }
        }
        EventKind::Died { reason, .. } => {
            let who = who(world, event);
            match reason {
                DeathReason::Starvation => format!("{who} starved"),
                DeathReason::Weakness => format!("{who} died weakened by hunger"),
                DeathReason::OldAge => format!("{who} died of old age"),
                DeathReason::Misfortune => format!("{who} died of misfortune"),
                DeathReason::Fever => format!("{who} died of the fever"),
            }
        }

        EventKind::Left { reason } => {
            let why = match reason {
                LeaveReason::Hunger => "because of hunger",
                LeaveReason::NoWork => "because there was no work",
                LeaveReason::OwnWill => "because one of them had decided to",
            };
            format!("{} left {} {why}", group(world, event), place(world))
        }
        EventKind::Arrived { reason } => {
            format!(
                "{} arrived in {}, {}",
                group(world, event),
                place(world),
                arrival_reason(*reason)
            )
        }
        EventKind::Returned { reason } => {
            format!(
                "{} returned to {}, {}",
                group(world, event),
                place(world),
                arrival_reason(*reason)
            )
        }

        EventKind::FoodWon {
            source,
            grams,
            permille,
        } => food_won(*source, *grams, *permille),
        EventKind::StockTurned {
            source,
            band,
            permille,
        } => stock_turned(*source, *band, *permille),
        EventKind::CaravanCame { grams, pence } => format!(
            "a caravan sold the village {} of grain for {} pence",
            tonnes(*grams),
            grouped(*pence)
        ),
        EventKind::WinterCame { days_late } => {
            format!("the lasting frost set in{}", off_the_usual(*days_late))
        }
        EventKind::WinterEnded { days_late } => {
            format!("the thaw came{}", off_the_usual(*days_late))
        }
        EventKind::CustomChanged {
            to, lesson, years, ..
        } => custom_changed(*to, *lesson, *years),

        EventKind::CustomKept {
            form,
            lesson,
            years,
        } => {
            let causes = event.causes.iter().filter_map(|c| world.events.get(*c));
            let mut words = causes.filter(|e| matches!(e.kind, EventKind::Answered { .. }));
            let asker = words.next().and_then(|e| e.people.get(1));
            let told = match asker {
                Some(asker) => format!("{} had asked it to", named(world, *asker)),
                None => "its children had been taught".into(),
            };
            format!(
                "even after {}, the village {}, as {told}",
                lived(*lesson, *years),
                form.practice()
            )
        }

        EventKind::CaravanSent { to, grams, .. } => format!(
            "a caravan set out for {} with {} of grain",
            to.profile().place,
            tonnes(*grams)
        ),
        EventKind::CaravanSold { from, grams: 0, .. } => {
            format!("a caravan from {} found no buyer", from.profile().place)
        }
        EventKind::CaravanSold {
            from, grams, pence, ..
        } => format!(
            "a caravan from {} sold the village {} of grain for {} pence",
            from.profile().place,
            tonnes(*grams),
            grouped(*pence)
        ),
        EventKind::CaravanHome {
            from, grams, pence, ..
        } => {
            let unsold = match grams {
                0 => String::new(),
                _ => format!(" and {} unsold", tonnes(*grams)),
            };
            format!(
                "the caravan came back from {} with {} pence{unsold}",
                from.profile().place,
                grouped(*pence)
            )
        }
        EventKind::SetOut { to, .. } => {
            format!("{} set out for {}", group(world, event), to.profile().place)
        }
        EventKind::Settled { from, .. } => format!(
            "{} came from {} and settled in {}",
            group(world, event),
            from.profile().place,
            place(world)
        ),
        EventKind::TurnedAway { from, heads, .. } => {
            if event.people.is_empty() {
                format!(
                    "{} from {} found no place in {} and turned back",
                    plural(i64::from(*heads), "person", "people"),
                    from.profile().place,
                    place(world)
                )
            } else {
                format!(
                    "{} came back from {}, found no place in {} either and went on",
                    group(world, event),
                    from.profile().place,
                    place(world)
                )
            }
        }
        EventKind::WayShown { from, form, .. } => format!(
            "newcomers kept to the way of {}, where the village {}",
            from.profile().place,
            form.practice()
        ),

        EventKind::SettlersCame { households, of } => settlers_came(*households, *of),
        EventKind::FellIll => format!("{} fell ill with fever", who(world, event)),
        EventKind::Recovered => format!("{} recovered from the fever", who(world, event)),

        EventKind::IdeaCame { work } => format!(
            "{} wants the village to have {}",
            who(world, event),
            one_work(*work)
        ),
        EventKind::WorkBegun { work, nth, .. } => {
            format!("the village began {}", a_work(*work, *nth))
        }
        EventKind::WorkFinished { work, nth, days } => format!(
            "{} was finished after {}",
            the_work(*work, *nth),
            days_of(i64::from(*days))
        ),
        EventKind::WorkWorn { work, nth } => {
            format!("{} fell into disrepair", the_work(*work, *nth))
        }
        EventKind::WorkMended { work, nth } => format!("{} was mended", the_work(*work, *nth)),
        EventKind::WorkRuined { work, nth } => {
            format!("{} fell to ruin", the_work(*work, *nth))
        }
        EventKind::LightningStruck { mark } => {
            format!("lightning struck {}", marked(world, event, *mark))
        }
        EventKind::HouseBurned => format!("the house of {} burned down", family(world, event)),
        EventKind::HouseRebuilt => format!("the house of {} stood again", family(world, event)),
        EventKind::StoreBurned { grams } => {
            format!("{} of the common store burned", tonnes(*grams))
        }
        EventKind::Healed => format!("{} was healed by no hand anybody saw", who(world, event)),

        EventKind::GodCame { god, favour } => {
            format!("{} came with the founders and {favour} favour", title(*god))
        }
        EventKind::PowerPaid { god, favour } => format!("it cost {} {favour} favour", title(*god)),
        EventKind::PowerRefused {
            god,
            command,
            price,
            held,
        } if held >= price => format!(
            "{} {} forgotten, and nothing came of {}",
            title(*god),
            if *god == God::You { "were" } else { "was" },
            power(world, event, *command)
        ),
        EventKind::PowerRefused {
            god,
            command,
            price,
            held,
        } => format!(
            "{} had only {held} of the {price} favour that it takes for {}",
            title(*god),
            power(world, event, *command)
        ),
        EventKind::Prayed { god, heads, favour } => format!(
            "{} prayed to {}, which is worth {favour} favour",
            people(*heads),
            title(*god)
        ),
        EventKind::Thanked { god, heads, favour } => format!(
            "{} gave thanks to {}, which is worth {favour} favour",
            people(*heads),
            title(*god)
        ),
        EventKind::OfferingMade { god, grams, favour } => format!(
            "{} offered {} kg of food to {}, which is worth {favour} favour",
            house(world, event),
            grams / 1000,
            title(*god)
        ),
        EventKind::Credited {
            what,
            god,
            verdict,
            right,
        } => credited(world, event, *what, *god, *verdict, *right),
        EventKind::CameToBelieve { god, feeling } => format!(
            "{} came to believe in {} out of {}",
            who_all(world, event),
            title(*god),
            feeling.name()
        ),
        EventKind::LostFaith { god } => format!(
            "{} turned away from {}{}",
            who_all(world, event),
            title(*god),
            unseen(world, event, *god)
        ),
        EventKind::VillageFaithTurned {
            god,
            trust,
            fear,
            believers,
        } => format!(
            "the village now trusts {} at {} and fears {} at {}, with {}",
            title(*god),
            percent(*trust),
            match god {
                God::You => "you",
                God::Rival => "it",
            },
            percent(*fear),
            plural(i64::from(*believers), "believer", "believers")
        ),
        EventKind::ShrineBegun { god, built_of, .. } => {
            format!("the village began {}", shrine("a", *god, *built_of))
        }
        EventKind::ShrineFinished {
            god,
            built_of,
            days,
            ..
        } => format!(
            "{} was finished after {}",
            shrine("the", *god, *built_of),
            days_of(i64::from(*days))
        ),
        EventKind::ShrineWorn { god, built_of, .. } => {
            format!("{} fell into disrepair", shrine("the", *god, *built_of))
        }
        EventKind::ShrineRuined { god, built_of, .. } => {
            format!("{} fell to ruin", shrine("the", *god, *built_of))
        }
        EventKind::FeastHeld {
            god, heads, grams, ..
        } => format!(
            "{} feasted for {} on {} kg of food",
            people(*heads),
            title(*god),
            grams / 1000
        ),
        EventKind::GodForgotten { god } => format!(
            "nobody had believed in {} for a year, and {}",
            title(*god),
            match god {
                God::You => "you were forgotten",
                God::Rival => "it was forgotten",
            }
        ),

        EventKind::FoodShared { .. }
        | EventKind::FoodRefused
        | EventKind::Sheltered
        | EventKind::Befriended
        | EventKind::FellInLove { .. }
        | EventKind::FellOut
        | EventKind::FeudBegan { .. }
        | EventKind::FeudTakenUp { .. }
        | EventKind::FeudEnded { .. }
        | EventKind::IdeaPassedOver { .. } => stories::between(world, event),

        EventKind::TaleBorn { .. }
        | EventKind::TaleMadeUp { .. }
        | EventKind::TaleHeard { .. }
        | EventKind::TaleChanged { .. }
        | EventKind::TalesMerged { .. }
        | EventKind::TaleTaught { .. }
        | EventKind::TeachingRenewed { .. }
        | EventKind::TeachingSplit { .. }
        | EventKind::TaleForgotten { .. }
        | EventKind::DreamPassedOver { .. }
        | EventKind::RuinFound { .. } => tales::happened(world, event),

        EventKind::LifeTaken => format!("you began to live the life of {}", whose(world, event)),
        EventKind::LifeLeft => format!("you left the life of {}", whose(world, event)),
        EventKind::LifeHandedOn { .. } => match event.people.get(1) {
            Some(dead) => format!(
                "{} was dead, and you lived on as {}",
                named(world, *dead),
                whose(world, event)
            ),
            None => format!("you lived on as {}", whose(world, event)),
        },
        EventKind::LineEnded => format!(
            "nobody was left for you to live on in after {}",
            whose(world, event)
        ),
        EventKind::Chosen { choice } => {
            format!("{} {}", who(world, event), chosen(world, *choice))
        }
        EventKind::KeptCompany => match event.people.get(1) {
            Some(other) => format!(
                "{} spent the evening with {}",
                who(world, event),
                named(world, *other)
            ),
            None => format!("{} spent the evening in company", who(world, event)),
        },
        EventKind::CommandRefused { command, why } => format!(
            "nothing came of {}, for {}",
            power(world, event, *command),
            why.words()
        ),
        EventKind::Answered { choice, yes, .. } => {
            let asker = event.people.get(1);
            let asker = asker.map_or("nobody".into(), |p| named(world, *p));
            let what = match choice {
                Choice::Court(_) => "to be courted by",
                Choice::Trade(_) => "to teach their trade to",
                Choice::Forgive(_) => "to make peace with",
                Choice::LeadOut => "to go out into the world with",
                Choice::Tell { .. } => "to tell it as it was told by",
                _ => "to stand by the word of",
            };
            let says = if *yes { "agreed" } else { "refused" };
            format!("{} {says} {what} {asker}", who(world, event))
        }
        EventKind::TradeTaken { from, to } => format!(
            "{} gave up the work of a {} for that of a {}",
            who(world, event),
            from.name(),
            to.name()
        ),
    }
}

/// Why faith went that nothing took: since when there was no sign of the god, or that
/// it did not hear them. Nothing if something of that day cost it.
fn unseen(world: &World, event: &Event, god: God) -> String {
    let causes = event.causes.iter().filter_map(|c| world.events.get(*c));
    let Some(last) = causes.max_by_key(|e| e.tick) else {
        return String::new();
    };
    match last.kind {
        EventKind::Prayed { god: to, .. } if to == god => {
            format!(", for {} had not heard them", title(god))
        }
        EventKind::Credited { god: of, .. } if of == god && last.tick < event.tick => {
            let since = crate::clock::Date::at(last.tick).year;
            format!(", for they had seen nothing since year {since}")
        }
        EventKind::Founding | EventKind::GodCame { .. } => {
            format!(", for they had never seen anything of {}", title(god))
        }
        _ => String::new(),
    }
}

/// The reader is the player, so their god is "you".
fn title(god: God) -> &'static str {
    match god {
        God::You => "you",
        God::Rival => god.title(),
    }
}

fn people(heads: i32) -> String {
    plural(i64::from(heads), "person", "people")
}

fn shrine(article: &str, god: God, built_of: Feeling) -> String {
    format!("{article} shrine of {} to {}", built_of.name(), title(god))
}

/// "Ada Holm, 34", to end a sentence.
fn whose(world: &World, event: &Event) -> String {
    who(world, event).trim_end_matches(',').to_string()
}

/// What somebody decided, to follow their name.
fn chosen(world: &World, choice: Choice) -> String {
    let home = |id| household_name(world, Some(id)).unwrap_or("nobody".into());
    match choice {
        Choice::Trade(trade) => match trade {
            Occupation::Child => "chose to stay a child".into(),
            Occupation::Farmer => "chose the fields".into(),
            Occupation::Woodcutter => "chose to cut wood".into(),
            Occupation::Crafter => "chose a craft".into(),
            Occupation::Elder => "chose to rest from work".into(),
            Occupation::Hunter => "chose the hunt".into(),
            Occupation::Fisher => "chose to fish".into(),
            Occupation::Herder => "chose the herds".into(),
        },
        Choice::Court(who) => format!("chose to court {}", named(world, who)),
        Choice::Refuse(who) => format!("chose to refuse {}", named(world, who)),
        Choice::Give(to) => format!("chose to share food with {}", home(to)),
        Choice::Deny(to) => format!("chose to give {} no food", home(to)),
        Choice::Quarrel(who) => format!("chose to quarrel with {}", named(world, who)),
        Choice::Forgive(who) => format!("chose to forgive {}", named(world, who)),
        Choice::SpeakForWork(work) => format!("chose to speak for {}", one_work(work)),
        Choice::SpeakForCustom(form) => {
            format!("chose to speak for a village that {}", form.practice())
        }
        Choice::Tell { tale, change } => tales::chosen(world, tale, change),
        Choice::Pray(god) => format!("chose to pray to {}", title(god)),
        Choice::TurnAway(god) => format!("chose to turn away from {}", title(god)),
        Choice::Stay => "chose to stay".into(),
        Choice::Go => "chose to go".into(),
        Choice::LeadOut => "chose to lead others out".into(),
    }
}

/// "Ada Holm, 34, wrongly blamed you for this: the granary is empty".
fn credited(
    world: &World,
    event: &Event,
    what: EventId,
    god: God,
    verdict: Verdict,
    right: bool,
) -> String {
    // Whoever does not agree says so next, by name.
    let mut later = world.events.iter().skip(event.id.index() + 1);
    let mut today = later.by_ref().take_while(|e| e.tick == event.tick);
    let divided =
        today.any(|e| matches!(e.kind, EventKind::Credited { what: other, .. } if other == what));
    let by = match event.people.len() {
        0 if divided => "most of the village".to_string(),
        0 => "the village".to_string(),
        _ => who_all(world, event),
    };
    let rightly = if right { "rightly" } else { "wrongly" };
    let did = match verdict {
        Verdict::Thanks => "thanked",
        Verdict::Blame => "blamed",
    };
    // Only ever something earlier, so this comes to an end.
    let earlier = world.events.get(what).filter(|e| e.id < event.id);
    let what = earlier.map_or("something".into(), |e| sentence(world, e));
    format!("{by} {rightly} {did} {} for this: {what}", title(god))
}

/// "a mill", "an ..." is not needed for any of them.
pub(crate) fn one_work(work: WorkKind) -> String {
    format!("a {}", work.title())
}

/// The same where there can be several.
fn a_work(work: WorkKind, nth: u32) -> String {
    match nth {
        0 => one_work(work),
        1 => format!("a second {}", work.title()),
        _ => format!("a third {}", work.title()),
    }
}

fn the_work(work: WorkKind, nth: u32) -> String {
    match nth {
        0 => format!("the {}", work.title()),
        1 => format!("the second {}", work.title()),
        _ => format!("the third {}", work.title()),
    }
}

/// "the Holm household", whose event this is.
fn family(world: &World, event: &Event) -> String {
    let home = event
        .household
        .and_then(|h| world.households.get(h.index()));
    home.map_or("nobody".into(), |h| format!("the {} household", h.surname))
}

/// What a finger points at, to follow "struck".
fn marked(world: &World, event: &Event, mark: Mark) -> String {
    match mark {
        Mark::Store => "the store on the square".into(),
        Mark::Work(index) => match world.works.built.get(index as usize) {
            Some(work) => the_work(work.kind, work.nth),
            None => "the open ground".into(),
        },
        // Who held it then, not who does now.
        Mark::Home(_) => match event.household {
            Some(_) => format!("the house of {}", family(world, event)),
            None => "the open ground".into(),
        },
    }
}

/// Somebody the player pointed at.
fn named(world: &World, person: PersonId) -> String {
    let person = world.people.get(person.index());
    person.map_or("nobody".into(), |p| p.name())
}

fn settlers_came(households: i32, of: i32) -> String {
    let sent = plural(i64::from(of), "household", "households");
    match households {
        0 => format!("no house was free for the {sent} that were sent, and none came"),
        n if n < of => format!("only {n} of the {sent} that were sent found a free house"),
        1 => "the household that was sent found a free house".to_string(),
        _ => format!("all {sent} that were sent found a free house"),
    }
}

fn food_won(source: FoodSource, grams: i64, permille: i32) -> String {
    let (food, share) = (tonnes(grams), percent(permille));
    match source {
        FoodSource::Game => {
            let left = left(permille, "the woods");
            format!("the hunters brought in {food} of game, leaving {left}")
        }
        FoodSource::Fish => {
            let left = left(permille, "the water");
            format!("the fishers landed {food} of fish, leaving {left}")
        }
        // With clearings and hay a herd outgrows what the bare land can feed.
        FoodSource::Herd if permille > 1000 => {
            format!(
                "the herders slaughtered animals for {food} of food, keeping more than a full herd"
            )
        }
        FoodSource::Herd => format!(
            "the herders slaughtered animals for {food} of food, keeping {share} of a full herd"
        ),
        FoodSource::Nuts => {
            format!("{food} of nuts and honey were gathered, {share} of the best the woods give")
        }
        FoodSource::Dates => {
            format!("{food} of dates were picked, {share} of the best the palms give")
        }
    }
}

fn stock_turned(source: FoodSource, band: StockBand, permille: i32) -> String {
    let (what, were) = match source {
        FoodSource::Game => ("game", "was"),
        FoodSource::Fish => ("fish", "were"),
        FoodSource::Herd => ("animals of the herds", "were"),
        FoodSource::Nuts => ("nuts and honey", "were"),
        FoodSource::Dates => ("dates", "were"),
    };
    let share = percent(permille);
    match band {
        StockBand::Scarce => format!("{what} grew scarce, at {share} of a full stock"),
        StockBand::Plenty => {
            format!("{what} {were} plentiful again, at {share} of a full stock")
        }
    }
}

/// "After two years in which hunger killed, the village shares its store by head".
fn custom_changed(to: Form, lesson: Lesson, years: i32) -> String {
    format!(
        "after {}, the village {}",
        lived(lesson, years),
        to.practice()
    )
}

/// "two years in which hunger killed".
fn lived(lesson: Lesson, years: i32) -> String {
    const WORDS: [&str; 7] = ["two", "three", "four", "five", "six", "seven", "eight"];
    let years = match usize::try_from(years - 2).ok().and_then(|n| WORDS.get(n)) {
        Some(word) => format!("{word} years"),
        None if years < 2 => "a year".to_string(),
        None => format!("{years} years"),
    };
    format!("{years} {}", lesson.lived())
}

/// How far from its usual day a season turned, if at all.
fn off_the_usual(days_late: i32) -> String {
    let days = days_of(i64::from(days_late.abs()));
    match days_late {
        0 => " on its usual day".to_string(),
        1.. => format!(" {days} late"),
        _ => format!(" {days} early"),
    }
}

fn command_sentence(world: &World, event: &Event, by: God, command: Command) -> String {
    let did = match command {
        Command::Drought { .. } | Command::Cold { .. } => "ordered",
        Command::Rain { .. } | Command::Settlers { .. } => "sent",
        Command::GiftGrain { .. } | Command::GiftMoney { .. } | Command::Fair { .. } => "gave",
        Command::OpenStores { months } => {
            let months = plural(i64::from(months), "month", "months");
            return format!("{} opened the stores to the poor for {months}", title(by));
        }
        Command::Fever { severity: 0 } => {
            return format!("{} sent a fever that came to nothing", title(by));
        }
        Command::Fever { .. } => "sent",
        Command::Strike { at } => {
            let what = marked(world, event, at);
            return format!("{} struck {what} with lightning", title(by));
        }
        Command::Heal { person } => {
            return format!("{} healed {}", title(by), named(world, person));
        }
        Command::Inspire { person, work } => {
            let (whom, what) = (named(world, person), one_work(work));
            return format!("{} gave {whom} the idea of {what}", title(by));
        }
        Command::Dream { person, .. } => {
            let what = power(world, event, command);
            return format!("{} sent {} {what}", title(by), named(world, person));
        }
        Command::Live { person } => {
            return format!("{} chose the life of {}", title(by), named(world, person));
        }
        Command::Choose { .. } => {
            let what = power(world, event, command);
            return format!("{} made {what}", title(by));
        }
        Command::LeaveLife => return format!("{} let go of the life lived", title(by)),
    };
    format!("{} {did} {}", title(by), power(world, event, command))
}

impl Refusal {
    /// Why nothing came of it, to stand after "for".
    pub fn words(self) -> &'static str {
        match self {
            Self::NoMyths => "this world was founded without stories and lives",
            Self::NobodyThere => "nobody grown of that name lives here",
            Self::NotTold => "that story is not told here today",
            Self::AlreadySo => "it is told that way already",
            Self::NobodyToLive => "only a grown villager can be lived in",
            Self::Living => "one life is lived at a time",
            Self::GivenUp => "that life was given up when a power was used",
            Self::NotLiving => "nobody's life is lived",
            Self::FarAway => "they were far from the village",
            Self::NoEvening => "it was not the evening to decide anything",
            Self::TooLate => "the evening was too short for it",
            Self::NotNow => "nobody and nothing there raised the question",
            Self::DecidedLately => "that had been decided within the year",
        }
    }
}

/// A power as a thing: "20 t of grain", "lightning on the store on the square".
fn power(world: &World, event: &Event, command: Command) -> String {
    let years = |n: u32| plural(i64::from(n), "year", "years");
    match command {
        Command::Drought { years: n } => format!("{} of drought", years(n)),
        Command::Rain { mm } => format!("{mm} mm of rain"),
        Command::GiftGrain { tons } => format!("{tons} t of grain"),
        Command::Cold { years: n } => format!("{} of cold", years(n)),
        Command::Fair { years: n } => format!("{} of fair weather", years(n)),
        Command::OpenStores { months } => {
            let months = plural(i64::from(months), "month", "months");
            format!("{months} of open stores")
        }
        Command::GiftMoney { pounds } => {
            let pounds = plural(i64::from(pounds), "pound", "pounds");
            format!("{pounds} of silver, shared by all households")
        }
        Command::Settlers { households } => {
            let households = plural(i64::from(households), "household", "households");
            format!("{households} of settlers")
        }
        Command::Fever { severity } => {
            let how = match severity {
                0 | 1 => "mild",
                2 => "hard",
                _ => "deadly",
            };
            format!("a {how} fever")
        }
        Command::Strike { at } => format!("lightning on {}", marked(world, event, at)),
        Command::Heal { person } => format!("the healing of {}", named(world, person)),
        Command::Inspire { person, work } => {
            format!(
                "the idea of {} for {}",
                one_work(work),
                named(world, person)
            )
        }
        Command::Dream { tale, slot, .. } => tales::dreamt(world, tale, slot),
        Command::Live { person } => format!("living the life of {}", named(world, person)),
        Command::Choose { .. } => "a choice in the life lived".into(),
        Command::LeaveLife => "leaving the life lived".into(),
    }
}

fn arrival_reason(reason: ArriveReason) -> &'static str {
    match reason {
        ArriveReason::Plenty => "drawn by a full granary",
        ArriveReason::Work => "drawn by work",
        ArriveReason::Sent => "sent to settle there",
    }
}

/// "Ada Holm, 34", the person's age at the event.
pub(crate) fn aged(world: &World, id: PersonId, tick: Tick) -> String {
    match world.people.get(id.index()) {
        Some(p) => format!("{}, {}", p.name(), p.age(tick)),
        None => "someone".to_string(),
    }
}

/// The first person in the event, aged, with a comma ready for a verb
/// ("Ada Holm, 34, starved"). Falls back to the household, without one.
fn who(world: &World, event: &Event) -> String {
    match event.people.first() {
        Some(id) => format!("{},", aged(world, *id, event.tick)),
        None => household_name(world, event.household).unwrap_or_else(|| "someone".to_string()),
    }
}

/// The first of them, and how many more.
fn who_all(world: &World, event: &Event) -> String {
    match event.people.len() {
        0 | 1 => who(world, event),
        n => {
            let others = plural(n as i64 - 1, "other", "others");
            format!("{} and {others}", who(world, event))
        }
    }
}

/// The household if the event names one, otherwise the person.
fn house(world: &World, event: &Event) -> String {
    household_name(world, event.household).unwrap_or_else(|| who(world, event))
}

/// A group that moved: its household and head count, if known.
fn group(world: &World, event: &Event) -> String {
    let count = plural(event.people.len() as i64, "person", "people");
    match household_name(world, event.household) {
        Some(h) => format!("{h}, {count}"),
        None => count,
    }
}

pub(crate) fn household_name(world: &World, id: Option<HouseholdId>) -> Option<String> {
    let household = world.households.get(id?.index())?;
    Some(format!("the {} household", household.surname))
}

fn capitalise(s: String) -> String {
    let mut chars = s.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().chain(chars).collect(),
        None => s,
    }
}

fn plural(n: i64, one: &str, many: &str) -> String {
    if n == 1 {
        format!("1 {one}")
    } else {
        format!("{n} {many}")
    }
}

fn days_of(n: i64) -> String {
    plural(n, "day", "days")
}

/// A large number in groups of three, as it is read: 186,979.
pub fn grouped(number: impl Into<i64>) -> String {
    let number: i64 = number.into();
    let digits = number.unsigned_abs().to_string();
    let mut out = if number < 0 { "-" } else { "" }.to_string();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// Grams to tonnes, one decimal.
fn tonnes(grams: i64) -> String {
    format!("{:.1} t", grams as f64 / 1_000_000.0)
}

/// Micrometres to millimetres, one decimal.
fn millimetres(um: i64) -> String {
    format!("{:.1} mm", um as f64 / 1_000.0)
}

/// Permille to percent, one decimal.
/// What a hunt leaves alive. A river that falls can hold more fish than it feeds.
fn left(permille: i32, place: &str) -> String {
    match permille {
        ..=1000 => format!("{} of what {place} can feed", percent(permille)),
        _ => format!("more than {place} can feed"),
    }
}

fn percent(permille: i32) -> String {
    format!("{:.1}%", f64::from(permille) / 10.0)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::clock::YEAR;
    use crate::customs::{CustomKind, Tradition};
    use crate::events::Find;
    use crate::homeland::Homeland;
    use crate::tales::{About, Slot, TaleId};
    use crate::valley::Valley;

    #[test]
    fn no_share_of_what_a_place_can_feed_is_above_the_whole() {
        assert_eq!(left(763, "the water"), "76.3% of what the water can feed");
        assert_eq!(left(1140, "the water"), "more than the water can feed");
    }

    #[test]
    fn large_numbers_are_grouped() {
        let cases = [
            (0, "0"),
            (999, "999"),
            (1_000, "1,000"),
            (186_979, "186,979"),
        ];
        for (number, words) in cases {
            assert_eq!(grouped(number), words);
        }
        assert_eq!(grouped(-1_234_567), "-1,234,567");
    }

    fn world() -> World {
        World::found(1, &Valley::generate(1), Tradition::Living)
    }

    fn event(
        tick: Tick,
        kind: EventKind,
        people: &[PersonId],
        household: Option<HouseholdId>,
    ) -> Event {
        Event {
            id: EventId(0),
            tick,
            kind,
            causes: Vec::new(),
            people: people.to_vec(),
            household,
            approximate: false,
        }
    }

    /// True if a word looks like a Rust type or variant name, such as `HarvestDone`.
    fn has_debug_name(s: &str) -> bool {
        s.split_whitespace().any(|word| {
            let bytes = word.as_bytes();
            bytes
                .windows(2)
                .any(|pair| pair[0].is_ascii_lowercase() && pair[1].is_ascii_uppercase())
        })
    }

    /// Every kind of event, with this person in those that name one.
    pub(crate) fn every_kind(p: PersonId) -> Vec<EventKind> {
        let occupations = [
            Occupation::Child,
            Occupation::Farmer,
            Occupation::Woodcutter,
            Occupation::Crafter,
            Occupation::Elder,
            Occupation::Hunter,
            Occupation::Fisher,
            Occupation::Herder,
        ];
        let mut kinds = vec![
            EventKind::Founding,
            EventKind::Command(Command::Drought { years: 3 }),
            EventKind::Command(Command::Rain { mm: 60 }),
            EventKind::Command(Command::GiftGrain { tons: 20 }),
            EventKind::Command(Command::Cold { years: 1 }),
            EventKind::Command(Command::Fair { years: 3 }),
            EventKind::Command(Command::OpenStores { months: 6 }),
            EventKind::Command(Command::GiftMoney { pounds: 50 }),
            EventKind::Command(Command::Settlers { households: 4 }),
            EventKind::Command(Command::Fever { severity: 0 }),
            EventKind::Command(Command::Fever { severity: 1 }),
            EventKind::Command(Command::Fever { severity: 2 }),
            EventKind::Command(Command::Fever { severity: 3 }),
            EventKind::SettlersCame {
                households: 0,
                of: 4,
            },
            EventKind::SettlersCame {
                households: 3,
                of: 4,
            },
            EventKind::SettlersCame {
                households: 1,
                of: 1,
            },
            EventKind::SettlersCame {
                households: 4,
                of: 4,
            },
            EventKind::FellIll,
            EventKind::Recovered,
            EventKind::Arrived {
                reason: ArriveReason::Sent,
            },
            EventKind::HeavyRain { um: 12_500 },
            EventKind::CaravanCame {
                grams: 1_500_000,
                pence: 1_950,
            },
            EventKind::WinterCame { days_late: -9 },
            EventKind::WinterEnded { days_late: 0 },
            EventKind::CustomChanged {
                kind: CustomKind::Sharing,
                from: Form::ByPurse,
                to: Form::PoorHelped,
                lesson: Lesson::HungerKilled,
                years: 2,
            },
            EventKind::CustomKept {
                form: Form::PoorHelped,
                lesson: Lesson::StoreEmpty,
                years: 3,
            },
            EventKind::CaravanSent {
                to: Homeland::Woods,
                grams: 2_000_000,
                wages: 11_200,
                called_by: EventId(0),
            },
            EventKind::CaravanSold {
                from: Homeland::Valley,
                grams: 0,
                pence: 0,
                sent: EventId(0),
            },
            EventKind::CaravanSold {
                from: Homeland::Valley,
                grams: 1_500_000,
                pence: 210_000,
                sent: EventId(0),
            },
            EventKind::CaravanHome {
                from: Homeland::Woods,
                grams: 500_000,
                pence: 210_000,
                sold: EventId(0),
            },
            EventKind::SetOut {
                to: Homeland::Snow,
                called_by: EventId(0),
            },
            EventKind::Settled {
                from: Homeland::Desert,
                set_out: EventId(0),
            },
            EventKind::TurnedAway {
                from: Homeland::Desert,
                heads: 4,
                set_out: EventId(0),
            },
            EventKind::WayShown {
                from: Homeland::Snow,
                form: Form::PoorHelped,
                kept: EventId(0),
            },
            EventKind::SoilTurned {
                band: SoilBand::Parched,
                permille: 120,
            },
            EventKind::RiverTurned {
                band: RiverBand::Flood,
                level_mm: 900,
            },
            EventKind::FieldsSown { ha: 4, of_ha: 6 },
            EventKind::HarvestDone {
                grams: 12_340_000,
                lost_grams: 1_200_000,
                per_ha_permille: 850,
            },
            EventKind::GranaryLow { days: 1 },
            EventKind::GranaryEmpty,
            EventKind::GranaryRecovered { days: 40 },
            EventKind::PriceRose { from: 80, to: 95 },
            EventKind::PriceFell { from: 95, to: 80 },
            EventKind::HouseholdShort { permille: 500 },
            EventKind::HouseholdFed,
            EventKind::WorkScarce,
            EventKind::WorkReturned,
            EventKind::WentHungry,
            EventKind::HungerEnded,
            EventKind::Weakened,
            EventKind::Regained,
            EventKind::Born,
            EventKind::Retired,
            EventKind::Married,
            EventKind::TakenIn,
            EventKind::Left {
                reason: LeaveReason::Hunger,
            },
            EventKind::Left {
                reason: LeaveReason::NoWork,
            },
            EventKind::Arrived {
                reason: ArriveReason::Plenty,
            },
            EventKind::Arrived {
                reason: ArriveReason::Work,
            },
            EventKind::Returned {
                reason: ArriveReason::Plenty,
            },
            EventKind::Returned {
                reason: ArriveReason::Work,
            },
        ];
        for god in God::ALL {
            let (favour, shrine, built_of) = (160, 0, Feeling::Fear);
            let command = Command::GiftGrain { tons: 20 };
            kinds.extend([
                EventKind::RivalDeed(command),
                EventKind::GodCame { god, favour },
                EventKind::PowerPaid { god, favour },
                EventKind::PowerRefused {
                    god,
                    command,
                    price: 160,
                    held: 12,
                },
                EventKind::Prayed {
                    god,
                    heads: 1,
                    favour,
                },
                EventKind::Thanked {
                    god,
                    heads: 30,
                    favour,
                },
                EventKind::OfferingMade {
                    god,
                    grams: 3_000,
                    favour,
                },
                EventKind::Credited {
                    what: EventId(0),
                    god,
                    verdict: Verdict::Blame,
                    right: false,
                },
                EventKind::CameToBelieve {
                    god,
                    feeling: Feeling::Trust,
                },
                EventKind::LostFaith { god },
                EventKind::VillageFaithTurned {
                    god,
                    trust: 412,
                    fear: 90,
                    believers: 77,
                },
                EventKind::ShrineBegun {
                    shrine,
                    god,
                    built_of,
                },
                EventKind::ShrineFinished {
                    shrine,
                    god,
                    built_of,
                    days: 80,
                },
                EventKind::ShrineWorn {
                    shrine,
                    god,
                    built_of,
                },
                EventKind::ShrineRuined {
                    shrine,
                    god,
                    built_of,
                },
                EventKind::FeastHeld {
                    god,
                    heads: 180,
                    grams: 90_000,
                    shrine: Some(shrine),
                },
                EventKind::GodForgotten { god },
            ]);
        }
        let tale = TaleId {
            home: Homeland::Valley,
            nth: 0,
        };
        let slots = Slot::ALL.map(|slot| Command::Dream {
            person: p,
            tale,
            slot,
        });
        let choice = Choice::Court(p);
        let lived = [
            Command::Live { person: p },
            Command::Choose { choice },
            Command::LeaveLife,
        ];
        for command in slots.into_iter().chain(lived) {
            let why = Refusal::NotNow;
            kinds.extend([
                EventKind::Command(command),
                EventKind::CommandRefused { command, why },
            ]);
        }
        kinds.extend([
            EventKind::TaleBorn { tale },
            EventKind::TaleMadeUp { tale },
            EventKind::TaleHeard {
                tale,
                from: Homeland::Woods,
                told: EventId(0),
            },
            EventKind::TalesMerged { tale },
            EventKind::TaleTaught { tale },
            EventKind::TeachingRenewed { tale },
            EventKind::TeachingSplit {
                tale,
                from: Homeland::Woods,
                taught: EventId(0),
            },
            EventKind::TaleForgotten { tale },
            EventKind::DreamPassedOver {
                tale,
                slot: Slot::Doer,
            },
            EventKind::RuinFound {
                find: Find::Work(0),
                read_as: About::Fever,
                right: false,
            },
            EventKind::LifeTaken,
            EventKind::LifeLeft,
            EventKind::LifeHandedOn {
                by: crate::life::HeirBy::Only,
            },
            EventKind::LineEnded,
            EventKind::Chosen { choice },
            EventKind::KeptCompany,
            EventKind::TradeTaken {
                from: Occupation::Farmer,
                to: Occupation::Crafter,
            },
        ]);
        let asked = [
            choice,
            Choice::Trade(Occupation::Hunter),
            Choice::Forgive(p),
            Choice::LeadOut,
            Choice::SpeakForWork(WorkKind::Mill),
        ];
        for choice in asked {
            for yes in [true, false] {
                let reason = crate::events::Reason::Unmoved;
                kinds.push(EventKind::Answered {
                    choice,
                    yes,
                    reason,
                });
            }
        }
        kinds.extend(Slot::ALL.map(|slot| EventKind::TaleChanged { tale, slot }));
        for source in FoodSource::ALL {
            kinds.push(EventKind::FoodWon {
                source,
                grams: 7_000_000,
                permille: 640,
            });
            for band in [StockBand::Scarce, StockBand::Plenty] {
                let permille = 390;
                kinds.push(EventKind::StockTurned {
                    source,
                    band,
                    permille,
                });
            }
        }
        for regime in [
            Regime::Drought,
            Regime::Dry,
            Regime::Normal,
            Regime::Wet,
            Regime::Cold,
        ] {
            kinds.push(EventKind::WeatherTurned { regime });
        }
        for occupation in occupations {
            kinds.push(EventKind::CameOfAge { occupation });
        }
        for reason in [
            DeathReason::Starvation,
            DeathReason::Weakness,
            DeathReason::OldAge,
            DeathReason::Misfortune,
            DeathReason::Fever,
        ] {
            kinds.push(EventKind::Died { reason, age: 30 });
        }

        kinds
    }

    #[test]
    fn every_kind_reads_as_a_sentence() {
        let w = world();
        let p = w.people.first().map(|p| p.id).expect("a founder");
        let h = w.households.first().map(|h| h.id);
        for kind in every_kind(p) {
            let mut e = event(40 * YEAR, kind.clone(), &[p], h);
            for people in [vec![p], Vec::new()] {
                e.people = people;
                let s = describe(&w, &e);
                assert!(!s.is_empty(), "{kind:?} has no sentence");
                assert!(!s.contains('{'), "{kind:?} leaked a brace: {s}");
                assert!(!s.ends_with('.'), "{kind:?} ends with a full stop: {s}");
                assert!(!has_debug_name(&s), "{kind:?} leaked a type name: {s}");
            }
        }
    }

    #[test]
    fn examples_read_exactly() {
        let mut w = world();
        let h = w.households[0].id;
        w.households[0].surname = "Holm".to_string();
        let p = w.people[0].id;
        w.people[0].given = "Ada".to_string();
        w.people[0].surname = "Holm".to_string();
        w.people[0].born = 0;
        w.people[0].household = h;
        let tick = 34 * YEAR;

        let died = event(
            tick,
            EventKind::Died {
                reason: DeathReason::Starvation,
                age: 34,
            },
            &[p],
            Some(h),
        );
        assert_eq!(describe(&w, &died), "Ada Holm, 34, starved");

        let harvest = event(
            tick,
            EventKind::HarvestDone {
                grams: 12_340_000,
                lost_grams: 1_200_000,
                per_ha_permille: 850,
            },
            &[],
            None,
        );
        assert_eq!(
            describe(&w, &harvest),
            "The harvest brought in 12.3 t of grain at 85.0% of a perfect season, with 1.2 t lost"
        );

        let gift = event(
            tick,
            EventKind::Command(Command::GiftGrain { tons: 20 }),
            &[],
            None,
        );
        assert_eq!(describe(&w, &gift), "You gave 20 t of grain");
    }

    #[test]
    fn deaths_away_are_marked_and_no_loss_is_not_mentioned() {
        let mut w = world();
        let p = w.people[0].id;
        (w.people[0].given, w.people[0].surname) = ("Kjell".into(), "Sorrel".into());
        w.people[0].born = 0;
        w.people[0].status = crate::people::Status::Away { since: 0 };
        w.tick = 12 * YEAR;
        let reason = DeathReason::Misfortune;
        let id = w.emit_person(EventKind::Died { reason, age: 12 }, &[EventId(0)], p);
        assert!(
            line(&w, id).ends_with(
                "Kjell Sorrel, 12, died of misfortune, away from the valley (approximate)"
            )
        );

        let harvest = event(
            0,
            EventKind::HarvestDone {
                grams: 12_340_000,
                lost_grams: 0,
                per_ha_permille: 850,
            },
            &[],
            None,
        );
        assert_eq!(
            describe(&w, &harvest),
            "The harvest brought in 12.3 t of grain at 85.0% of a perfect season"
        );
    }
}
