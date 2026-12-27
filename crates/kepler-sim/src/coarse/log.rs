//! The history of a far settlement: what still explains the present, by the month
//! or summed up by the year.
//!
//! `approximate`, all of it: an entry counts heads and names nobody. Births, deaths
//! of age and mishap, weddings and food are told once a year; what turns the life of
//! the settlement is told in the month it happens.

mod pack;

use serde::{Deserialize, Serialize};

use super::Lived;
use super::found::Why;
use super::moves::Draw;
use crate::clock::{DAY, Tick};
use crate::commands::Command;
use crate::continent::bonds::What;
use crate::continent::goods::Good;
use crate::customs::{Form, Lesson};
use crate::events::{ArriveReason, FoodSource, LeaveReason};
use crate::gods::{Feeling, God, Verdict, price};
use crate::ids::{EventId, SettlementId};
use crate::settlements::Cited;
use crate::works::WorkKind;
use crate::world::Regime;

/// Food in kilograms, money in pence.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Told {
    /// The land itself, and that people settled it. The only root but the weather.
    Land,
    /// From here on the settlement is counted and not simulated person by person.
    TakenOver {
        residents: u32,
        homes: u32,
    },
    Weather {
        regime: Regime,
    },
    /// `permille` of a perfect season.
    Harvest {
        kg: u32,
        lost_kg: u32,
        permille: u16,
    },
    /// A year of one of the other livings, and how full the stock was at the end.
    Won {
        source: FoodSource,
        kg: u32,
        permille: u16,
    },
    Scarce {
        source: FoodSource,
        permille: u16,
    },
    Recovered {
        source: FoodSource,
        permille: u16,
    },
    /// A year of caravans.
    Traders {
        kg: u32,
        pence: u32,
    },
    StoreLow {
        days: u32,
    },
    StoreEmpty,
    StoreFilled {
        days: u32,
    },
    PriceRose {
        from: u32,
        to: u32,
    },
    PriceFell {
        from: u32,
        to: u32,
    },
    /// Eaten and spoiled in a year, and sold beyond the map.
    Kept {
        eaten: u32,
        spoiled: u32,
        sold: u32,
    },
    Born {
        heads: u16,
    },
    Wed {
        couples: u16,
    },
    /// Of age, a mishap or an illness, in a year.
    Died {
        heads: u16,
    },
    /// Of hunger or the weakness it left, in a month.
    Starved {
        heads: u16,
    },
    Left {
        heads: u16,
        reason: LeaveReason,
    },
    /// `back`: how many of them had lived here before. The others are numbered from
    /// `first` on.
    Came {
        heads: u16,
        back: u16,
        reason: ArriveReason,
        first: u32,
    },
    /// Orphans and lone old people found another home.
    TakenIn {
        heads: u16,
    },
    Custom {
        from: Form,
        to: Form,
        lesson: Lesson,
        years: u8,
    },
    Idea {
        work: WorkKind,
    },
    Begun {
        work: WorkKind,
        nth: u8,
        pence: u32,
    },
    Finished {
        work: WorkKind,
        nth: u8,
    },
    Worn {
        work: WorkKind,
        nth: u8,
    },
    Mended {
        work: WorkKind,
        nth: u8,
    },
    Ruined {
        work: WorkKind,
        nth: u8,
    },
    HouseBurned,
    StoreBurned {
        kg: u32,
    },
    /// Every plot for a house was taken, and there were some who waited for one.
    NoPlotLeft {
        homes: u32,
    },
    /// These went away to found another village.
    Founders {
        village: SettlementId,
        heads: u16,
        why: Why,
    },
    /// Married into another settlement, in a year.
    WedAway {
        heads: u16,
    },
    /// Came to marry here, in a year, numbered from `first` on.
    WedHere {
        heads: u16,
        first: u32,
    },
    /// Sold to another village at so many pence a kilogram, the way included.
    LoadsSent {
        called_by: Cited,
        kg: u32,
        ask: u16,
    },
    LoadsCame {
        sent: Cited,
        kg: u32,
        ask: u16,
    },
    /// The share in a bridge on a way that its loads go.
    Bridge {
        pence: u32,
    },
    /// The village came to an end, and the last `heads` people left it.
    Over {
        heads: u16,
    },
    // Only told to a full world, by `look`:
    /// What speaks for a work, once a year each.
    Lived {
        what: Lived,
    },
    /// From here on people are simulated one by one again.
    Looked {
        residents: u32,
        homes: u32,
    },
    // Only where there are gods:
    /// A god used a power, and paid its price. A root if it was the player.
    Deed {
        god: God,
        command: Command,
    },
    /// So much of the village holds this god to its first cause. `right`: as it is,
    /// which nobody there knows.
    Credited {
        god: God,
        verdict: Verdict,
        right: bool,
        percent: u8,
    },
    /// Favour for a year of prayers, thanks and offerings, and food offered.
    Gave {
        god: God,
        prayed: u16,
        thanked: u16,
        offered: u16,
        kg: u16,
    },
    /// Of a fever that a god sent.
    Fever {
        ill: u16,
        died: u16,
    },
    /// `nth` is the index in the list of shrines.
    ShrineBegun {
        nth: u8,
        god: God,
        built_of: Feeling,
    },
    ShrineFinished {
        nth: u8,
        god: God,
        built_of: Feeling,
    },
    ShrineWorn {
        nth: u8,
        god: God,
        built_of: Feeling,
    },
    ShrineRuined {
        nth: u8,
        god: God,
        built_of: Feeling,
    },
    Forgotten {
        god: God,
    },
    // Whatever is added stands last: the number of a kind goes into the hash of every
    // village, by any rule.
    /// Who had left went to live in another village.
    WentTo {
        village: SettlementId,
        /// What there spoke for it, if one thing did.
        called_by: Option<Cited>,
        heads: u32,
        draw: Draw,
        /// What decided it, at home and there, see [`Draw::told`].
        here: u32,
        there: u32,
    },
    /// Came from another village to live here, numbered from `first` on.
    CameFrom {
        sent: Cited,
        heads: u32,
        first: u32,
        draw: Draw,
    },
    /// Had left, found no better place and came home.
    CameBack {
        heads: u32,
    },
    /// For so many villages, and what those live by who were to buy most.
    ShopOpened {
        good: Good,
        buyers: u32,
        called_by: Option<Cited>,
    },
    /// Three years long it did not feed those who worked there.
    ShopClosed {
        good: Good,
        /// The workshop where those buy now who bought most.
        lost: Option<Cited>,
    },
    /// In a year, for goods made here.
    GoodsSold {
        pence: u32,
        /// What those live by who bought most.
        called_by: Cited,
    },
    /// In a year, for goods made elsewhere.
    GoodsBought {
        pence: u32,
        /// The opening of the workshop that sold most.
        made_by: Cited,
    },
    /// It put itself under another, `deed.home`, for what that did most of all.
    Knelt {
        what: What,
        deed: Cited,
    },
    /// It is bound to `deed.home` no more. `what` speaks most against that, or it is
    /// what bound them and has faded.
    BrokeAway {
        what: What,
        deed: Cited,
    },
    /// Of so many settlements under this one only those are `left`.
    StateFell {
        had: u32,
        left: u32,
        /// How the one with most people went.
        first: Cited,
    },
    /// In a year, by the settlement itself and from what it got as dues.
    DuesPaid {
        to: SettlementId,
        due: Due,
        kg: u32,
        pence: u32,
    },
    /// What was owed and could not be given.
    DuesMissed {
        to: SettlementId,
        due: Due,
        kg: u32,
        pence: u32,
    },
    /// What arrived in a year, from so many.
    DuesCame {
        payers: u32,
        kg: u32,
        pence: u32,
        /// How the one that gave most paid it.
        most: Cited,
    },
    /// In a year. `left`: of a hundred parts that lay in the ground.
    SilverDug {
        pence: u32,
        left: u8,
    },
    /// So many could not live by a craft and work on the land from now on.
    TookToTheLand {
        heads: u32,
    },
}

/// Why dues are paid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Due {
    /// To the one it knelt to.
    Head,
    /// To the great shrine of its god.
    Tithe,
    /// To the settlement from which its founders came.
    Rent,
}

impl Due {
    fn title(self) -> &'static str {
        match self {
            Self::Head => "as its dues",
            Self::Tithe => "for the shrine there",
            Self::Rent => "as rent to its mother village",
        }
    }
}

impl Told {
    /// What led to it in another settlement, most important of all its causes.
    pub(crate) fn elsewhere(&self) -> Option<Cited> {
        match *self {
            Self::LoadsSent { called_by, .. } => Some(called_by),
            Self::GoodsSold { called_by, .. } => Some(called_by),
            Self::GoodsBought { made_by, .. } => Some(made_by),
            Self::ShopClosed { lost, .. } => lost,
            Self::ShopOpened { called_by, .. } => called_by,
            Self::Knelt { deed, .. } | Self::BrokeAway { deed, .. } => Some(deed),
            Self::StateFell { first, .. } => Some(first),
            Self::DuesCame { most, .. } => Some(most),
            Self::WentTo { called_by, .. } => called_by,
            Self::LoadsCame { sent, .. } | Self::CameFrom { sent, .. } => Some(sent),
            _ => None,
        }
    }

    /// The favour this moved, and whose, as `EventKind::favour`.
    pub fn favour(&self) -> Option<(God, i64)> {
        match *self {
            Self::Deed { god, command } => Some((god, -price(&command))),
            Self::Gave {
                god,
                prayed,
                thanked,
                offered,
                ..
            } => {
                let all = [prayed, thanked, offered].map(i64::from);
                Some((god, all.iter().sum()))
            }
            _ => None,
        }
    }

    fn is_root(&self) -> bool {
        matches!(
            self,
            Self::Land | Self::Weather { .. } | Self::Deed { god: God::You, .. }
        )
    }

    /// For what a full world tells in no other way. No full stop at the end.
    pub(crate) fn sentence(&self) -> String {
        let of = |n: u32, one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        let people = |n: u32| of(n, "person", "people");
        let homes = |n: u32| of(n, "household", "households");
        let tonnes = |kg: u32| format!("{:.1} t", f64::from(kg) / 1000.0);
        let pounds = |pence: u32| format!("{:.2} pounds", f64::from(pence) / 100.0);
        match *self {
            Self::Land => "people settled the land".into(),
            Self::TakenOver {
                residents,
                homes: n,
            } => format!(
                "nobody watched the village any more, {} in {}; from here on only heads \
                 and sums are recorded",
                people(residents),
                homes(n)
            ),
            Self::Looked {
                residents,
                homes: n,
            } => format!(
                "the village was watched again, {} in {}; who was born and died unseen, and \
                 when those who live here moved, married or fell on hard times, is not recorded",
                people(residents),
                homes(n)
            ),
            Self::Weather { .. } => "the weather turned".into(),
            Self::Harvest { kg, .. } => format!("the harvest brought in {}", tonnes(kg)),
            Self::Won { kg, .. } => format!("a year's work off the fields gave {}", tonnes(kg)),
            Self::Scarce { .. } => "what the land gives grew scarce".into(),
            Self::Recovered { .. } => "what the land gives was plentiful again".into(),
            Self::Traders { kg, pence } => format!(
                "traders sold the village {} in that year, for {}",
                tonnes(kg),
                pounds(pence)
            ),
            Self::StoreLow { .. } => "the common store ran low".into(),
            Self::StoreEmpty => "the common store ran bare".into(),
            Self::StoreFilled { .. } => "the common store was filled again".into(),
            Self::PriceRose { .. } => "food grew dearer".into(),
            Self::PriceFell { .. } => "food grew cheaper".into(),
            Self::Kept {
                eaten,
                spoiled,
                sold,
            } => format!(
                "since the last count {} were eaten, {} spoiled and {} sold",
                tonnes(eaten),
                tonnes(spoiled),
                tonnes(sold)
            ),
            Self::Born { heads } => format!(
                "since the last count {} born; they were counted, not named",
                were(heads, "child was", "children were")
            ),
            Self::Wed { couples } => format!(
                "since the last count {} married; who they were is not recorded",
                were(couples, "couple", "couples")
            ),
            Self::Died { heads } => format!(
                "since the last count {} died of age or mishap",
                people(heads.into())
            ),
            Self::Starved { heads } => {
                format!("{} died of hunger within a month", people(heads.into()))
            }
            Self::Left { heads, reason } => {
                let why = match reason {
                    LeaveReason::Hunger => "out of hunger",
                    LeaveReason::NoWork => "for want of work",
                };
                format!("{} left {why}", people(heads.into()))
            }
            Self::Came { heads, back: 0, .. } => format!("{} came to settle", people(heads.into())),
            Self::Came { heads, .. } => format!("{} came home", people(heads.into())),
            Self::TakenIn { heads } => format!(
                "since the last count {} taken in by other households",
                were(heads, "person was", "people were")
            ),
            Self::Custom { .. } => "a custom changed".into(),
            Self::Idea { .. } => "somebody had an idea".into(),
            Self::Begun { work, .. } => format!("the village began a {}", work.title()),
            Self::Finished { work, .. } => format!("a {} was finished", work.title()),
            Self::Worn { work, .. } => format!("a {} fell into disrepair", work.title()),
            Self::Mended { work, .. } => format!("a {} was mended", work.title()),
            Self::Ruined { work, .. } => format!("a {} fell to ruin", work.title()),
            Self::HouseBurned => "a house burned down".into(),
            Self::StoreBurned { .. } => "a little of the common store burned".into(),
            Self::NoPlotLeft { homes: n } => format!(
                "there was no plot left for another house beside those of {}",
                homes(n)
            ),
            Self::Founders { heads, why, .. } => format!(
                "{} set out to found a village of their own, {}",
                people(heads.into()),
                why.because()
            ),
            Self::WedAway { heads } => format!(
                "since the last count {} left to marry in another village",
                people(heads.into())
            ),
            Self::WedHere { heads, .. } => format!(
                "since the last count {} came from other villages to marry",
                people(heads.into())
            ),
            Self::WentTo {
                village,
                heads,
                draw,
                here,
                there,
                ..
            } => format!(
                "{} who had left went to live in {village}, {}: {}",
                people(heads),
                draw.because(),
                draw.told(here, there)
            ),
            Self::CameFrom {
                sent, heads, draw, ..
            } => format!(
                "{} came from {} to live here, {}",
                people(heads),
                sent.home,
                draw.because()
            ),
            Self::CameBack { heads } => format!(
                "{} who had left found no better place and came home",
                people(heads)
            ),
            Self::ShopOpened { good, buyers, .. } => {
                let buyers = of(buyers, "village", "villages");
                format!("a {} opened to sell to {buyers}", good.maker())
            }
            Self::ShopClosed { good, lost } => {
                let lost = lost.map_or(String::new(), |l| {
                    format!(", since its buyers went to {}", l.home)
                });
                format!("the {} closed for want of custom{lost}", good.maker())
            }
            Self::GoodsSold { pence, called_by } => format!(
                "goods for {} were sold to other villages within a year, most to {}",
                pounds(pence),
                called_by.home
            ),
            Self::GoodsBought { pence, made_by } => format!(
                "goods for {} were bought from other villages within a year, most from {}",
                pounds(pence),
                made_by.home
            ),
            Self::Knelt { what, deed } => {
                format!("the village knelt to {}, which {}", deed.home, what.told())
            }
            Self::BrokeAway { what, deed } if what.speaks_for() => format!(
                "the village broke away from {}; that it {} was forgotten",
                deed.home,
                what.told()
            ),
            Self::BrokeAway { what, deed } => format!(
                "the village broke away from {}, which {}",
                deed.home,
                what.told()
            ),
            Self::StateFell { had, left, .. } => format!(
                "its rule fell apart: of {} that were bound to it {left} were left",
                of(had, "settlement", "settlements")
            ),
            Self::DuesPaid { to, due, kg, pence } => format!(
                "{} of food and {} were given to {to} within a year, {}",
                tonnes(kg),
                pounds(pence),
                due.title()
            ),
            Self::DuesMissed { to, due, kg, pence } => format!(
                "{} of food and {} were owed to {to} {}, and could not be given",
                tonnes(kg),
                pounds(pence),
                due.title()
            ),
            Self::DuesCame {
                payers, kg, pence, ..
            } => format!(
                "{} of food and {} came as dues within a year, from {}",
                tonnes(kg),
                pounds(pence),
                of(payers, "settlement", "settlements")
            ),
            Self::SilverDug { pence, left } => format!(
                "silver for {} was dug within a year; {left} in a hundred parts are left",
                pounds(pence)
            ),
            Self::TookToTheLand { heads } => format!(
                "{} could not live by a craft and took to the land",
                people(heads)
            ),
            Self::LoadsSent { called_by, kg, ask } => format!(
                "{} of food were sold to {}, where it was dear, for {ask} pence a kilogram",
                tonnes(kg),
                called_by.home
            ),
            Self::LoadsCame { sent, kg, ask } => format!(
                "{} of food came from {}, for {ask} pence a kilogram",
                tonnes(kg),
                sent.home
            ),
            Self::Bridge { pence } => format!(
                "the village gave {} for a bridge on the way its loads go",
                pounds(pence)
            ),
            Self::Over { heads: 0 } => "nobody was left, and the village fell empty".into(),
            Self::Over { heads } => format!(
                "the last {} gave up and left the village empty",
                people(heads.into())
            ),
            Self::Lived { what } => match what {
                Lived::Learnt(lesson) => format!("a year passed {}", lesson.lived()),
                Lived::Drought => "the fields went dry".into(),
                Lived::Cold => "it was colder than it should be".into(),
                Lived::ChildDied => "a small child died, of something other than hunger".into(),
                Lived::FeverKilled => "a fever killed".into(),
                Lived::WentShort => "a household could not get enough to eat".into(),
                Lived::AllSown => "every hectare was under the plough".into(),
                Lived::TradersCame => "traders came to sell their grain".into(),
            },
            Self::Deed { god, command } => {
                format!("{} used a power: {}", god.title(), of_power(command))
            }
            Self::Credited {
                god,
                verdict,
                percent,
                ..
            } => {
                let how = match verdict {
                    Verdict::Thanks => "thanked",
                    Verdict::Blame => "blamed",
                };
                format!(
                    "{percent} in a hundred villagers {how} {} for it",
                    god.title()
                )
            }
            Self::Gave {
                god,
                prayed,
                thanked,
                offered,
                kg,
            } => {
                let food = if kg > 0 {
                    format!(" and {kg} kg of food")
                } else {
                    String::new()
                };
                format!(
                    "since the last count people gave {} {} favour{food}",
                    god.title(),
                    u32::from(prayed) + u32::from(thanked) + u32::from(offered)
                )
            }
            Self::Fever { ill, died } => format!(
                "a fever went round; {} fell ill and {} died",
                people(ill.into()),
                people(died.into())
            ),
            Self::ShrineBegun { god, .. } => {
                format!("the village began a shrine to {}", god.title())
            }
            Self::ShrineFinished { god, .. } => format!("a shrine to {} was finished", god.title()),
            Self::ShrineWorn { god, .. } => {
                format!("the shrine to {} fell into disrepair", god.title())
            }
            Self::ShrineRuined { god, .. } => format!("the shrine to {} fell to ruin", god.title()),
            Self::Forgotten { god } => format!("nobody believed in {} any more", god.title()),
        }
    }

    #[cfg(test)]
    pub(crate) fn one_of_each() -> Vec<Self> {
        use crate::commands::Mark;
        let (work, nth, source) = (WorkKind::Mill, 0, FoodSource::Fish);
        let (residents, homes, heads, kg) = (180, 1, 3, 1200);
        let (reason, first) = (ArriveReason::Work, 0);
        let far = Cited {
            home: SettlementId(4),
            nth: 0,
        };
        let mut all = vec![
            Self::Land,
            Self::TakenOver { residents, homes },
            Self::Looked { residents, homes },
            Self::Weather {
                regime: Regime::Wet,
            },
            Self::Harvest {
                kg,
                lost_kg: 0,
                permille: 500,
            },
            Self::Won {
                source,
                kg,
                permille: 500,
            },
            Self::Scarce {
                source,
                permille: 100,
            },
            Self::Recovered {
                source,
                permille: 500,
            },
            Self::Traders { kg, pence: 250 },
            Self::StoreLow { days: 20 },
            Self::StoreEmpty,
            Self::StoreFilled { days: 200 },
            Self::PriceRose { from: 100, to: 120 },
            Self::PriceFell { from: 100, to: 80 },
            Self::Kept {
                eaten: kg,
                spoiled: 1,
                sold: 0,
            },
            Self::Born { heads: 1 },
            Self::Wed { couples: 2 },
            Self::Died { heads },
            Self::Starved { heads: 1 },
            Self::Left {
                heads,
                reason: LeaveReason::Hunger,
            },
            Self::Came {
                heads,
                back: 0,
                reason,
                first,
            },
            Self::Came {
                heads,
                back: heads,
                reason,
                first,
            },
            Self::TakenIn { heads },
            Self::Idea { work },
            Self::Begun {
                work,
                nth,
                pence: 5,
            },
            Self::Finished { work, nth },
            Self::Worn { work, nth },
            Self::Mended { work, nth },
            Self::Ruined { work, nth },
            Self::HouseBurned,
            Self::StoreBurned { kg: 0 },
            Self::NoPlotLeft { homes },
            Self::Founders {
                village: SettlementId(4),
                heads,
                why: Why::NoPlot,
            },
            Self::WedAway { heads },
            Self::WedHere { heads: 1, first },
            Self::WentTo {
                village: SettlementId(4),
                called_by: Some(far),
                heads: 3,
                draw: Draw::Work,
                here: 180,
                there: 240,
            },
            Self::CameFrom {
                sent: far,
                heads: 3,
                first,
                draw: Draw::Kin,
            },
            Self::CameBack { heads: 3 },
            Self::ShopOpened {
                good: Good::Glass,
                buyers: 12,
                called_by: Some(far),
            },
            Self::ShopClosed {
                good: Good::Pots,
                lost: Some(far),
            },
            Self::GoodsSold {
                pence: 12_300,
                called_by: far,
            },
            Self::GoodsBought {
                pence: 12_300,
                made_by: far,
            },
            Self::LoadsSent {
                called_by: far,
                kg,
                ask: 120,
            },
            Self::LoadsCame {
                sent: far,
                kg,
                ask: 120,
            },
            Self::Bridge { pence: 250 },
            Self::Over { heads: 0 },
            Self::Over { heads },
            Self::Fever { ill: 9, died: 1 },
            Self::SilverDug {
                pence: 250,
                left: 80,
            },
            Self::TookToTheLand {
                heads: heads.into(),
            },
            Self::StateFell {
                had: 9,
                left: 3,
                first: far,
            },
            Self::DuesCame {
                payers: 9,
                kg,
                pence: 250,
                most: far,
            },
        ];
        for what in What::ALL {
            all.push(Self::Knelt { what, deed: far });
            all.push(Self::BrokeAway { what, deed: far });
        }
        for due in [Due::Head, Due::Tithe, Due::Rent] {
            let (to, pence) = (far.home, 250);
            all.push(Self::DuesPaid { to, due, kg, pence });
            all.push(Self::DuesMissed { to, due, kg, pence });
        }
        let person = crate::ids::PersonId(1);
        let powers = [
            Command::Heal { person },
            Command::Strike { at: Mark::Home(1) },
            Command::Inspire { person, work },
            Command::GiftGrain { tons: 2 },
        ];
        let (built_of, percent, right) = (Feeling::Fear, 40, false);
        for god in God::ALL {
            all.extend(powers.map(|command| Self::Deed { god, command }));
            for verdict in [Verdict::Thanks, Verdict::Blame] {
                all.push(Self::Credited {
                    god,
                    verdict,
                    right,
                    percent,
                });
            }
            for kg in [0, 7] {
                all.push(Self::Gave {
                    god,
                    prayed: 9,
                    thanked: 0,
                    offered: 3,
                    kg,
                });
            }
            all.extend([
                Self::ShrineBegun { nth, god, built_of },
                Self::ShrineFinished { nth, god, built_of },
                Self::ShrineWorn { nth, god, built_of },
                Self::ShrineRuined { nth, god, built_of },
                Self::Forgotten { god },
            ]);
        }
        let lived = [
            Lived::Learnt(Lesson::Glut),
            Lived::Drought,
            Lived::Cold,
            Lived::ChildDied,
            Lived::FeverKilled,
            Lived::WentShort,
            Lived::AllSown,
            Lived::TradersCame,
        ];
        all.extend(lived.map(|what| Self::Lived { what }));
        all
    }
}

/// Of whom and of which house is not recorded.
fn of_power(command: Command) -> String {
    match command {
        Command::Heal { .. } => "somebody was healed".into(),
        Command::Strike { .. } => "lightning out of a clear sky".into(),
        Command::Inspire { work, .. } => format!("somebody dreamt of a {}", work.title()),
        other => other.to_string(),
    }
}

fn were(n: u16, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub(super) const MAX_CAUSES: usize = 3;
const NONE: EventId = EventId(u32::MAX);
/// Room is made for at least so many entries at a time, and for an eighth of a long
/// history, so that a thousand of them do not hold twice what they need. All grow by
/// the same steps: what one leaves behind when it moves is just what a younger one
/// needs next.
const ROOM: usize = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    /// Days since the founding, at whose end it was told.
    pub day: i32,
    causes: [EventId; MAX_CAUSES],
    pub told: Told,
}

impl Entry {
    /// Most important first.
    pub fn causes(&self) -> impl Iterator<Item = EventId> + '_ {
        self.causes.iter().copied().filter(|c| *c != NONE)
    }

    pub fn tick(&self) -> Tick {
        Tick::from(self.day) * DAY
    }
}

/// Entries are numbered in order, so a cause is always older than what it caused.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Log(Vec<Entry>);

impl Log {
    pub fn entries(&self) -> &[Entry] {
        &self.0
    }

    pub fn get(&self, id: EventId) -> Option<&Entry> {
        self.0.get(id.index())
    }

    /// Only the first causes are kept; the same one counts once.
    pub(super) fn push(&mut self, now: Tick, told: Told, because: &[EventId]) -> EventId {
        let id = EventId(self.0.len() as u32);
        let mut causes = [NONE; MAX_CAUSES];
        let mut kept = 0;
        for cause in because {
            assert!(
                *cause < id,
                "{told:?} caused by {cause}, which has not happened"
            );
            if kept < MAX_CAUSES && !causes.contains(cause) {
                causes[kept] = *cause;
                kept += 1;
            }
        }
        assert!(
            kept > 0 || told.is_root() || told.elsewhere().is_some(),
            "{told:?} has no cause"
        );
        if self.0.len() == self.0.capacity() {
            let eighth = self.0.len().next_power_of_two() / 8;
            self.0.reserve_exact(eighth.max(ROOM));
        }
        self.0.push(Entry {
            day: (now / DAY) as i32,
            causes,
            told,
        });
        id
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last kind there was before the villages of a planet moved and dealt in goods.
    /// If its number changes, so does the hash of every village that is counted.
    #[test]
    fn a_new_kind_of_entry_changes_no_older_one() {
        let last = Told::Forgotten { god: God::You };
        let bytes = postcard::to_stdvec(&last).expect("an entry serialises");
        assert_eq!(bytes[0], 48);
        let last = Told::GoodsBought {
            pence: 0,
            made_by: Cited {
                home: SettlementId(0),
                nth: 0,
            },
        };
        let bytes = postcard::to_stdvec(&last).expect("an entry serialises");
        assert_eq!(bytes[0], 55);
    }
}
