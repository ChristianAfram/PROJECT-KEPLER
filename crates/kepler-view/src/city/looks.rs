//! What houses are made of, by land and era. Colours are as a photograph shows
//! them; which house has which is a dice throw on its number.

use bevy::prelude::*;
use kepler_sim::Homeland;
use kepler_sim::growth::Era;

use super::lots;
use super::paving::{Floor, Lay};
use super::pieces::{Cover, Shape, Skin};

/// A colour as pictures give it, in linear light.
pub fn paint([r, g, b]: [f32; 3]) -> Vec3 {
    let c = Color::srgb(r, g, b).to_linear();
    Vec3::new(c.red, c.green, c.blue)
}

pub struct Look {
    pub skin: Skin,
    pub cover: Cover,
    pub shape: Shape,
    pub roof: Vec3,
    pub paint: Vec3,
    /// Height of a floor, and how steep the roof is.
    pub floor_m: f32,
    pub pitch: f32,
}

type Paints = &'static [[f32; 3]];

const THATCH: Paints = &[[0.50, 0.44, 0.33], [0.46, 0.41, 0.32], [0.53, 0.47, 0.36]];
const SHINGLES: Paints = &[[0.40, 0.37, 0.33], [0.44, 0.39, 0.33], [0.36, 0.34, 0.31]];
const TILES: Paints = &[
    [0.50, 0.33, 0.25],
    [0.54, 0.36, 0.27],
    [0.46, 0.32, 0.25],
    [0.57, 0.40, 0.30],
    [0.45, 0.35, 0.29],
    [0.51, 0.36, 0.29],
];
const SLATES: Paints = &[
    [0.33, 0.34, 0.36],
    [0.38, 0.37, 0.38],
    [0.30, 0.31, 0.33],
    [0.41, 0.39, 0.38],
];
const FLATS: Paints = &[
    [0.52, 0.51, 0.49],
    [0.47, 0.47, 0.47],
    [0.57, 0.56, 0.53],
    [0.40, 0.40, 0.41],
];
const MUDS: Paints = &[
    [0.66, 0.57, 0.44],
    [0.70, 0.61, 0.48],
    [0.62, 0.53, 0.41],
    [0.72, 0.65, 0.54],
];
const LIMES: Paints = &[
    [0.80, 0.77, 0.70],
    [0.76, 0.70, 0.59],
    [0.73, 0.66, 0.55],
    [0.78, 0.73, 0.65],
    [0.70, 0.60, 0.48],
];
const RENDERS: Paints = &[
    [0.77, 0.72, 0.62],
    [0.72, 0.62, 0.48],
    [0.70, 0.67, 0.62],
    [0.67, 0.55, 0.45],
    [0.74, 0.70, 0.64],
];
const BRICKS: Paints = &[
    [0.52, 0.32, 0.25],
    [0.47, 0.29, 0.23],
    [0.56, 0.38, 0.29],
    [0.58, 0.47, 0.36],
];
const STONES: Paints = &[[0.58, 0.55, 0.48], [0.54, 0.50, 0.44], [0.62, 0.58, 0.50]];
const CONCRETES: Paints = &[
    [0.66, 0.65, 0.62],
    [0.72, 0.70, 0.66],
    [0.60, 0.59, 0.57],
    [0.70, 0.64, 0.56],
];
const GLASS: Paints = &[[0.42, 0.47, 0.50], [0.36, 0.40, 0.44], [0.48, 0.50, 0.50]];
const PLANKS: Paints = &[[0.42, 0.34, 0.26], [0.38, 0.32, 0.26], [0.46, 0.39, 0.31]];
const PAINTED: Paints = &[
    [0.48, 0.20, 0.16],
    [0.62, 0.50, 0.30],
    [0.70, 0.67, 0.60],
    [0.40, 0.45, 0.44],
];
const TURFS: Paints = &[[0.36, 0.39, 0.22], [0.40, 0.41, 0.25]];

/// From these floors on a house is more window than wall.
const GLASS_FLOORS: u8 = 14;

/// Skin and cover of a common house, and of the other kind there is.
fn common(land: Homeland, era: Era) -> [(Skin, Paints, Cover, Paints); 2] {
    use Homeland::{Desert, Snow, Valley, Woods};
    let mud = (Skin::Mud, MUDS, Cover::Mud, MUDS);
    let brick = (Skin::Brick, BRICKS, Cover::Tiles, TILES);
    let slate = (Skin::Brick, BRICKS, Cover::Slate, SLATES);
    let block = (Skin::Concrete, CONCRETES, Cover::Tar, FLATS);
    match (land, era) {
        (Desert, Era::Wood) => [mud, mud],
        (Desert, Era::Stone) => [mud, (Skin::Clay, LIMES, Cover::Mud, MUDS)],
        (Desert, Era::Brick) => [(Skin::Clay, LIMES, Cover::Mud, MUDS), mud],
        (Desert, Era::Rail) => {
            let lime = (Skin::Render, LIMES, Cover::Mud, MUDS);
            [lime, (Skin::Render, RENDERS, Cover::Tar, FLATS)]
        }
        (Valley, Era::Wood) => [
            (Skin::Timber, LIMES, Cover::Thatch, THATCH),
            (Skin::Clay, LIMES, Cover::Shingles, SHINGLES),
        ],
        (Valley, Era::Stone) => [
            (Skin::Timber, LIMES, Cover::Tiles, TILES),
            (Skin::Stone, STONES, Cover::Tiles, TILES),
        ],
        (Valley, Era::Brick) => [brick, (Skin::Render, RENDERS, Cover::Tiles, TILES)],
        (Woods, Era::Wood) => {
            let plank = (Skin::Planks, PLANKS, Cover::Shingles, SHINGLES);
            [plank, plank]
        }
        (Woods, Era::Stone) => [
            (Skin::Planks, PLANKS, Cover::Shingles, SHINGLES),
            (Skin::Timber, LIMES, Cover::Shingles, SHINGLES),
        ],
        (Snow, Era::Wood) => {
            let turf = (Skin::Rubble, STONES, Cover::Turf, TURFS);
            [turf, turf]
        }
        (Snow, Era::Stone) => [
            (Skin::Planks, PAINTED, Cover::Turf, TURFS),
            (Skin::Planks, PAINTED, Cover::Shingles, SHINGLES),
        ],
        (Woods | Snow, Era::Brick) => [(Skin::Planks, PAINTED, Cover::Slate, SLATES), brick],
        (_, Era::Rail) => [slate, (Skin::Render, RENDERS, Cover::Slate, SLATES)],
        (_, Era::Wires) => [block, (Skin::Render, RENDERS, Cover::Tar, FLATS)],
    }
}

/// How a house looks, by four throws of 0 to 1.
pub fn look(land: Homeland, era: Era, roof: lots::Roof, floors: u8, dice: [f32; 4]) -> Look {
    let pick = |of: Paints, at: f32| {
        let i = (at * of.len() as f32) as usize;
        paint(of[i.min(of.len() - 1)])
    };
    let [first, second] = common(land, era);
    let (mut skin, mut walls, mut cover, mut covers) = if dice[0] < 0.62 { first } else { second };
    let is_flat = roof == lots::Roof::Flat || matches!(cover, Cover::Mud);
    if era == Era::Wires && !is_flat {
        // Houses with a garden go on having a roof.
        (cover, covers) = if dice[1] < 0.6 {
            (Cover::Tiles, TILES)
        } else {
            (Cover::Slate, SLATES)
        };
        (skin, walls) = (Skin::Render, LIMES);
    } else if is_flat && !matches!(cover, Cover::Mud | Cover::Tar) {
        (cover, covers) = (Cover::Tar, FLATS);
    }
    if floors >= GLASS_FLOORS && dice[1] < 0.55 {
        (skin, walls) = (Skin::Glass, GLASS);
    }
    let shape = match roof {
        _ if is_flat => Shape::Flat,
        lots::Roof::Gable => Shape::Gable,
        lots::Roof::Hipped => Shape::Hipped,
        _ => Shape::Along,
    };
    let (floor_m, pitch) = match era {
        Era::Wood => (2.45, 1.10),
        Era::Stone => (2.75, 0.98),
        Era::Brick => (3.1, 0.78),
        Era::Rail => (3.2, 0.62),
        Era::Wires => (3.0, 0.60),
    };
    let shade = 0.84 + 0.32 * dice[3];
    Look {
        skin,
        cover,
        shape,
        roof: pick(covers, dice[2]) * shade,
        paint: pick(walls, dice[3]) * (0.88 + 0.24 * dice[2]),
        floor_m,
        pitch,
    }
}

/// Thatch in a town: after the first great fires it was forbidden, and a roof is
/// laid anew long before its house is.
pub fn without_thatch(look: Look, die: f32) -> Look {
    if look.cover != Cover::Thatch {
        return look;
    }
    let i = (die * TILES.len() as f32) as usize;
    Look {
        cover: Cover::Tiles,
        roof: paint(TILES[i.min(TILES.len() - 1)]) * 0.85,
        ..look
    }
}

/// What a street is made of while people build like this.
pub fn street(land: Homeland, era: Era) -> Lay {
    let earth = if land == Homeland::Desert {
        [0.67, 0.59, 0.46]
    } else {
        [0.41, 0.34, 0.255]
    };
    let (floor, tint) = match era {
        Era::Wood => (Floor::Earth, earth),
        Era::Stone => (Floor::Cobbles, [0.52, 0.48, 0.42]),
        Era::Brick => (Floor::Cobbles, [0.49, 0.47, 0.43]),
        Era::Rail => (Floor::Cobbles, [0.44, 0.43, 0.41]),
        Era::Wires => (Floor::Tar, [0.38, 0.38, 0.385]),
    };
    // Gas came with the rail, and wires light every corner.
    let lamps = match era {
        Era::Rail => 0.6,
        Era::Wires => 1.0,
        _ => 0.0,
    };
    Lay {
        floor,
        tint: paint(tint),
        // Pavements beside the carriageway came with the brick.
        share: if era == Era::Stone { 0.1 } else { 0.5 },
        lamps,
    }
}

/// The colour of a field in early summer, by its number.
pub fn field(land: Homeland, name: u64) -> Vec3 {
    const GREEN: [[f32; 3]; 9] = [
        [0.37, 0.42, 0.21],
        [0.43, 0.45, 0.25],
        [0.56, 0.51, 0.31],
        [0.62, 0.55, 0.36],
        [0.33, 0.39, 0.19],
        [0.47, 0.40, 0.28],
        [0.40, 0.44, 0.24],
        [0.52, 0.50, 0.29],
        [0.36, 0.40, 0.22],
    ];
    const DRY: [[f32; 3]; 9] = [
        [0.55, 0.47, 0.33],
        [0.50, 0.46, 0.30],
        [0.42, 0.44, 0.25],
        [0.60, 0.51, 0.37],
        [0.38, 0.42, 0.22],
        [0.57, 0.49, 0.36],
        [0.60, 0.52, 0.38],
        [0.62, 0.54, 0.40],
        [0.47, 0.45, 0.29],
    ];
    let of = if land == Homeland::Desert { DRY } else { GREEN };
    let mix = paint([0.42, 0.42, 0.27]);
    paint(of[(name % 9) as usize]).lerp(mix, 0.3) * (0.88 + 0.2 * ((name >> 8) % 16) as f32 / 16.0)
}
