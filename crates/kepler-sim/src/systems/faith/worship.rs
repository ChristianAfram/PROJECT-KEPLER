//! What people give to their gods, and what they ask of them.
//!
//! Who trusts a god prays to it: twice a year, and every season while something is
//! wrong. A prayer cites what it is about, so that a god can know what to do, and one
//! that nobody hears costs trust. The two gods have their own days for prayer, half a
//! month apart, so that people can tell who has answered. Who fears a god more than
//! they trust it does not pray, but puts food out for it. In the evening of such a day
//! they go to its shrine. The more a god holds unspent, the less they give it.

use std::collections::BTreeMap;

use crate::clock::{DAY, MONTH, Tick, is_due};
use crate::events::{Event, EventKind};
use crate::gods::{BELIEVES, Change, Faith, Feeling, God, Verdict};
use crate::homeland::Drinks;
use crate::ids::{EventId, HouseholdId, PersonId};
use crate::ledger::Food;
use crate::life;
use crate::people::{MAX, Place};
use crate::world::{FieldStage, SoilBand, StoreBand, World};

use super::{USED_TO, by_many, most_cited, talkers};

/// How long from one common prayer to a god to the next.
const PRAYERS_APART: Tick = 6 * MONTH;
/// The same while something is wrong.
const PLEAS_APART: Tick = 3 * MONTH;
/// Favour for a common prayer, for one in need, and for thanks for something that
/// could not mean more, for the root of how many pray, whoever trusts by half
/// counting half: the first voices weigh most, so that a small village has a god too.
const PRAYER: i64 = 10;
const PLEA: i64 = 3;
const THANKS: i64 = 4;
/// People give thanks for what meant so much to them. A present is only welcome.
const HELP: i32 = 750;
/// An act of worship worth less is not told, and moves nothing.
const LEAST: i64 = 3;
/// A god that holds this much unspent gets half of what people would give one that
/// has nothing: what it does not use, nobody gives it gladly.
const SATED: i64 = 600;
/// Trust from which people try a prayer, if they are no believers yet: a god who has
/// lost them can still be asked, and so has something to win them back with.
const HOPES: i32 = 100;
/// Share of their trust that a prayer nobody heard costs who prayed, permille.
const UNHEARD: i32 = 50;
/// One hungry villager in so many is the affair of all.
const HUNGRY_PART: usize = 10;

/// Days after its day for prayer from which on people put out food for a god, as soon
/// as somebody has some to spare, once a season.
const OFFERING_AFTER: Tick = 7 * DAY;
const OFFERING_WITHIN: Tick = 21 * DAY;
const OFFERINGS_APART: Tick = 3 * MONTH;
/// Days of its own food that a household gives, and must have left.
const GIVES_DAYS: i64 = 1;
const KEEPS_DAYS: i64 = 2;
/// Favour for what one household gives in the name of all who fear as it does, for the
/// root of how many they are.
const OFFERING: i64 = 6;

/// When people pray to a god: how far into the month. Much of what happens by itself
/// comes as the month begins, and then neither prayer may be fresh, or that god would
/// be thanked for it all.
fn day_of(god: God) -> Tick {
    match god {
        God::You => 3 * DAY,
        God::Rival => 3 * DAY + MONTH / 2,
    }
}

pub(super) fn worship(world: &mut World) {
    for god in God::ALL {
        let is_lost = world.gods.as_ref().is_none_or(|g| g.of(god).lost.is_some());
        let into = world.tick - day_of(god);
        if is_lost || into < 0 {
            continue;
        }
        if is_due(into, PLEAS_APART) {
            pray(world, god, is_due(into, PRAYERS_APART));
        }
        let since = into - OFFERING_AFTER;
        if since >= 0 && since % OFFERINGS_APART < OFFERING_WITHIN {
            offer(world, god, since % OFFERINGS_APART);
        }
    }
}

/// Those who trust a god enough to turn to it, or have decided to all the same. Who has
/// turned away does not, whatever they feel.
fn faithful(world: &World, god: God) -> impl Iterator<Item = (PersonId, &Faith)> {
    let all = talkers(world).map(move |(person, held)| (person, &held[god as usize]));
    all.filter(move |(person, faith)| {
        let decided = life::prays(world, *person, god);
        decided.unwrap_or(faith.trust >= HOPES)
    })
}

/// Favour from people who hold so much together.
fn worth(held: i64, rate: i64) -> i64 {
    // The root of thousandths is taken in hundredths.
    rate * (held * 10).isqrt() / 100
}

/// What is left of so much favour for a god that holds some already.
fn welcome(world: &World, god: God, favour: i64) -> i64 {
    let held = world.gods.as_ref().map_or(0, |g| g.of(god).held());
    favour * SATED / (SATED + held)
}

/// Who goes to a god this evening and where, by what the day began with: all who
/// trust it on the day of a prayer or of thanks, and a house with its offering. To
/// its shrine if one stands, or else to the square.
pub(in crate::systems) fn goers(world: &World, today: Tick) -> BTreeMap<PersonId, Place> {
    let mut goers = BTreeMap::new();
    let Some(gods) = &world.gods else {
        return goers;
    };
    let place = |god: God, first: Feeling| {
        let stands = |f: &Feeling| gods.shrine(god, *f).filter(|(_, s)| s.stands());
        let shrine = stands(&first).or_else(|| Feeling::ALL.iter().find_map(stands));
        shrine.map_or(Place::Square, |(index, _)| Place::Shrine(index as u32))
    };
    let news = world.events.iter().rev();
    for event in news.take_while(|e| e.tick >= today) {
        match event.kind {
            EventKind::Prayed { god, .. } | EventKind::Thanked { god, .. } => {
                let there = place(god, Feeling::Trust);
                // Where the village was divided, it says who gave thanks.
                let went = |p: &PersonId| event.people.is_empty() || event.people.contains(p);
                let trusting = faithful(world, god).map(|(person, _)| person).filter(went);
                goers.extend(trusting.map(|person| (person, there)));
            }
            EventKind::OfferingMade { god, .. } => {
                let there = place(god, Feeling::Fear);
                goers.extend(event.people.iter().map(|p| (*p, there)));
            }
            _ => {}
        }
    }
    goers
}

fn pray(world: &mut World, god: God, season: bool) {
    let trouble = trouble(world);
    if let Some(trouble) = trouble {
        despair(world, god, trouble);
    }
    if trouble.is_none() && !season {
        return;
    }
    let heads = faithful(world, god).count() as i32;
    let trust = faithful(world, god).map(|(_, f)| i64::from(f.trust)).sum();
    let mut favour = if season { worth(trust, PRAYER) } else { 0 };
    if trouble.is_some() {
        favour += worth(trust, PLEA);
    }
    let favour = welcome(world, god, favour);
    if favour < LEAST {
        return;
    }
    let causes = match trouble.or_else(|| wish(world)) {
        Some(about) => vec![about],
        // Nothing is wrong: they pray because they trust it.
        None => most_cited(world, faithful(world, god).map(|(_, f)| f.trust_why)),
    };
    let causes = if causes.is_empty() {
        vec![world.gods.as_ref().map_or(EventId(0), |g| g.of(god).told.2)]
    } else {
        causes
    };
    let kind = EventKind::Prayed { god, heads, favour };
    world.emit_favour(kind, &causes, &[], None);
}

/// What is wrong with the whole village now, worst first.
fn trouble(world: &World) -> Option<EventId> {
    if let Some(ill) = world.powers.ill.first() {
        return Some(ill.event);
    }
    if world.economy.store_band != StoreBand::Ample {
        return Some(world.economy.store_event);
    }
    let hungry = || world.residents.iter().map(|p| world.person(*p));
    let hungry = || hungry().filter_map(|p| Some((p.hungry?, p.health)));
    if hungry().count() * HUNGRY_PART > world.residents.len() {
        return hungry().min_by_key(|(_, health)| *health).map(|h| h.0);
    }
    let growing = world.agriculture.stage == FieldStage::Growing;
    let by_rain = matches!(world.homeland.profile().crop.drinks, Drinks::Soil);
    let dry = matches!(world.hydrology.soil_band, SoilBand::Parched | SoilBand::Dry);
    (growing && by_rain && dry).then_some(world.hydrology.soil_event)
}

/// What somebody among them would have a god put right.
fn wish(world: &World) -> Option<EventId> {
    let people = || world.residents.iter().map(|p| world.person(*p));
    let weakest = people().filter(|p| p.weak.is_some());
    let weakest = weakest.min_by_key(|p| p.health).and_then(|p| p.weak);
    let hungry = || people().filter(|p| p.hungry.is_some());
    let burnt = world.works.burnt.first().map(|b| b.event);
    let poor = || world.resident_households().find_map(|h| h.workless);
    weakest
        .or_else(|| hungry().min_by_key(|p| p.health).and_then(|p| p.hungry))
        .or(burnt)
        .or_else(poor)
}

/// They prayed a season ago, the trouble is still there, and nothing that came since
/// was this god's doing as they see it.
fn despair(world: &mut World, god: God, trouble: EventId) {
    let mut unheard = None;
    for event in lately(world, PLEAS_APART) {
        match event.kind {
            EventKind::Prayed { god: to, .. } if to == god => {
                unheard = (event.causes[0] == trouble).then_some(event.id);
                break;
            }
            // What one house thanks a god for is no answer to all of them.
            EventKind::Credited {
                god: by,
                verdict: Verdict::Thanks,
                ..
            } if by == god && by_many(world, event) => return,
            _ => {}
        }
    }
    let Some(prayer) = unheard else { return };
    let mut changes = Vec::new();
    for (person, held) in talkers(world) {
        let trust = held[god as usize].trust;
        if trust >= HOPES {
            changes.push(Change {
                person,
                god,
                feeling: Feeling::Trust,
                by: -(trust * UNHEARD / MAX),
                why: Some(prayer),
            });
        }
    }
    world.sway_all(&changes);
}

/// Something good that people hold to be the doing of a god.
pub(super) struct Kindness {
    /// How much it means to whom it hit, permille.
    pub hard: i32,
    /// What such a deed costs a god, whoever did this one.
    pub price: i64,
    /// How many the god was thanked for in the year before.
    pub before: i32,
    pub credited: EventId,
}

/// Those of `camp`, among `heads` who say whose doing it was, who trust a god thank it.
pub(super) fn give_thanks(
    world: &mut World,
    god: God,
    deed: &Kindness,
    camp: &[PersonId],
    heads: usize,
) {
    if deed.hard < HELP {
        return;
    }
    let thankful = faithful(world, god).filter(|(p, _)| camp.binary_search(p).is_ok());
    let thankful: Vec<(PersonId, i64)> = thankful.map(|(p, f)| (p, i64::from(f.trust))).collect();
    let trust = thankful.iter().map(|t| t.1).sum();
    let favour = welcome(world, god, thanks(trust, deed, camp.len(), heads));
    if favour < LEAST {
        return;
    }
    let people: Vec<PersonId> = thankful.iter().map(|t| t.0).collect();
    let kind = EventKind::Thanked {
        god,
        heads: people.len() as i32,
        favour,
    };
    let divided = camp.len() < heads;
    let named: &[PersonId] = if divided { &people } else { &[] };
    world.emit_favour(kind, &[deed.credited], named, None);
}

/// Favour from people who hold so much trust together, `camp` of `heads` who say
/// something. Both camps together never give more than such a deed costs, so that
/// nobody lives off thanks, and for the next one of a year they give less.
fn thanks(trust: i64, deed: &Kindness, camp: usize, heads: usize) -> i64 {
    let gives = worth(trust, THANKS) * i64::from(deed.hard) / i64::from(MAX);
    let most = deed.price * camp as i64 / heads.max(1) as i64;
    gives.min(most) * i64::from(USED_TO) / i64::from(USED_TO + deed.before)
}

/// `waited` for so long since the day of offerings came round.
fn offer(world: &mut World, god: God, waited: Tick) {
    let to = |k: &EventKind| matches!(k, EventKind::OfferingMade { god: to, .. } if *to == god);
    let done = waited > 0 && lately(world, waited).any(|e| to(&e.kind));
    if done {
        return;
    }
    let mut homes: Vec<HouseholdId> = Vec::new();
    let mut fear = 0;
    for (person, held) in talkers(world) {
        let faith = &held[god as usize];
        if faith.fear >= BELIEVES && faith.fear > faith.trust {
            fear += i64::from(faith.fear);
            homes.push(world.person(person).household);
        }
    }
    homes.sort_unstable();
    homes.dedup();
    homes.retain(|h| can_spare(world, *h));
    if homes.is_empty() {
        return;
    }
    let mut dice = world.dice(&format!("offerings to {god}"));
    let home = *dice.pick(&homes);
    let Some(why) = most_afraid(world, home, god) else {
        return;
    };
    let grams = GIVES_DAYS * world.household_need(home);
    let favour = welcome(world, god, worth(fear, OFFERING));
    world.offer_food(home, god, grams, favour.max(1), &[why]);
}

fn lately(world: &World, within: Tick) -> impl Iterator<Item = &Event> {
    let events = world.events.iter().rev();
    events.take_while(move |e| world.tick - e.tick <= within)
}

/// Nobody gives away what they need themselves.
fn can_spare(world: &World, home: HouseholdId) -> bool {
    let has = world.food.balance(Food::Pantry(home));
    let days = GIVES_DAYS + KEEPS_DAYS;
    world.household(home).short.is_none() && has >= days * world.household_need(home)
}

/// What made whoever fears the god most in this house do so.
fn most_afraid(world: &World, home: HouseholdId, god: God) -> Option<EventId> {
    let gods = world.gods.as_ref()?;
    let members = world.household(home).members.iter();
    let held = members.filter_map(|p| Some((*p, gods.faith(*p, god)?)));
    let (person, faith) = held.max_by_key(|(p, f)| (f.fear, *p))?;
    let why = faith.fear_why;
    Some(if why.land == world.homeland {
        why.event
    } else {
        world.person(person).origin
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thanks_never_pay_for_a_deed_and_less_for_the_next() {
        for price in [1, 3, 40, 96, 600] {
            for heads in [1, 2, 9, 60, 200, 900_usize] {
                for trust in [100, 300, 700, 1000] {
                    let mut last = [i64::MAX; 2];
                    for before in 0..40 {
                        let credited = EventId(0);
                        let deed = Kindness {
                            hard: MAX,
                            price,
                            before,
                            credited,
                        };
                        let mut both = 0;
                        let camps = [heads - heads / 3, heads / 3];
                        for (last, camp) in last.iter_mut().zip(camps) {
                            let favour = thanks(camp as i64 * trust, &deed, camp, heads);
                            assert!(favour <= *last);
                            *last = favour;
                            both += favour;
                        }
                        assert!(both <= price, "{both} for {price} from {heads}");
                    }
                    assert!(last[0] * 5 <= price, "still {} for {price}", last[0]);
                }
            }
        }
    }
}
