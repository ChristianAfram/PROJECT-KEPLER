//! Player interventions. The only way anything outside the sim changes it.
//! Every command is logged as an event with no cause: the player is a root.
//!
//! In a world with gods the rival uses the same commands. Both go through [`act`],
//! which takes their price from the god's favour in that land first, or refuses.
//! A refused command is kept among the commands too, for the past to be lived again.
//!
//! Amounts are bounded here and nowhere else: [`Command::check`] says whether
//! an amount makes sense, for a front end to refuse; `apply` cuts what is too
//! large down to the maximum before logging it. A command with amount 0 is
//! logged, does nothing, and is therefore never cited.
//!
//! Commands add up, so the ones still at work are kept in lists: held weather in
//! the order they take effect, rain and gifts as [`Recent`], the rest in
//! [`Powers`]. The systems that cite them drop those whose effect has passed.

use serde::{Deserialize, Serialize};

use crate::clock::{MONTH, Tick, YEAR};
use crate::customs::Tradition;
use crate::events::{EventKind, Refusal};
use crate::gods::{God, price};
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::{Food, Money, Water};
use crate::life::Choice;
use crate::people::{MAX, Occupation, Person};
use crate::systems::{fire, life, migration, tales};
use crate::tales::{Slot, TaleId};
use crate::works::{Idea, Stage, WorkKind};
use crate::world::{Regime, World};

pub const MAX_DROUGHT_YEARS: u32 = 100;
pub const MAX_COLD_YEARS: u32 = 100;
pub const MAX_RAIN_MM: u32 = 1_000;
pub const MAX_GIFT_TONS: u32 = 10_000;
pub const MAX_FAIR_YEARS: u32 = 100;
pub const MAX_OPEN_MONTHS: u32 = 24;
pub const MAX_GIFT_POUNDS: u32 = 100_000;
pub const MAX_SETTLERS: u32 = 10;
pub const MAX_FEVER: u32 = 3;
/// As it was before money went decimal.
pub const PENCE_PER_POUND: i64 = 240;
/// Most rains or gifts remembered at once. Beyond that the smallest is no
/// longer cited; its command stays in the log.
const MAX_RECENT: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Command {
    /// Hold the weather in its drought regime for this many years.
    Drought { years: u32 },
    /// Pour this much extra rain on the valley at once.
    Rain { mm: u32 },
    /// Put this much grain into the village granary.
    GiftGrain { tons: u32 },
    /// Hold the weather in its cold regime for this many years.
    Cold { years: u32 },
    /// Hold the weather in the regime kindest to this land for this many years.
    Fair { years: u32 },
    /// For this many months whoever cannot pay for their food is given the same
    /// share from the village store as those who can.
    OpenStores { months: u32 },
    /// Divide this much silver evenly among the households of the village.
    GiftMoney { pounds: u32 },
    /// Send up to this many households from beyond the map to settle.
    Settlers { households: u32 },
    /// Let a fever go through the village, 1 for a mild one, 3 for the worst.
    Fever { severity: u32 },
    /// Lightning out of a clear sky. What it strikes may burn.
    Strike { at: Mark },
    /// Give somebody back their health.
    Heal { person: PersonId },
    /// Put an idea into somebody's head. Whether the village follows is its own
    /// affair.
    Inspire { person: PersonId, work: WorkKind },
    /// Let somebody dream a story as it truly was in one slot, or with this god as
    /// the doer of what the other did. Whether the village follows is up to who
    /// listens to them.
    Dream {
        person: PersonId,
        tale: TaleId,
        slot: Slot,
    },
    /// Live this person's life from now on.
    Live { person: PersonId },
    /// Decide something as the person whose life is lived.
    Choose { choice: Choice },
    /// Be nobody's hands again.
    LeaveLife,
}

/// Something in the village that can be pointed at.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Mark {
    /// A home plot.
    Home(u32),
    /// The place in [`crate::works::Works::built`].
    Work(u32),
    /// The old store on the square.
    Store,
}

impl Command {
    fn amount(self) -> u32 {
        match self {
            Self::Drought { years } | Self::Cold { years } | Self::Fair { years } => years,
            Self::Rain { mm } => mm,
            Self::GiftGrain { tons } => tons,
            Self::OpenStores { months } => months,
            Self::GiftMoney { pounds } => pounds,
            Self::Settlers { households } => households,
            Self::Fever { severity } => severity,
            Self::Strike { .. }
            | Self::Heal { .. }
            | Self::Inspire { .. }
            | Self::Dream { .. }
            | Self::Live { .. }
            | Self::Choose { .. }
            | Self::LeaveLife => 1,
        }
    }

    /// The command with its amount cut down to the maximum.
    pub(crate) fn bounded(self) -> Self {
        match self {
            Self::Drought { years } => Self::Drought {
                years: years.min(MAX_DROUGHT_YEARS),
            },
            Self::Rain { mm } => Self::Rain {
                mm: mm.min(MAX_RAIN_MM),
            },
            Self::GiftGrain { tons } => Self::GiftGrain {
                tons: tons.min(MAX_GIFT_TONS),
            },
            Self::Cold { years } => Self::Cold {
                years: years.min(MAX_COLD_YEARS),
            },
            Self::Fair { years } => Self::Fair {
                years: years.min(MAX_FAIR_YEARS),
            },
            Self::OpenStores { months } => Self::OpenStores {
                months: months.min(MAX_OPEN_MONTHS),
            },
            Self::GiftMoney { pounds } => Self::GiftMoney {
                pounds: pounds.min(MAX_GIFT_POUNDS),
            },
            Self::Settlers { households } => Self::Settlers {
                households: households.min(MAX_SETTLERS),
            },
            Self::Fever { severity } => Self::Fever {
                severity: severity.min(MAX_FEVER),
            },
            Self::Strike { .. }
            | Self::Heal { .. }
            | Self::Inspire { .. }
            | Self::Dream { .. }
            | Self::Live { .. }
            | Self::Choose { .. }
            | Self::LeaveLife => self,
        }
    }

    /// `Err` says in one sentence why the amount makes no sense.
    /// Whether what it is aimed at exists is seen only when it is given.
    pub fn check(self) -> Result<(), String> {
        let (what, max, unit) = match self {
            Self::Drought { .. } => ("a drought", MAX_DROUGHT_YEARS, "years"),
            Self::Rain { .. } => ("rain", MAX_RAIN_MM, "mm"),
            Self::GiftGrain { .. } => ("a gift of grain", MAX_GIFT_TONS, "t"),
            Self::Cold { .. } => ("a cold spell", MAX_COLD_YEARS, "years"),
            Self::Fair { .. } => ("fair weather", MAX_FAIR_YEARS, "years"),
            Self::OpenStores { .. } => ("opening the stores", MAX_OPEN_MONTHS, "months"),
            Self::GiftMoney { .. } => ("a gift of silver", MAX_GIFT_POUNDS, "pounds"),
            Self::Settlers { .. } => ("a party of settlers", MAX_SETTLERS, "households"),
            Self::Fever { .. } => ("a fever", MAX_FEVER, "in severity"),
            Self::Strike { .. }
            | Self::Heal { .. }
            | Self::Inspire { .. }
            | Self::Dream { .. }
            | Self::Live { .. }
            | Self::Choose { .. }
            | Self::LeaveLife => return Ok(()),
        };
        if (1..=max).contains(&self.amount()) {
            Ok(())
        } else {
            Err(format!(
                "{what} must be between 1 and {max} {unit}, not {}",
                self.amount()
            ))
        }
    }
}

impl std::fmt::Display for Mark {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Home(plot) => write!(f, "home:{plot}"),
            Self::Work(index) => write!(f, "work:{index}"),
            Self::Store => f.write_str("store"),
        }
    }
}

impl std::str::FromStr for Mark {
    type Err = String;

    /// As `Display` prints it.
    fn from_str(s: &str) -> Result<Self, String> {
        let expected = || "expected home:<plot>, work:<number> or store".to_string();
        if s == "store" {
            return Ok(Self::Store);
        }
        let (what, number) = s.split_once(':').ok_or_else(expected)?;
        let number = number.parse().map_err(|_| expected())?;
        match what {
            "home" => Ok(Self::Home(number)),
            "work" => Ok(Self::Work(number)),
            _ => Err(expected()),
        }
    }
}

/// A drought, cold or fair weather command whose years are not over. They run one
/// after the other: each holds the weather from the end of the one before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeldWeather {
    pub regime: Regime,
    pub until: Tick,
    pub event: EventId,
}

/// Something that changed the stocks lately and may still be felt: a rain (in
/// micrometres), a gift (in grams, or pence for each household), or people lost
/// to the valley (heads).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Recent {
    pub tick: Tick,
    pub amount: i64,
    pub event: EventId,
}

/// What the later powers leave at work. Empty in a world that never saw them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Powers {
    /// In the order they take effect, each from the end of the one before it.
    /// They stay for a year after, while what was given may be missed.
    pub open_stores: Vec<OpenStores>,
    /// Gifts of silver, in id order, for as long as gifts of grain are kept.
    pub silver: Vec<Recent>,
    /// Fevers that may still strike somebody.
    pub fevers: Vec<Fever>,
    /// Who is ill now, in the order they fell ill. Nobody twice.
    pub ill: Vec<Illness>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct OpenStores {
    pub until: Tick,
    /// What households were given because of it, beyond what custom gives, grams.
    pub given: i64,
    pub event: EventId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Fever {
    pub since: Tick,
    pub severity: u32,
    pub event: EventId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Illness {
    pub person: PersonId,
    /// Of the fever they caught.
    pub severity: u32,
    /// When the fever leaves them. Until they are over it they may still be weak.
    pub until: Tick,
    /// Their `FellIll`.
    pub event: EventId,
}

impl Powers {
    /// The command that keeps the stores open now.
    pub fn stores_opened_by(&self, now: Tick) -> Option<EventId> {
        let open = self.open_stores.iter().find(|o| o.until > now)?;
        Some(open.event)
    }

    /// The illness somebody has, if any.
    pub fn illness(&self, person: PersonId) -> Option<&Illness> {
        self.ill.iter().find(|i| i.person == person)
    }
}

/// Add to a list kept in id order, dropping the smallest when it is full.
fn remember(list: &mut Vec<Recent>, item: Recent) {
    list.push(item);
    if list.len() > MAX_RECENT {
        let smallest = (0..list.len()).min_by_key(|i| list[*i].amount);
        list.remove(smallest.unwrap_or(0));
    }
}

/// A command of the player and when it was given, a refused one too. Seed plus
/// commands is the whole history.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedCommand {
    pub tick: Tick,
    pub command: Command,
    pub event: EventId,
}

impl std::fmt::Display for Command {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Drought { years } => write!(f, "drought {years}"),
            Self::Rain { mm } => write!(f, "rain {mm}"),
            Self::GiftGrain { tons } => write!(f, "gift-grain {tons}"),
            Self::Cold { years } => write!(f, "cold {years}"),
            Self::Fair { years } => write!(f, "fair {years}"),
            Self::OpenStores { months } => write!(f, "open-stores {months}"),
            Self::GiftMoney { pounds } => write!(f, "gift-money {pounds}"),
            Self::Settlers { households } => write!(f, "settlers {households}"),
            Self::Fever { severity } => write!(f, "fever {severity}"),
            Self::Strike { at } => write!(f, "strike {at}"),
            Self::Heal { person } => write!(f, "heal {person}"),
            Self::Inspire { person, work } => write!(f, "inspire {person} {}", work.name()),
            Self::Dream { person, tale, slot } => {
                write!(f, "dream {person} {tale} {}", slot.name())
            }
            Self::Live { person } => write!(f, "live {person}"),
            Self::Choose { choice } => write!(f, "choose {choice}"),
            Self::LeaveLife => f.write_str("leave-life"),
        }
    }
}

/// Hold the weather after whatever holds it already.
fn hold(world: &mut World, regime: Regime, years: u32, event: EventId) {
    let from = world.weather.held_until.unwrap_or(world.tick);
    let until = from.max(world.tick) + Tick::from(years) * YEAR;
    world.weather.held_until = Some(until);
    world.weather.held.push(HeldWeather {
        regime,
        until,
        event,
    });
}

/// The stores stand open after whatever keeps them open already.
fn open_stores(world: &mut World, months: u32, event: EventId) {
    let from = world.powers.open_stores.last().map_or(0, |o| o.until);
    world.powers.open_stores.push(OpenStores {
        until: from.max(world.tick) + Tick::from(months) * MONTH,
        given: 0,
        event,
    });
}

/// The same for every household. The odd pence go to the treasury.
fn give_silver(world: &mut World, pounds: u32, event: EventId) {
    let pence = i64::from(pounds) * PENCE_PER_POUND;
    let homes: Vec<HouseholdId> = world.resident_households().map(|h| h.id).collect();
    let share = pence.checked_div(homes.len() as i64).unwrap_or(0);
    let given = share * homes.len() as i64;
    for home in homes {
        world.money.transfer(Money::Gift, Money::Purse(home), share);
    }
    world
        .money
        .transfer(Money::Gift, Money::Treasury, pence - given);
    let gift = Recent {
        tick: world.tick,
        amount: share,
        event,
    };
    remember(&mut world.powers.silver, gift);
}

/// Full health, a full stomach and no illness. Every trouble that was open is
/// closed, so that the next one is told afresh.
fn heal(world: &mut World, id: PersonId, command: EventId) {
    let Some(person) = world.people.get_mut(id.index()) else {
        return;
    };
    if !person.is_resident() {
        return;
    }
    person.health = MAX;
    person.hunger = 0;
    let (hungry, weak) = (person.hungry.take(), person.weak.take());
    let healed = world.emit_person(EventKind::Healed, &[command], id);
    let mut recovered = None;
    if let Some(ill) = world.powers.illness(id).map(|i| i.event) {
        recovered = Some(world.emit_person(EventKind::Recovered, &[healed, ill], id));
        world.powers.ill.retain(|i| i.person != id);
    }
    let fed = hungry.map(|opened| world.emit_person(EventKind::HungerEnded, &[healed, opened], id));
    if let Some(opened) = weak {
        let ended = [Some(healed), fed, recovered, Some(opened)];
        let causes: Vec<EventId> = ended.into_iter().flatten().collect();
        world.emit_person(EventKind::Regained, &causes, id);
    }
}

fn is_grown(person: &Person) -> bool {
    person.is_resident() && person.occupation != Occupation::Child
}

/// Give a grown resident the idea of a work, if the village can still have one.
fn inspire(world: &mut World, id: PersonId, work: WorkKind, command: EventId) {
    let grown = world.people.get(id.index()).is_some_and(is_grown);
    let had = world
        .works
        .built
        .iter()
        .filter(|w| w.kind == work && w.stage != Stage::Ruined)
        .count();
    if !grown || had >= work.most() as usize || world.customs.tradition == Tradition::Fixed {
        return;
    }
    let event = world.emit_person(EventKind::IdeaCame { work }, &[command], id);
    world.works.idea = Some(Idea {
        kind: work,
        person: id,
        since: world.tick,
        event,
    });
}

/// Why nothing can come of a command here, whatever it costs. The older ones are
/// taken as they always were.
fn impossible(world: &World, god: God, command: Command) -> Option<Refusal> {
    match command {
        Command::Dream { person, tale, slot } => {
            let person = world.people.get(person.index());
            if world.tales.is_none() {
                Some(Refusal::NoMyths)
            } else if !person.is_some_and(is_grown) {
                Some(Refusal::NobodyThere)
            } else {
                match tales::dream_changes(world, god, tale, slot) {
                    None => Some(Refusal::NotTold),
                    Some(false) => Some(Refusal::AlreadySo),
                    Some(true) => None,
                }
            }
        }
        _ if life::is_own(&command) => life::refusal(world, command),
        _ => None,
    }
}

/// Nothing comes of a command.
pub(crate) fn refuse(
    world: &mut World,
    command: Command,
    why: Refusal,
    causes: &[EventId],
) -> EventId {
    let event = world.emit(EventKind::CommandRefused { command, why }, causes);
    if life::is_own(&command) {
        life::note_own(world, event);
    }
    event
}

/// What the player orders.
pub(crate) fn apply(world: &mut World, command: Command) -> EventId {
    let command = command.bounded();
    let event = act(world, God::You, command, &[]);
    keep(world, command, event)
}

/// The player asks for a second life while they live one in another land.
pub(crate) fn second_life(world: &mut World, command: Command) -> EventId {
    if world.lives.is_none() {
        return apply(world, command);
    }
    let event = refuse(world, command, Refusal::Living, &[]);
    keep(world, command, event)
}

/// The player used a power in another land and with that gave up the life in this one.
/// Not among the commands, for it follows from the other.
pub(crate) fn step_out(world: &mut World) {
    let command = Command::LeaveLife;
    let event = world.emit(EventKind::Command(command), &[]);
    life::note_own(world, event);
    life::leave(world, event, true);
}

fn keep(world: &mut World, command: Command, event: EventId) -> EventId {
    world.commands.push(LoggedCommand {
        tick: world.tick,
        command,
        event,
    });
    event
}

/// A god uses a power, if there are no gods for nothing, else at its price. The
/// only way to do so. Returns the `Command` or `RivalDeed`, or the `PowerRefused`
/// if there is too little favour, and then nothing else happens. The rival needs
/// causes, the player has none.
pub(crate) fn act(world: &mut World, god: God, command: Command, causes: &[EventId]) -> EventId {
    let command = command.bounded();
    let (tick, price) = (world.tick, price(&command));
    if let Some(why) = impossible(world, god, command) {
        return refuse(world, command, why, causes);
    }
    // To step down is free even to a god whom everybody has forgotten.
    if let Some(gods) = &world.gods
        && !life::is_own(&command)
        && !gods.can_afford(god, &command)
    {
        let held = gods.of(god).held();
        let refused = EventKind::PowerRefused {
            god,
            command,
            price,
            held,
        };
        return world.emit(refused, causes);
    }
    let at = match command {
        Command::Strike { at } => fire::holder(world, at),
        _ => None,
    };
    let kind = match god {
        God::You => EventKind::Command(command),
        God::Rival => EventKind::RivalDeed(command),
    };
    let event = world.events.push(tick, kind, causes, &[], at, false);
    if price > 0 {
        let paid = EventKind::PowerPaid { god, favour: price };
        world.emit_favour(paid, &[event], &[], None);
        if let Some(gods) = &mut world.gods {
            gods.of_mut(god).last_deed = Some((tick, event));
        }
    }
    match command {
        _ if command.amount() == 0 => {}
        Command::Drought { years } => hold(world, Regime::Drought, years, event),
        Command::Cold { years } => hold(world, Regime::Cold, years, event),
        Command::Fair { years } => {
            let kindest = world.homeland.profile().climate.fair;
            hold(world, kindest, years, event);
        }
        Command::OpenStores { months } => open_stores(world, months, event),
        Command::GiftMoney { pounds } => give_silver(world, pounds, event),
        Command::Settlers { households } => migration::send_settlers(world, households, event),
        Command::Fever { severity } => world.powers.fevers.push(Fever {
            since: tick,
            severity,
            event,
        }),
        Command::Rain { mm } => {
            let amount = i64::from(mm) * 1000;
            world
                .water
                .transfer(Water::Summoned, Water::Falling, amount);
            let rain = Recent {
                tick,
                amount,
                event,
            };
            remember(&mut world.weather.rain_commands, rain);
        }
        Command::GiftGrain { tons } => {
            let amount = i64::from(tons) * 1_000_000;
            world.food.transfer(Food::Gift, Food::Granary, amount);
            let gift = Recent {
                tick,
                amount,
                event,
            };
            remember(&mut world.economy.gifts, gift);
        }
        Command::Strike { at } => fire::strike(world, at, event),
        Command::Heal { person } => heal(world, person, event),
        Command::Inspire { person, work } => inspire(world, person, work, event),
        Command::Dream { person, tale, slot } => {
            tales::dream(world, god, person, tale, slot, event);
        }
        // Refused above.
        Command::Live { .. } | Command::Choose { .. } | Command::LeaveLife => {
            life::note_own(world, event);
            life::obey(world, command, event);
        }
    }
    // Nobody is a god and lives a life: to use a power is to give it up for good.
    if god == God::You && !life::is_own(&command) {
        life::leave(world, event, true);
    }
    event
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sim::Sim;

    #[test]
    fn amounts_are_checked_and_cut_to_the_maximum() {
        assert!(Command::GiftGrain { tons: 10_000 }.check().is_ok());
        assert!(Command::GiftGrain { tons: 10_001 }.check().is_err());
        assert!(Command::Rain { mm: 1_001 }.check().is_err());
        assert!(Command::Drought { years: 101 }.check().is_err());
        assert!(Command::Fair { years: 101 }.check().is_err());
        assert!(Command::OpenStores { months: 24 }.check().is_ok());
        assert!(Command::OpenStores { months: 25 }.check().is_err());
        assert!(Command::GiftMoney { pounds: 100_001 }.check().is_err());
        assert!(Command::Settlers { households: 10 }.check().is_ok());
        assert!(Command::Settlers { households: 11 }.check().is_err());
        assert!(Command::Fever { severity: 3 }.check().is_ok());
        assert!(Command::Fever { severity: 4 }.check().is_err());
        let mut sim = Sim::new(1);
        let id = sim.apply(Command::GiftGrain { tons: u32::MAX });
        let logged = Command::GiftGrain {
            tons: MAX_GIFT_TONS,
        };
        let w = sim.world();
        assert_eq!(w.events.get(id).unwrap().kind, EventKind::Command(logged));
        assert_eq!(w.commands[0].command, logged);
        assert_eq!(w.food.volume(Food::Gift), 10_000_000_000);
    }

    #[test]
    fn nothing_is_logged_but_has_no_effect() {
        let nothing = [
            Command::Drought { years: 0 },
            Command::Rain { mm: 0 },
            Command::GiftGrain { tons: 0 },
            Command::Cold { years: 0 },
            Command::Fair { years: 0 },
            Command::OpenStores { months: 0 },
            Command::GiftMoney { pounds: 0 },
            Command::Settlers { households: 0 },
            Command::Fever { severity: 0 },
        ];
        let mut sim = Sim::new(1);
        for command in nothing {
            assert!(command.check().is_err());
            sim.apply(command);
        }
        let w = sim.world();
        assert_eq!(w.commands.len(), nothing.len());
        assert_eq!(w.powers, Powers::default());
        assert_eq!(w.weather.held_until, None);
        assert!(w.weather.held.is_empty());
        assert!(w.weather.rain_commands.is_empty() && w.economy.gifts.is_empty());
    }

    #[test]
    fn a_full_list_forgets_the_smallest() {
        let mut list = Vec::new();
        for n in 0..=MAX_RECENT as u32 {
            let amount = if n == 3 { 1 } else { 5 };
            remember(
                &mut list,
                Recent {
                    tick: 0,
                    amount,
                    event: EventId(n),
                },
            );
        }
        assert_eq!(list.len(), MAX_RECENT);
        assert!(list.iter().all(|r| r.event != EventId(3)));
        assert!(list.is_sorted_by_key(|r| r.event));
    }
}
