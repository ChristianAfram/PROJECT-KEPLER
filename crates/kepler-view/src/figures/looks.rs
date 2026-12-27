//! Who somebody is to look at: face, skin, hair and what they put on.
//!
//! All of it follows from their number in the land they are from, their parents'
//! numbers, their age and what the sim says about their house and the weather.
//! Nothing is drawn by chance twice.

use bevy::prelude::*;
use kepler_sim::homeland::Homeland;

/// The figures every people has, in the order of `PEOPLES` in
/// `scripts/people.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Body {
    Man,
    Woman,
    Grandfather,
    Grandmother,
    Boy,
    Girl,
}
pub const BODIES: usize = 6;

impl Body {
    pub fn is_male(self) -> bool {
        matches!(self, Self::Man | Self::Grandfather | Self::Boy)
    }

    pub fn is_child(self) -> bool {
        matches!(self, Self::Boy | Self::Girl)
    }
}

/// What can be put on or left off, as `PIECES` in `scripts/people_body.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Piece {
    /// Covers trunk, arms and legs of every figure and is never left off.
    Always,
    Vest,
    Coat,
    Apron,
    Neckcloth,
    Shawl,
    Hat,
    SecondHat,
    Cap,
    Sleeves,
    CrownA,
    RimA,
    CrownB,
    RimB,
    BeardShort,
    BeardLong,
    Moustache,
    Cloak,
    Belt,
    TailA,
    TailB,
}

impl Piece {
    pub const fn bit(self) -> u32 {
        1 << self as u32
    }
}

/// What a face can differ in, in the order of `SHAPES` in
/// `scripts/people_body.py`; after them come what a face does, and the hands.
pub const TRAITS: usize = 20;
/// The trait that says how large the eyes are.
const EYES: usize = 11;
/// The last trait: how the years show.
const AGED: usize = 19;
/// Channels of what a face does.
pub const BLINK: usize = 20;
pub const SMILE: usize = 21;
pub const SPEAK: usize = 22;
pub const BROWS: usize = 23;
pub const SQUINT: usize = 24;
/// Left and right fist, and both open.
pub const GRIP: [usize; 2] = [25, 26];
pub const OPEN: usize = 27;
pub const CHANNELS: usize = 28;

/// Farthest a trait goes from the mean.
const FARTHEST: f32 = 0.95;

/// What somebody wears and how well they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dress {
    pub body: Body,
    /// Pieces worn, as [`Piece::bit`]s.
    pub worn: u32,
    pub coat: Color,
    pub lower: Color,
    pub hat: Color,
    pub second: Color,
    pub hair: Color,
    /// Undyed linen, new or washed a hundred times.
    pub linen: Color,
    /// How coat and skirt are woven: 0 plain, then stripes and checks.
    pub weave: [u8; 2],
    /// 0 new, 1 threadbare.
    pub worn_out: f32,
    /// 0 is well fed, 1 starving: colour leaves the skin.
    pub pale: f32,
    /// How much sun the face has had, 0..1.
    pub sun: f32,
    /// Darker or lighter than the skin of the page, about 1.
    pub tone: f32,
    /// Two pages of skin and the share of the second.
    pub skin: (u8, u8, f32),
    pub iris: Color,
    /// Shadow of a shaven beard, 0..1.
    pub stubble: f32,
    /// How dark the scalp is with roots; 0 is bald.
    pub roots: f32,
    pub face: [f32; TRAITS],
    pub age: f32,
    /// Their number, for all that is one's own beyond looks.
    pub who: u32,
}

/// A number in 0..1 that depends on nothing but its arguments.
pub fn chance(who: u32, salt: u64) -> f32 {
    let mut x = (u64::from(who) << 20) ^ salt.wrapping_mul(0xd6e8_feb8_6659_fd93);
    x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((x ^ (x >> 31)) >> 40) as f32 / (1u64 << 24) as f32
}

/// About normal: the sum of three, with a deviation of 1.
fn drawn(who: u32, salt: u64) -> f32 {
    let sum: f32 = (0..3).map(|i| chance(who, salt * 8 + i)).sum();
    (sum - 1.5) * 2.0
}

/// How much of a trait comes from each parent; the rest is one's own.
const FROM_PARENT: f32 = 0.62;

/// A trait of this person, from what each parent passes on. Of a parent who is
/// not known only that much is missing.
fn inherited(who: u32, parents: [Option<u32>; 2], salt: u64) -> f32 {
    let own = drawn(who, salt);
    let (mut sum, mut left) = (0.0, 1.0);
    for parent in parents.into_iter().flatten() {
        sum += FROM_PARENT * drawn(parent, salt);
        left -= FROM_PARENT * FROM_PARENT;
    }
    sum + own * f32::max(left, 0.1).sqrt()
}

/// The face of somebody of this age.
fn face(who: u32, parents: [Option<u32>; 2], body: Body, age: f32) -> [f32; TRAITS] {
    // Children's faces have not come out yet.
    let grown = ((age - 3.0) / 14.0).clamp(0.45, 1.0);
    let mut face: [f32; TRAITS] = std::array::from_fn(|i| {
        let spread = 0.56 * grown;
        (inherited(who, parents, 100 + i as u64) * spread).clamp(-FARTHEST, FARTHEST)
    });
    let years = match body {
        Body::Boy | Body::Girl => 0.0,
        // The old have it in their bodies already.
        Body::Grandfather | Body::Grandmother => (age - 70.0) / 30.0,
        Body::Man | Body::Woman => (age - 32.0) / 30.0,
    };
    // The model's own eyes are those of a doll.
    face[EYES] = (face[EYES] - 0.45).clamp(-FARTHEST, FARTHEST);
    face[AGED] = (years + 0.15 * drawn(who, 130)).clamp(-0.3, 0.9);
    face
}

/// Pages of skin: young, middle-aged and old men, then women.
fn skin(body: Body, age: f32, who: u32) -> (u8, u8, f32) {
    let first = if body.is_male() { 0 } else { 3 };
    // Work outdoors ages some sooner than others.
    let years = age + 5.0 * drawn(who, 131);
    if years < 45.0 {
        (first, first + 1, ((years - 24.0) / 21.0).clamp(0.0, 1.0))
    } else {
        (
            first + 1,
            first + 2,
            ((years - 45.0) / 23.0).clamp(0.0, 1.0),
        )
    }
}

/// What the sim knows that decides what somebody puts on.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Need {
    /// Degrees of the day and whether it rains.
    pub temperature_c: f32,
    pub rain: bool,
    /// 0 poor, 1 well off.
    pub wealth: f32,
    /// In the open all day.
    pub outdoors: bool,
    /// Work that spoils clothes.
    pub apron: bool,
}

impl Default for Need {
    fn default() -> Self {
        Self {
            temperature_c: 14.0,
            rain: false,
            wealth: 0.5,
            outdoors: true,
            apron: false,
        }
    }
}

/// What this person puts on.
pub fn wardrobe(land: Homeland, body: Body, who: u32, age: f32, need: &Need) -> u32 {
    let likes = |salt: u64, share: f32| chance(who, 200 + salt) < share;
    // Everybody feels the cold a little differently.
    let warmth = need.temperature_c + 3.0 * drawn(who, 201) - if age > 60.0 { 4.0 } else { 0.0 };
    let desert = land == Homeland::Desert;
    let (cold, cool, hot) = if desert {
        (warmth < 12.0, warmth < 19.0, warmth > 27.0)
    } else {
        (warmth < 6.0, warmth < 13.0, warmth > 21.0)
    };
    let mut worn = Piece::Always.bit();
    let mut put = |piece: Piece, on: bool| {
        if on {
            worn |= piece.bit();
        }
    };
    let man = body.is_male();
    let child = body.is_child();
    let coat = cold || (need.rain && likes(1, 0.7)) || (cool && likes(1, 0.45));
    let vest = !coat && !hot && likes(2, 0.55 + 0.3 * need.wealth);
    let shawl = !man && !coat && ((cool && likes(3, 0.8)) || (!hot && likes(3, 0.3)))
        || desert && !coat && likes(3, 0.3)
        || !man && cold && likes(3, 0.4);
    put(Piece::Coat, coat);
    put(Piece::Vest, vest);
    put(Piece::Shawl, shawl);
    put(
        Piece::Apron,
        need.apron || (!man && !child && likes(4, 0.55)),
    );
    put(
        Piece::Neckcloth,
        !shawl && (cold || (!hot && likes(5, 0.5)) || (desert && likes(5, 0.6))),
    );

    // One thing on the head at most, and hair where it shows.
    let sunny = need.outdoors && warmth > 15.0 && !need.rain;
    let covered = match land {
        // Heads are covered against sun and sand, but the children's.
        Homeland::Desert => {
            if child {
                likes(6, 0.35).then_some(Piece::Cap)
            } else {
                Some(if likes(7, 0.8) == man {
                    Piece::Hat
                } else {
                    Piece::Cap
                })
            }
        }
        Homeland::Valley if man => {
            if sunny && likes(8, 0.55) && !child {
                Some(Piece::SecondHat)
            } else if cold || need.rain || likes(6, if child { 0.3 } else { 0.62 }) {
                Some(if likes(7, 0.62) && !child {
                    Piece::Hat
                } else {
                    Piece::Cap
                })
            } else {
                None
            }
        }
        Homeland::Valley => {
            if sunny && likes(8, 0.4) && !child {
                Some(Piece::SecondHat)
            } else {
                (cold || likes(6, if child { 0.25 } else { 0.68 })).then_some(Piece::Cap)
            }
        }
        Homeland::Woods if man => {
            if cold {
                Some(Piece::SecondHat)
            } else {
                likes(6, 0.55).then_some(if likes(7, 0.6) {
                    Piece::Hat
                } else {
                    Piece::Cap
                })
            }
        }
        Homeland::Woods => {
            if cold && child {
                Some(Piece::Hat)
            } else {
                (cold || likes(6, if child { 0.3 } else { 0.62 })).then_some(Piece::Cap)
            }
        }
        Homeland::Snow => {
            if cold || likes(6, 0.5) {
                Some(if cold && likes(7, 0.8) || likes(7, 0.45) {
                    Piece::Hat
                } else {
                    Piece::Cap
                })
            } else {
                None
            }
        }
    };
    if let Some(piece) = covered {
        put(piece, true);
    }
    let second = likes(9, 0.42);
    let (crown, rim, tail) = if second {
        (Piece::CrownB, Piece::RimB, Piece::TailB)
    } else {
        (Piece::CrownA, Piece::RimA, Piece::TailA)
    };
    // A hood hides all of the hair, a turban all but the nape.
    let hood = covered == Some(Piece::Cap) && !man && land != Homeland::Valley
        || covered == Some(Piece::Hat) && !man && desert;
    put(crown, covered.is_none());
    put(rim, !hood && !(desert && covered == Some(Piece::Hat)));
    put(
        tail,
        !hood && (covered != Some(Piece::Cap) || land != Homeland::Valley),
    );
    if hood {
        worn &= !tail.bit();
    }
    if man && age >= 19.0 {
        let full = ((age - 19.0) / 14.0).clamp(0.0, 1.0);
        let beards = if desert || land == Homeland::Woods {
            0.75
        } else {
            0.5
        };
        if chance(who, 220) < beards * full {
            let long = age > 38.0 && chance(who, 221) < 0.45;
            worn |= if long {
                Piece::BeardLong
            } else {
                Piece::BeardShort
            }
            .bit();
        } else if chance(who, 222) < 0.35 * full {
            worn |= Piece::Moustache.bit();
        }
    }
    worn
}

type Dyes = &'static [[f32; 3]];

struct Colours {
    coats: Dyes,
    lowers: Dyes,
    hats: Dyes,
    seconds: Dyes,
    hairs: Dyes,
    irises: Dyes,
}

const BROWN: Dyes = &[[0.17, 0.09, 0.05], [0.24, 0.13, 0.07], [0.12, 0.07, 0.04]];
const MIXED: Dyes = &[
    [0.25, 0.35, 0.44],
    [0.33, 0.42, 0.47],
    [0.32, 0.36, 0.24],
    [0.36, 0.24, 0.13],
    [0.24, 0.14, 0.08],
    [0.38, 0.40, 0.38],
];

/// What a people can dye, how their hair grows and their eyes are.
fn colours(land: Homeland) -> Colours {
    match land {
        // Walnut, madder, woad, weld, and the grey and brown of undyed wool.
        Homeland::Valley => Colours {
            coats: &[
                [0.36, 0.27, 0.19],
                [0.27, 0.23, 0.20],
                [0.44, 0.38, 0.30],
                [0.40, 0.20, 0.15],
                [0.21, 0.27, 0.33],
                [0.34, 0.33, 0.20],
                [0.45, 0.43, 0.39],
                [0.21, 0.19, 0.18],
                [0.46, 0.33, 0.15],
            ],
            lowers: &[
                [0.29, 0.25, 0.21],
                [0.23, 0.29, 0.36],
                [0.42, 0.37, 0.30],
                [0.37, 0.19, 0.15],
                [0.33, 0.33, 0.31],
                [0.22, 0.20, 0.18],
                [0.30, 0.32, 0.22],
            ],
            hats: &[
                [0.25, 0.20, 0.16],
                [0.17, 0.15, 0.14],
                [0.38, 0.32, 0.25],
                [0.45, 0.19, 0.14],
                [0.24, 0.30, 0.37],
                [0.50, 0.40, 0.20],
                [0.40, 0.38, 0.35],
            ],
            seconds: &[
                [0.40, 0.33, 0.24],
                [0.23, 0.27, 0.31],
                [0.33, 0.24, 0.18],
                [0.42, 0.41, 0.38],
                [0.30, 0.31, 0.22],
                [0.39, 0.22, 0.17],
            ],
            hairs: &[
                [0.17, 0.12, 0.09],
                [0.28, 0.20, 0.13],
                [0.40, 0.29, 0.18],
                [0.52, 0.41, 0.26],
                [0.36, 0.19, 0.10],
                [0.10, 0.08, 0.07],
            ],
            irises: MIXED,
        },
        // Bleached and sand-coloured robes, some in indigo or ochre.
        Homeland::Desert => Colours {
            coats: &[
                [0.68, 0.64, 0.56],
                [0.60, 0.53, 0.43],
                [0.17, 0.22, 0.36],
                [0.52, 0.42, 0.29],
                [0.64, 0.60, 0.53],
                [0.23, 0.29, 0.40],
                [0.47, 0.31, 0.20],
            ],
            lowers: &[
                [0.35, 0.24, 0.18],
                [0.20, 0.24, 0.34],
                [0.48, 0.36, 0.22],
                [0.28, 0.23, 0.20],
                [0.55, 0.49, 0.40],
            ],
            hats: &[
                [0.70, 0.67, 0.60],
                [0.13, 0.17, 0.32],
                [0.56, 0.37, 0.17],
                [0.62, 0.56, 0.46],
                [0.42, 0.17, 0.13],
                [0.20, 0.27, 0.42],
            ],
            seconds: &[
                [0.45, 0.17, 0.12],
                [0.55, 0.38, 0.15],
                [0.16, 0.20, 0.33],
                [0.36, 0.28, 0.20],
                [0.28, 0.31, 0.22],
            ],
            hairs: &[[0.09, 0.07, 0.06], [0.12, 0.09, 0.07], [0.16, 0.11, 0.08]],
            irises: BROWN,
        },
        // Dark wool over white linen, with bands of madder red.
        Homeland::Woods => Colours {
            coats: &[
                [0.18, 0.22, 0.17],
                [0.22, 0.18, 0.15],
                [0.17, 0.20, 0.27],
                [0.38, 0.15, 0.12],
                [0.28, 0.25, 0.20],
                [0.34, 0.32, 0.27],
            ],
            lowers: &[
                [0.26, 0.22, 0.18],
                [0.33, 0.31, 0.27],
                [0.20, 0.23, 0.20],
                [0.24, 0.20, 0.18],
                [0.20, 0.23, 0.30],
            ],
            hats: &[
                [0.52, 0.12, 0.10],
                [0.46, 0.15, 0.10],
                [0.56, 0.17, 0.11],
                [0.58, 0.47, 0.22],
                [0.42, 0.11, 0.12],
                [0.24, 0.32, 0.24],
            ],
            seconds: &[
                [0.62, 0.58, 0.50],
                [0.45, 0.38, 0.29],
                [0.32, 0.25, 0.19],
                [0.52, 0.47, 0.40],
            ],
            hairs: &[
                [0.40, 0.29, 0.18],
                [0.55, 0.45, 0.30],
                [0.62, 0.53, 0.37],
                [0.30, 0.21, 0.14],
                [0.44, 0.23, 0.12],
            ],
            irises: MIXED,
        },
        // Heavy blue and brown wool, with bands of red and yellow.
        Homeland::Snow => Colours {
            coats: &[
                [0.13, 0.19, 0.34],
                [0.16, 0.22, 0.36],
                [0.24, 0.20, 0.17],
                [0.11, 0.15, 0.26],
                [0.33, 0.30, 0.26],
                [0.38, 0.14, 0.12],
            ],
            lowers: &[
                [0.22, 0.19, 0.17],
                [0.14, 0.17, 0.26],
                [0.36, 0.33, 0.29],
                [0.36, 0.15, 0.12],
                [0.26, 0.27, 0.27],
            ],
            hats: &[
                [0.60, 0.12, 0.09],
                [0.65, 0.45, 0.12],
                [0.55, 0.13, 0.10],
                [0.62, 0.36, 0.11],
                [0.60, 0.56, 0.48],
            ],
            seconds: &[
                [0.45, 0.38, 0.30],
                [0.28, 0.21, 0.16],
                [0.58, 0.53, 0.45],
                [0.36, 0.28, 0.21],
            ],
            hairs: &[
                [0.12, 0.09, 0.07],
                [0.20, 0.14, 0.10],
                [0.34, 0.25, 0.16],
                [0.50, 0.40, 0.27],
            ],
            irises: MIXED,
        },
    }
}

/// Hair turns grey from about here.
const MIDDLE_AGED: f32 = 45.0;

/// One of these colours, a little off, as no two vats of dye come out alike.
fn dyed(who: u32, colours: Dyes, salt: u64) -> Color {
    let at = (chance(who, salt) * colours.len() as f32) as usize;
    let [r, g, b] = colours[at.min(colours.len() - 1)];
    let vat = 0.82 + 0.36 * chance(who, salt + 1);
    let warm = 1.0 + 0.06 * (chance(who, salt + 2) - 0.5);
    Color::srgb(r * vat * warm, g * vat, b * vat / warm)
}

impl Dress {
    /// The same person always looks the same.
    pub fn of(
        land: Homeland,
        body: Body,
        who: u32,
        parents: [Option<u32>; 2],
        age: f32,
        need: &Need,
    ) -> Self {
        let c = colours(land);
        // Hair and eyes run in the family: often a parent's very colour.
        let from = |salt: u64| {
            let [mother, father] = parents;
            match chance(who, salt) {
                x if x < 0.4 => mother,
                x if x < 0.8 => father,
                _ => None,
            }
            .unwrap_or(who)
        };
        let grey = ((age - MIDDLE_AGED) / 25.0 + chance(who, 26) * 0.4 - 0.2).clamp(0.0, 1.0);
        let fair = if body.is_child() { 0.12 } else { 0.0 };
        let hair = dyed(from(27), c.hairs, 24)
            .mix(&Color::srgb(0.62, 0.50, 0.33), fair)
            .mix(&Color::srgb(0.64, 0.63, 0.61), grey);
        let weave = |salt: u64| {
            let one = chance(who, salt);
            // Plain cloth is the commonest.
            if one < 0.62 {
                0
            } else {
                1 + ((one - 0.62) / 0.38 * 3.99) as u8
            }
        };
        let washed = 0.60 + 0.16 * chance(who, 34) + 0.05 * need.wealth;
        let sun = if need.outdoors { 0.55 } else { 0.25 } + 0.35 * chance(who, 35);
        let worn = wardrobe(land, body, who, age, need);
        let shaven = body == Body::Man || body == Body::Grandfather;
        Self {
            body,
            worn,
            coat: dyed(who, c.coats, 20),
            lower: dyed(who, c.lowers, 40),
            hat: dyed(who, c.hats, 44),
            second: dyed(who, c.seconds, 48),
            hair,
            linen: Color::srgb(washed, washed * 0.965, washed * (0.86 + 0.05 * need.wealth)),
            weave: [weave(52), weave(53)],
            worn_out: (0.75 - 0.6 * need.wealth + 0.3 * chance(who, 54)).clamp(0.0, 1.0),
            pale: 0.0,
            sun,
            tone: 1.0 + 0.09 * inherited(who, parents, 60).clamp(-1.6, 1.6),
            skin: skin(body, age, who),
            iris: dyed(from(28), c.irises, 56),
            stubble: if worn & (Piece::BeardShort.bit() | Piece::BeardLong.bit()) != 0 {
                1.0
            } else if shaven {
                0.25 + 0.65 * chance(who, 57)
            } else {
                0.0
            },
            roots: if body == Body::Grandfather && worn & Piece::RimA.bit() != 0 {
                0.1
            } else {
                0.9
            },
            face: face(who, parents, body, age),
            age,
            who,
        }
    }

    pub fn wears(&self, piece: Piece) -> bool {
        self.worn & piece.bit() != 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EVERY: [Body; BODIES] = [
        Body::Man,
        Body::Woman,
        Body::Grandfather,
        Body::Grandmother,
        Body::Boy,
        Body::Girl,
    ];

    fn aged(body: Body) -> f32 {
        match body {
            Body::Boy | Body::Girl => 9.0,
            Body::Grandfather | Body::Grandmother => 71.0,
            _ => 33.0,
        }
    }

    #[test]
    fn everybody_is_dressed_in_every_land_at_every_age_in_every_weather() {
        for land in Homeland::ALL {
            for body in EVERY {
                for who in 0..200 {
                    for temperature_c in [-20.0, 2.0, 10.0, 18.0, 38.0] {
                        for rain in [false, true] {
                            let need = Need {
                                temperature_c,
                                rain,
                                ..default()
                            };
                            let worn = wardrobe(land, body, who, aged(body), &need);
                            assert_ne!(worn & Piece::Always.bit(), 0);
                            let heads = [Piece::Hat, Piece::SecondHat, Piece::Cap];
                            let on = heads.iter().filter(|h| worn & h.bit() != 0).count();
                            assert!(on <= 1, "{on} things on one head");
                            let crown = Piece::CrownA.bit() | Piece::CrownB.bit();
                            assert_eq!(on == 0, worn & crown != 0, "no hair through hats");
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn cold_brings_coats_out_and_heat_puts_them_away() {
        for land in Homeland::ALL {
            let coats = |temperature_c| {
                let need = Need {
                    temperature_c,
                    ..default()
                };
                (0..200)
                    .filter(|who| {
                        wardrobe(land, Body::Man, *who, 30.0, &need) & Piece::Coat.bit() != 0
                    })
                    .count()
            };
            assert!(coats(-10.0) > 190, "{land}");
            assert_eq!(coats(35.0), 0, "{land}");
        }
    }

    fn apart(a: &Dress, b: &Dress) -> f32 {
        let far = a.face.iter().zip(b.face).map(|(a, b)| (a - b).powi(2));
        far.sum::<f32>().sqrt()
    }

    #[test]
    fn children_take_after_their_parents_and_nobody_after_a_stranger() {
        let need = Need::default();
        let of = |who, parents| Dress::of(Homeland::Valley, Body::Man, who, parents, 30.0, &need);
        let (mut kin, mut strangers) = (0.0, 0.0);
        for n in 0..200 {
            let (mother, father, child) = (n * 3, n * 3 + 1, n * 3 + 2);
            let child = of(child, [Some(mother), Some(father)]);
            kin += apart(&child, &of(father, [None; 2]));
            strangers += apart(&child, &of(father + 1000, [None; 2]));
        }
        assert!(kin < 0.8 * strangers, "{kin} {strangers}");
        let (a, b) = (of(5, [Some(1), Some(2)]), of(5, [Some(1), Some(2)]));
        assert_eq!(a, b);
    }

    #[test]
    fn no_two_neighbours_look_the_same() {
        let need = Need::default();
        for land in Homeland::ALL {
            for body in EVERY {
                let all: Vec<_> = (0..60)
                    .map(|who| Dress::of(land, body, who, [None; 2], aged(body), &need))
                    .collect();
                for (i, a) in all.iter().enumerate() {
                    for b in &all[..i] {
                        assert!(apart(a, b) > 0.5, "{land} {body:?}: one face twice");
                        let far = |a: Color, b: Color| {
                            (a.to_srgba().to_vec3() - b.to_srgba().to_vec3()).length()
                        };
                        let cloth = far(a.coat, b.coat) + far(a.lower, b.lower) + far(a.hat, b.hat);
                        let others = (a.worn ^ b.worn).count_ones();
                        assert!(
                            cloth > 0.02 || others > 0,
                            "{land} {body:?}: one coat twice"
                        );
                    }
                }
            }
        }
    }
}
