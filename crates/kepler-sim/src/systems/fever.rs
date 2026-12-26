//! Fever: an illness that only the player can send.
//!
//! Owns `world.powers.fevers` and `world.powers.ill`. Runs daily after people,
//! and does nothing while nobody is ill.
//!
//! `approximate`: nobody catches it from anybody. Whom a fever strikes, on which
//! day and for how long is drawn once for each person from the fever itself.
//! Beds, care and cleanliness are not simulated.
//! - Striking. Within 30 days a share of the residents falls ill, by severity.
//!   `FellIll`, caused by the command. Who has a fever does not catch another.
//! - Suffering, two to four weeks. Health falls every day by more than a well-fed
//!   body regains, and the ill stay at home, see `systems::people`. The daily risk
//!   of death rises with severity, is far higher for the smallest children
//!   and the old, three times as high for whom hunger has weakened, and lower
//!   where a healer's house stands. `Died` of
//!   `Fever` cites the `FellIll` and, if hunger made the difference, that too.
//! - Recovering. When the fever leaves them people are over it once their health
//!   no longer puts them in danger, within 60 days, or when it is hunger that keeps
//!   them low. `Recovered` cites the `FellIll`. Until then demography owes to the
//!   fever a death that would not have come at full health.
//! - Who falls ill cannot take the road, so an illness begins and ends here.
//! - Of those who fill the common store the fields note the fever as labour lost.

use crate::clock::{DAY, Tick};
use crate::commands::Illness;
use crate::dice::Dice;
use crate::events::{DeathReason, EventKind};
use crate::ids::PersonId;
use crate::people::Person;
use crate::systems::System;
use crate::systems::demography::{FRAIL_HEALTH, hunger_behind};
use crate::world::{World, note_cause};

/// Days within which a fever strikes.
const SPREAD_DAYS: usize = 30;
/// Days that it lasts for one person: at least, and how many counts are possible.
const COURSE_DAYS: (usize, usize) = (14, 15);
/// The longest course a fever can take in one person.
pub(crate) const LONGEST_COURSE: Tick = (COURSE_DAYS.0 + COURSE_DAYS.1 - 1) as Tick * DAY;
/// Most days that somebody who has come through stays in danger.
const WEAK_DAYS: Tick = 60;

/// By severity: the share of the residents it strikes, the health it costs a day,
/// and the daily risk of death that the factors below are for.
const SHARE: [f64; 3] = [0.25, 0.45, 0.65];
const TOLL: [i32; 3] = [12, 20, 30];
const RISK: [f64; 3] = [0.001_6, 0.003_0, 0.006_0];

/// Factors on the risk, by age below so many years, and from 60 years on.
const RISK_BY_AGE: [(i32, f64); 5] = [(2, 10.0), (5, 7.0), (10, 2.5), (50, 0.8), (60, 3.0)];
const RISK_OF_THE_OLD: f64 = 10.0;
const RISK_OF_THE_STARVED: f64 = 3.0;

pub struct Fever;

impl System for Fever {
    const NAME: &'static str = "fever";
    const PERIOD: Tick = DAY;

    fn run(world: &mut World) {
        if world.powers.fevers.is_empty() && world.powers.ill.is_empty() {
            return;
        }
        suffer(world);
        strike(world);
    }
}

fn by_severity<T: Copy>(row: &[T; 3], severity: u32) -> T {
    row[severity.clamp(1, 3) as usize - 1]
}

fn strike(world: &mut World) {
    let now = world.tick;
    for fever in world.powers.fevers.clone() {
        let day = (now - fever.since + DAY - 1) / DAY;
        for person in world.residents.clone() {
            // The same draws on every day, so that nothing has to be kept.
            let stream = format!("fever {} {person}", world.unlived(fever.event));
            let mut dice = Dice::new(world.luck(), &stream, fever.since);
            let struck = dice.chance(by_severity(&SHARE, fever.severity));
            let strikes_on = 1 + dice.below(SPREAD_DAYS) as Tick;
            let (least, counts) = COURSE_DAYS;
            let days = (least + dice.below(counts)) as Tick;
            if !struck || strikes_on != day || world.powers.illness(person).is_some() {
                continue;
            }
            let event = world.emit_person(EventKind::FellIll, &[fever.event], person);
            world.powers.ill.push(Illness {
                person,
                severity: fever.severity,
                until: now + days * DAY,
                event,
            });
            if world.person(person).occupation.feeds() {
                note_cause(&mut world.agriculture.labour_lost, fever.event);
            }
        }
    }
    let over = |since: Tick| now - since >= SPREAD_DAYS as Tick * DAY;
    world.powers.fevers.retain(|f| !over(f.since));
}

fn suffer(world: &mut World) {
    let mut dice = world.dice(Fever::NAME);
    let nursed = world.works.gains().risk as f64 / 1000.0;
    for ill in world.powers.ill.clone() {
        let roll = dice.unit();
        if world.tick <= ill.until {
            let person = &mut world.people[ill.person.index()];
            // It never kills by this alone, nor lifts up who is starving already.
            let left = (person.health - by_severity(&TOLL, ill.severity)).max(1);
            person.health = person.health.min(left);
            let age = world.person(ill.person).age(world.tick);
            let mut risk = daily_risk(age, ill.severity) * nursed;
            let mut causes = vec![ill.event];
            if roll >= risk && hunger_behind(world, world.person(ill.person)) {
                risk *= RISK_OF_THE_STARVED;
                causes.extend(world.person(ill.person).troubles());
            }
            if roll < risk {
                world.death(ill.person, DeathReason::Fever, &causes);
            }
        } else if out_of_danger(world, &ill) {
            recover(world, ill.person, &ill);
        }
    }
}

fn daily_risk(age: i32, severity: u32) -> f64 {
    let row = RISK_BY_AGE.iter().find(|(below, _)| age < *below);
    by_severity(&RISK, severity) * row.map_or(RISK_OF_THE_OLD, |(_, factor)| *factor)
}

/// Whether nothing that may still happen to them is owed to the fever.
fn out_of_danger(world: &World, ill: &Illness) -> bool {
    let person: &Person = world.person(ill.person);
    person.health >= FRAIL_HEALTH
        || person.hungry.is_some()
        || world.tick - ill.until >= WEAK_DAYS * DAY
}

fn recover(world: &mut World, person: PersonId, ill: &Illness) {
    world.emit_person(EventKind::Recovered, &[ill.event], person);
    world.powers.ill.retain(|i| i.person != person);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{self, Command};
    use crate::ids::EventId;
    use crate::works::{Stage, WHOLE, Work, WorkKind};
    use crate::{Homeland, Sim};

    #[test]
    fn where_a_healers_house_stands_fewer_die_of_the_same_fever() {
        let killed = |healer: bool| -> usize {
            let fever = |seed| {
                let mut world = Sim::found(Homeland::Woods, seed).world().clone();
                if healer {
                    world.works.built.push(Work {
                        kind: WorkKind::Healer,
                        nth: 0,
                        stage: Stage::Standing,
                        since: 0,
                        condition: WHOLE,
                        done: 1,
                        wanted: 1,
                        champion: None,
                        begun: EventId(0),
                        event: EventId(0),
                    });
                }
                commands::apply(&mut world, Command::Fever { severity: 3 });
                for _ in 0..60 {
                    world.tick += DAY;
                    Fever::run(&mut world);
                }
                let of_fever = |e: &&crate::Event| {
                    let reason = DeathReason::Fever;
                    matches!(e.kind, EventKind::Died { reason: r, .. } if r == reason)
                };
                world.events.iter().filter(of_fever).count()
            };
            (1..=8).map(fever).sum()
        };
        let (alone, nursed) = (killed(false), killed(true));
        assert!(alone > 40, "{alone}");
        assert!(nursed * 100 < alone * 75, "{nursed} of {alone}");
    }
}
