//! What stands on screen in a life, as data. Everything here is made of what the
//! person knows and of what stands open this evening.

use kepler_sim::life::{self, Choice, Met, Open, Standing};
use kepler_sim::{PersonId, World};

use super::words::{self, Group, Names};
use super::{AT_ONCE, Do, Life, Stage};

/// The line across the top.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Strip {
    pub name: String,
    pub about: String,
    pub when: String,
    /// Hours left, and the larder.
    pub tonight: Option<String>,
    pub larder: Option<String>,
    pub may_pass: bool,
}

/// A sentence to choose, with the time it takes.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Row {
    pub words: String,
    /// All of it, where `words` is cut short.
    pub full: Option<String>,
    pub time: String,
    pub what: Do,
}

/// What is open with one who stands there.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Panel {
    pub name: String,
    pub about: String,
    /// What is known of how they stand, a line each.
    pub known: Vec<String>,
    pub rows: Vec<Row>,
    /// How many more there are behind these.
    pub more: usize,
    /// The rows are those of one group, and there is a way back.
    pub within: bool,
    /// The story that was told, above the answer to it.
    pub recall: Option<String>,
    /// A sentence in place of the rows: an answer, or that there is nothing.
    pub said: Option<String>,
}

/// A page in the middle of the picture.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Sheet {
    pub title: String,
    pub lines: Vec<String>,
    pub buttons: Vec<(String, Do)>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Page {
    /// Time passes: the picture is covered, with these words.
    pub veil: Option<String>,
    pub strip: Option<Strip>,
    /// Those one can turn to, oneself first, with what is written for them.
    pub people: Vec<(PersonId, String)>,
    pub panel: Option<Panel>,
    pub sheet: Option<Sheet>,
    /// Where the keys are.
    pub cursor: usize,
    pub row: usize,
}

/// What the keys can press.
pub(super) struct Buttons {
    pub people: Vec<PersonId>,
    pub rows: Vec<Do>,
}

/// Oneself, then those beside, this evening. Empty outside one.
pub(super) fn roster(world: &World, who: PersonId) -> Vec<PersonId> {
    match life::evening(world) {
        Some(evening) => [who]
            .into_iter()
            .chain(words::those_shown(&evening).iter().map(|m| m.id))
            .collect(),
        None => Vec::new(),
    }
}

pub(super) fn buttons(life: &Life, world: &World) -> Buttons {
    let page = page(life, world);
    let mut rows: Vec<Do> = Vec::new();
    if let Some(sheet) = &page.sheet {
        rows.extend(sheet.buttons.iter().map(|b| b.1));
    } else if let Some(panel) = &page.panel {
        rows.extend(panel.rows.iter().map(|r| r.what));
        if panel.more > 0 {
            rows.push(Do::More);
        }
        if panel.said.is_some() {
            rows.push(Do::Close);
        }
    }
    Buttons {
        people: page.people.iter().map(|p| p.0).collect(),
        rows,
    }
}

fn death(world: &World, dead: PersonId, waiting: bool) -> Sheet {
    let mut lines = vec![words::death(world, dead), words::leaves(world, dead)];
    let mut buttons = Vec::new();
    match life::standing(world) {
        Standing::Lives(heir) => {
            lines.extend(why(world, dead, heir));
            buttons.push((words::go_on_as(world, dead, heir), Do::GoOn));
        }
        Standing::Waits { heir, .. } => {
            lines.extend(why(world, dead, heir));
            lines.push(words::not_yet_grown(world, dead, heir));
            if !waiting {
                buttons.push(("Let the years pass".into(), Do::WaitYears));
            }
        }
        Standing::God | Standing::Away(_) => {
            lines.push("Nobody is left to go on. The line ends here.".into());
        }
    }
    buttons.push(("Be a god again".into(), Do::Leave));
    Sheet {
        title: world.person(dead).name(),
        lines: lines.iter().map(|line| words::balanced(line)).collect(),
        buttons,
    }
}

fn why(world: &World, dead: PersonId, heir: PersonId) -> Option<String> {
    words::why_heir(world, dead, heir, life::why_heir(world, heir)?)
}

fn strip(world: &World, who: PersonId, may_pass: bool) -> Strip {
    let mut strip = Strip {
        name: world.person(who).name(),
        when: words::when(world.tick),
        may_pass,
        ..Strip::default()
    };
    match life::known(world).filter(|k| k.who.id == who) {
        Some(known) => {
            strip.about = words::age_and_trade(known.who.age, known.who.trade);
            strip.larder = Some(words::larder(known.larder).into());
        }
        None => strip.about = "far from the village".into(),
    }
    strip.tonight = life::evening(world).map(|e| words::hours_left(&e));
    strip
}

fn panel(world: &World, who: PersonId, life: &Life) -> Option<Panel> {
    let open = life.open?;
    let evening = life::evening(world)?;
    let known = life::known(world)?;
    let met: &Met = if open == who {
        &known.who
    } else {
        evening.beside.iter().find(|m| m.id == open)?
    };
    let (name, (about, facts)) = if open == who {
        let own = ("What concerns nobody here".into(), Vec::new());
        ("You".into(), own)
    } else {
        let (line, mut facts) = words::about(world, met, known.who.age);
        // How one is thought of counts where one asks them to stand behind something.
        let word = evening.open.iter().any(|o| {
            let asks = matches!(
                o.choice,
                Choice::SpeakForWork(_) | Choice::SpeakForCustom(_)
            );
            asks && o.to == Some(open)
        });
        facts.extend(evening.standing.filter(|_| word).map(words::standing));
        (met.name.clone(), (line, facts))
    };
    let mut panel = Panel {
        name,
        about,
        known: facts,
        rows: Vec::new(),
        more: 0,
        within: false,
        recall: life.recall.clone(),
        said: life.said.clone(),
    };
    if panel.said.is_some() {
        return Some(panel);
    }
    let all = words::open_with(world, &evening, who, open);
    if all.is_empty() {
        panel.said = Some(if evening.free_at >= evening.until {
            "The evening is over.".into()
        } else {
            "There is nothing to decide here tonight.".into()
        });
        return Some(panel);
    }
    let names = Names { world };
    // A story stands in the list as what tells it from the others, never cut; the
    // whole of it unfolds under the pointer. `alone` says whom it would be told.
    let row = |o: &Open, alone: bool| {
        let full = names.choice(o.choice, o.to);
        let headline = match o.choice {
            Choice::Tell { tale, change } => names.headline(tale, change),
            _ => None,
        };
        let short = match headline {
            Some(line) if alone => {
                let whom = o.to.map(|p| world.person(p).given.clone());
                let whom = whom.unwrap_or_else(|| "them".into());
                Some(format!("Tell {whom}: {line}"))
            }
            Some(line) => Some(line),
            None => words::cut(&full),
        };
        Row {
            time: words::minutes(o.minutes),
            what: Do::Choose(o.choice, o.to),
            full: short.is_some().then(|| full.clone()),
            words: short.unwrap_or(full),
        }
    };
    let inside = |group| move |o: &&&Open| Group::of(o.choice) == group;
    let rows: Vec<Row> = match life.group {
        Some(group) => {
            panel.within = true;
            all.iter()
                .filter(inside(Some(group)))
                .map(|o| row(o, false))
                .collect()
        }
        None => {
            let own = all.iter().filter(inside(None)).map(|o| row(o, true));
            let groups = Group::ALL.into_iter().filter_map(|group| {
                let mut of_it = all.iter().filter(inside(Some(group)));
                let first = of_it.next()?;
                // One alone needs no list of its own.
                Some(match of_it.next() {
                    None => row(first, true),
                    Some(_) => Row {
                        words: group.line(&world.person(open).given),
                        full: None,
                        time: String::new(),
                        what: Do::Group(group),
                    },
                })
            });
            own.chain(groups).collect()
        }
    };
    // At most so many lines, the one that leads on included.
    let at_once = if rows.len() > AT_ONCE {
        AT_ONCE - 1
    } else {
        AT_ONCE
    };
    let pages = rows.len().div_ceil(at_once).max(1);
    let from = (life.page % pages) * at_once;
    let total = rows.len();
    panel.rows = rows.into_iter().skip(from).take(at_once).collect();
    panel.more = total - panel.rows.len();
    if life.keyed
        && let Some(row) = panel.rows.get_mut(life.row)
        && let Some(full) = row.full.take()
    {
        row.words = full;
    }
    Some(panel)
}

pub(super) fn page(life: &Life, world: &World) -> Page {
    let Some(who) = life.who else {
        return Page::default();
    };
    let mut page = Page {
        cursor: life.cursor,
        row: life.row,
        ..Page::default()
    };
    if life.leaving {
        page.sheet = Some(Sheet {
            title: "Leave this life?".into(),
            lines: vec!["They go on without you. You can take the life up again.".into()],
            buttons: vec![("Leave".into(), Do::Leave), ("Stay".into(), Do::Stay)],
        });
        return page;
    }
    match life.stage {
        Stage::Over => page.sheet = Some(death(world, who, false)),
        Stage::Years => {
            page.veil = Some(words::when(world.tick));
            if matches!(life::standing(world), Standing::Waits { .. }) {
                page.sheet = Some(death(world, who, true));
            }
        }
        Stage::Passing(_) => {
            page.veil = Some(words::when(world.tick));
            page.strip = Some(strip(world, who, false));
        }
        Stage::Evening => {
            page.strip = Some(strip(world, who, true));
            let all = roster(world, who);
            // Two of one name are told apart by their house.
            let given = |p: PersonId| &world.person(p).given;
            let shared = |p: PersonId| {
                let same = |o: &PersonId| *o != p && *o != who && given(*o) == given(p);
                all.iter().any(same)
            };
            page.people = all
                .iter()
                .map(|&p| {
                    let name = if p == who {
                        "You".into()
                    } else if shared(p) {
                        world.person(p).name()
                    } else {
                        given(p).clone()
                    };
                    (p, name)
                })
                .collect();
            page.panel = panel(world, who, life);
        }
    }
    page
}
