//! For pictures: take a life up before the window opens, by the same commands a
//! player would send.

use bevy::prelude::*;
use kepler_sim::clock::{DAY, HOUR, YEAR};
use kepler_sim::life::{self, Choice, Open, Standing};
use kepler_sim::{Command, PersonId, World};

use super::words::Group;
use super::{Do, Life, Stage, coming, page};
use crate::bridge::{Phase, Timeline};

/// What a picture is to show.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    /// A person's number, or `auto`.
    pub live: String,
    /// `auto`, `self` or a number: whose sentences are open.
    pub open: Option<String>,
    /// Choose the first of them.
    pub choose: bool,
    /// Open the stories first, and choose among those.
    pub story: bool,
    /// Go on until the person has died.
    pub to_death: bool,
}

#[derive(Resource)]
struct Posing {
    open: Option<String>,
    choose: bool,
    story: bool,
}

/// Somebody who may be lived, young and not yet married if there is one.
fn anybody(world: &World) -> Option<PersonId> {
    let may = |p: &&PersonId| life::refusal_to_live(world, **p).is_none();
    let young = world.residents.iter().filter(may).find(|p| {
        let person = world.person(**p);
        person.partner.is_none() && (20..=30).contains(&person.age(world.tick))
    });
    young.or_else(|| world.residents.iter().find(may)).copied()
}

/// Take up the life and go to where the picture is.
pub fn pose(app: &mut App, wish: Wish) -> Result<(), String> {
    let mut timeline = app.world_mut().resource_mut::<Timeline>();
    let who = match wish.live.as_str() {
        "auto" => anybody(timeline.world()).ok_or("nobody may be lived")?,
        number => PersonId(number.parse().map_err(|_| "not a person's number")?),
    };
    if let Some(why) = life::refusal_to_live(timeline.world(), who) {
        return Err(why.words().into());
    }
    timeline.command(Command::Live { person: who });
    let until = coming(timeline.world().tick);
    let ticks = until - timeline.world().tick;
    timeline.skip(ticks);
    if wish.to_death {
        let limit = timeline.world().tick + 90 * YEAR;
        while !timeline.world().person(who).is_dead() && timeline.world().tick < limit {
            timeline.skip(10 * DAY);
        }
        // As if the death had been seen: on to a morning, to be seen by day.
        let morning = DAY - timeline.world().tick % DAY + 10 * HOUR;
        timeline.skip(morning);
    }
    let (seed, tick) = (timeline.world().seed, timeline.world().tick);
    let stage = if wish.to_death {
        Stage::Over
    } else {
        Stage::Evening
    };
    let speed = timeline.speed();
    timeline.set_speed(0);
    app.insert_resource(Life {
        who: Some(who),
        stage,
        seed,
        tick,
        speed,
        arrive: true,
        ..Life::default()
    });
    app.insert_resource(Posing {
        open: wish.open,
        choose: wish.choose,
        story: wish.story,
    })
    .add_systems(Update, hand.in_set(Phase::Input));
    Ok(())
}

/// Whom `auto` opens: whoever has the most open with them.
fn busiest(world: &World, me: PersonId, story: bool) -> Option<PersonId> {
    let evening = life::evening(world)?;
    let count = |p: &PersonId| {
        let open = super::words::open_with(world, &evening, me, *p);
        let told = |o: &&&Open| !story || matches!(o.choice, Choice::Tell { .. });
        open.iter().filter(told).count()
    };
    let others = evening.beside.iter().map(|m| m.id);
    others.rev().max_by_key(count)
}

/// Press what a player would, one thing a frame.
fn hand(
    mut posing: ResMut<Posing>,
    mut life: ResMut<Life>,
    timeline: Res<Timeline>,
    mut frames: Local<u32>,
) {
    *frames += 1;
    let Some(me) = life.who else { return };
    if *frames < 3 || life::standing(timeline.world()) != Standing::Lives(me) {
        return;
    }
    if let Some(open) = posing.open.take() {
        let person = match open.as_str() {
            "self" => Some(me),
            "auto" => busiest(timeline.world(), me, posing.story),
            number => number.parse().ok().map(PersonId),
        };
        life.wanted.extend(person.map(Do::Person));
    } else if life.open.is_some() {
        let rows = page::buttons(&life, timeline.world()).rows;
        if posing.story && life.group.is_none() && rows.contains(&Do::Group(Group::Tales)) {
            life.wanted.push(Do::Group(Group::Tales));
        } else if posing.choose {
            posing.choose = false;
            let story = |d: &&Do| matches!(d, Do::Choose(Choice::Tell { .. }, _));
            let row = if posing.story {
                rows.iter().find(story)
            } else {
                rows.first()
            };
            life.wanted.extend(row.copied());
        } else if posing.story && life.group.is_none() {
            life.wanted.push(Do::More);
        }
    }
}
