//! What each homeland's ground, plants, water and air are made of: one table,
//! one row per land. Code asks the row and does not ask which land it is in.
//!
//! The valley's row holds the numbers the viewer was made with; changing it
//! changes the valley's picture.

use bevy::prelude::*;
use bevy::render::render_resource::ShaderType;
use kepler_sim::Homeland;

/// Kinds of ground, in the order of `scans/land.wesl`: open ground, the floor
/// of woods (the gravel plain where nothing grows), ploughland, paths, rock,
/// shore, paving, snow, and a land's extra cover (dune sand, moss, scree).
pub const KINDS: usize = 9;
/// Layers from here on are of the land's own set, counted from it.
const OWN: f32 = 100.0;

/// One kind of ground: its scan and the two tones it varies between.
#[derive(Clone, Copy, Debug)]
pub struct Cover {
    layer: f32,
    /// Metres per repeat.
    metres: f32,
    /// How strongly the scan's relief shows.
    relief: f32,
    /// How much of the scan's own colour differences stay.
    keep: f32,
    /// The scan's mean colour, linear, as `scripts/textures.py` prints it.
    mean: [f32; 3],
    tones: [[f32; 3]; 2],
}

const fn cover(
    layer: f32,
    [metres, relief, keep]: [f32; 3],
    mean: [f32; 3],
    tones: [[f32; 3]; 2],
) -> Cover {
    Cover {
        layer,
        metres,
        relief,
        keep,
        mean,
        tones,
    }
}

/// The ground table as `land.wesl` reads it.
#[derive(Clone, Copy, Debug, PartialEq, ShaderType)]
pub struct Ground {
    /// Layer, metres per repeat, relief, colour kept.
    scan: [Vec4; KINDS],
    mean: [Vec4; KINDS],
    first: [Vec4; KINDS],
    second: [Vec4; KINDS],
    /// Flattened growth beside what is walked on.
    verge: Vec4,
    /// Which land, and how much of its far woods is spruce.
    land: Vec4,
}

/// Water's edge and water, as `river.wesl` and `river.rs` want them.
#[derive(Clone, Copy, Debug)]
pub struct Shore {
    pub earth: [f32; 3],
    pub gravel: [f32; 3],
    pub lip: [f32; 3],
    /// Clear water, sRGB.
    pub deep: [f32; 3],
}

/// How fields look, see `fields.wesl`.
#[derive(Clone, Copy, Debug)]
pub struct Plot {
    pub soil_wet: [f32; 3],
    pub soil_dry: [f32; 3],
    /// Two tones of the margin and what drought turns it to.
    pub margin: [[f32; 3]; 3],
    /// Little earth banks cut the strips into basins for the water.
    pub basins: bool,
}

/// What grows near the camera, see `terrain/grass.rs`.
#[derive(Clone, Copy, Debug)]
pub struct Flora {
    /// Factors on how much of the meadow is planted, how tall it stands and how
    /// many of the flowers are out.
    pub meadow: f32,
    pub vigour: f32,
    pub bloom: f32,
    /// Share of spots on open ground with a low shrub: thorn, bilberry, heather.
    pub shrubs: f32,
    pub shrub_colour: [f32; 3],
    /// Share of spots on open ground with a fern.
    pub ferns: f32,
}

#[derive(Clone, Copy, Debug)]
pub struct Air {
    /// Factor on the haze, and the height over which it thins, metres.
    pub haze: f32,
    pub haze_height: f32,
    /// Factor on the colour of the horizon.
    pub horizon: [f32; 3],
    /// Dust or cold over the sky itself, 0..=1.
    pub veil: f32,
    pub mist: f32,
}

#[derive(Debug)]
pub struct Biome {
    /// The land's own few scans, `textures/<name>_*.ktx2`.
    pub own: Option<&'static str>,
    cover: [Cover; KINDS],
    verge: [f32; 3],
    fir: f32,
    id: f32,
    /// The months, first and last, in which no snow lies; `None`: it never
    /// snows here, on the ground or out of the sky.
    pub snowless: Option<(u8, u8)>,
    /// The green of each month, a multiplier on the meadow, January first.
    pub tints: [[f32; 3]; 12],
    /// Where the river and not the rain waters the fields: the levels in
    /// millimetres at which the ground counts as parched and as moist.
    pub dry_by_river: Option<(f32, f32)>,
    pub shore: Shore,
    pub plot: Plot,
    pub flora: Flora,
    pub air: Air,
}

impl Biome {
    pub fn of(land: Homeland) -> &'static Self {
        match land {
            Homeland::Valley => &VALLEY,
            Homeland::Desert => &DESERT,
            Homeland::Woods => &WOODS,
            Homeland::Snow => &SNOW,
        }
    }

    /// The green of a month, 1 to 12.
    pub fn tint(&self, month: u8) -> Vec3 {
        Vec3::from(self.tints[usize::from(month.clamp(1, 12)) - 1])
    }

    pub fn ground(&self) -> Ground {
        let of = |f: &dyn Fn(&Cover) -> Vec4| std::array::from_fn(|k| f(&self.cover[k]));
        Ground {
            scan: of(&|c| Vec4::new(c.layer, c.metres, c.relief, c.keep)),
            mean: of(&|c| Vec3::from(c.mean).extend(0.0)),
            first: of(&|c| Vec3::from(c.tones[0]).extend(0.0)),
            second: of(&|c| Vec3::from(c.tones[1]).extend(0.0)),
            verge: Vec3::from(self.verge).extend(0.0),
            land: Vec4::new(self.id, self.fir, 0.0, 0.0),
        }
    }

    /// The two tones, linear, that a kind of ground varies between.
    pub fn tones(&self, kind: usize) -> [Vec3; 2] {
        self.cover[kind].tones.map(Vec3::from)
    }

    /// How much of the far woods is spruce.
    pub fn fir(&self) -> f32 {
        self.fir
    }

    /// The number the shaders know the land by.
    pub fn id(&self) -> f32 {
        self.id
    }
}

// ---- the valley ------------------------------------------------------------

const EARTH_MEAN: [f32; 3] = [0.099, 0.051, 0.022];

const MEADOW: Cover = cover(0.0, [2.4, 1.1, 0.35], [0.320, 0.236, 0.106], [[0.0; 3]; 2]);
const FLOOR: Cover = cover(
    3.0,
    [3.3, 1.3, 0.5],
    [0.292, 0.248, 0.120],
    [[0.060, 0.045, 0.022], [0.052, 0.072, 0.022]],
);
const SOIL: Cover = cover(4.0, [2.6, 1.4, 0.8], EARTH_MEAN, [[0.135, 0.082, 0.043]; 2]);
const PATH: Cover = cover(
    5.0,
    [3.2, 1.0, 0.7],
    [0.181, 0.144, 0.079],
    [[0.150, 0.105, 0.062], [0.265, 0.200, 0.120]],
);
const ROCK: Cover = cover(
    6.0,
    [8.0, 1.5, 0.35],
    [0.232, 0.146, 0.084],
    [[0.165, 0.148, 0.122], [0.245, 0.205, 0.150]],
);
const GRAVEL: Cover = cover(
    7.0,
    [2.6, 1.2, 0.8],
    [0.197, 0.156, 0.110],
    [[0.180, 0.150, 0.110]; 2],
);
const COBBLES: Cover = cover(
    9.0,
    [3.0, 1.2, 0.8],
    [0.302, 0.275, 0.231],
    [[0.220, 0.185, 0.135]; 2],
);
const SNOWED: Cover = cover(
    8.0,
    [4.0, 0.5, 0.3],
    [0.379, 0.379, 0.389],
    [[0.60, 0.63, 0.69]; 2],
);

/// How the valley's grass changes through the year.
const ENGLISH_YEAR: [[f32; 3]; 12] = [
    [1.15, 0.90, 1.20],
    [1.15, 0.90, 1.20],
    [1.15, 0.98, 1.05],
    [1.05, 1.10, 0.90],
    [0.92, 1.12, 0.92],
    [1.0, 1.04, 0.95],
    [1.14, 1.02, 0.95],
    [1.20, 1.00, 0.95],
    [1.22, 0.98, 0.90],
    [1.30, 0.93, 0.90],
    [1.28, 0.91, 1.05],
    [1.18, 0.89, 1.20],
];

static VALLEY: Biome = Biome {
    own: None,
    cover: [
        MEADOW, FLOOR, SOIL, PATH, ROCK, GRAVEL, COBBLES, SNOWED, FLOOR,
    ],
    verge: [0.175, 0.135, 0.065],
    fir: 0.0,
    id: 0.0,
    snowless: Some((4, 10)),
    tints: ENGLISH_YEAR,
    dry_by_river: None,
    shore: Shore {
        earth: [0.120, 0.088, 0.056],
        gravel: [0.200, 0.172, 0.132],
        lip: [0.050, 0.044, 0.022],
        deep: [0.17, 0.22, 0.18],
    },
    plot: Plot {
        soil_wet: [0.098, 0.066, 0.043],
        soil_dry: [0.225, 0.172, 0.115],
        margin: [
            [0.110, 0.140, 0.045],
            [0.250, 0.210, 0.090],
            [0.300, 0.225, 0.095],
        ],
        basins: false,
    },
    flora: Flora {
        meadow: 1.0,
        vigour: 1.0,
        bloom: 1.0,
        shrubs: 0.0,
        shrub_colour: [0.0; 3],
        ferns: 0.0,
    },
    air: Air {
        haze: 1.0,
        haze_height: 500.0,
        horizon: [1.0, 1.0, 1.0],
        veil: 0.0,
        mist: 1.0,
    },
};

/// A square that nobody paved: trodden earth.
const EARTH_SQUARE: Cover = cover(
    5.0,
    [3.0, 0.9, 0.7],
    [0.181, 0.144, 0.079],
    [[0.170, 0.125, 0.078]; 2],
);

// ---- the desert ------------------------------------------------------------

// Own layers: rippled sand, gravel, cracked mud, warm rock.
const DUNE: Cover = cover(
    OWN,
    [13.0, 2.4, 0.35],
    [0.284, 0.239, 0.196],
    [[0.47, 0.29, 0.135], [0.55, 0.36, 0.17]],
);

static DESERT: Biome = Biome {
    own: Some("ground_desert"),
    cover: [
        // Watered ground: thin grass on tan earth.
        cover(2.0, [2.6, 1.1, 0.4], [0.426, 0.305, 0.201], [[0.0; 3]; 2]),
        cover(
            OWN + 1.0,
            [3.4, 1.3, 0.75],
            [0.292, 0.161, 0.076],
            [[0.33, 0.205, 0.108], [0.45, 0.29, 0.148]],
        ),
        cover(4.0, [2.6, 1.4, 0.8], EARTH_MEAN, [[0.21, 0.12, 0.055]; 2]),
        cover(
            5.0,
            [3.2, 0.9, 0.4],
            [0.181, 0.144, 0.079],
            [[0.30, 0.195, 0.10], [0.43, 0.29, 0.155]],
        ),
        cover(
            OWN + 3.0,
            [9.0, 1.6, 0.6],
            [0.121, 0.061, 0.032],
            [[0.19, 0.072, 0.034], [0.42, 0.20, 0.080]],
        ),
        cover(
            OWN + 2.0,
            [3.0, 1.3, 0.8],
            [0.637, 0.404, 0.226],
            [[0.31, 0.21, 0.12]; 2],
        ),
        // No paving: the square is beaten earth.
        cover(
            5.0,
            [3.0, 0.8, 0.5],
            [0.181, 0.144, 0.079],
            [[0.33, 0.225, 0.125]; 2],
        ),
        SNOWED,
        DUNE,
    ],
    verge: [0.30, 0.20, 0.10],
    fir: 0.0,
    id: 1.0,
    snowless: None,
    tints: [
        [1.06, 1.0, 1.0],
        [1.0, 1.05, 0.95],
        [0.95, 1.10, 0.92],
        [0.97, 1.08, 0.92],
        [1.05, 1.03, 0.92],
        [1.12, 1.0, 0.92],
        [1.18, 1.0, 0.92],
        [1.18, 1.0, 0.92],
        [1.12, 1.0, 0.92],
        [1.06, 1.02, 0.95],
        [1.06, 1.0, 1.0],
        [1.08, 0.99, 1.02],
    ],
    dry_by_river: Some((300.0, 700.0)),
    shore: Shore {
        earth: [0.27, 0.17, 0.085],
        gravel: [0.37, 0.25, 0.135],
        lip: [0.070, 0.085, 0.024],
        deep: [0.24, 0.27, 0.17],
    },
    plot: Plot {
        soil_wet: [0.125, 0.070, 0.032],
        soil_dry: [0.33, 0.21, 0.105],
        margin: [[0.25, 0.16, 0.078], [0.36, 0.235, 0.12], [0.40, 0.27, 0.14]],
        basins: true,
    },
    flora: Flora {
        meadow: 0.3,
        vigour: 0.75,
        bloom: 0.15,
        // At the rim of the green only, see `site`.
        shrubs: 0.16,
        shrub_colour: [0.19, 0.145, 0.075],
        ferns: 0.0,
    },
    air: Air {
        haze: 1.5,
        haze_height: 900.0,
        horizon: [1.42, 1.17, 0.93],
        veil: 0.55,
        mist: 0.0,
    },
};

// ---- the woods -------------------------------------------------------------

// Own layers: moss, needle litter, the rough floor of a clearing.
static WOODS: Biome = Biome {
    own: Some("ground_woods"),
    cover: [
        cover(
            OWN + 2.0,
            [2.8, 1.2, 0.55],
            [0.139, 0.100, 0.036],
            [[0.0; 3]; 2],
        ),
        cover(
            OWN + 1.0,
            [2.6, 1.4, 0.75],
            [0.241, 0.128, 0.056],
            [[0.105, 0.058, 0.027], [0.062, 0.050, 0.022]],
        ),
        SOIL,
        PATH,
        ROCK,
        GRAVEL,
        EARTH_SQUARE,
        SNOWED,
        cover(
            OWN,
            [2.4, 1.5, 0.6],
            [0.297, 0.178, 0.057],
            [[0.043, 0.072, 0.012], [0.098, 0.120, 0.020]],
        ),
    ],
    verge: [0.12, 0.095, 0.045],
    fir: 0.3,
    id: 2.0,
    snowless: Some((4, 10)),
    tints: ENGLISH_YEAR,
    dry_by_river: None,
    shore: Shore {
        earth: [0.085, 0.062, 0.040],
        gravel: [0.160, 0.145, 0.115],
        lip: [0.038, 0.050, 0.016],
        deep: [0.17, 0.16, 0.11],
    },
    plot: Plot {
        soil_wet: [0.080, 0.052, 0.034],
        soil_dry: [0.190, 0.140, 0.090],
        margin: [
            [0.065, 0.095, 0.030],
            [0.180, 0.140, 0.060],
            [0.240, 0.180, 0.075],
        ],
        basins: false,
    },
    flora: Flora {
        meadow: 0.65,
        vigour: 0.95,
        bloom: 0.35,
        shrubs: 0.11,
        shrub_colour: [0.040, 0.075, 0.018],
        ferns: 0.07,
    },
    air: Air {
        haze: 1.15,
        haze_height: 400.0,
        horizon: [0.95, 0.99, 1.0],
        veil: 0.0,
        mist: 1.4,
    },
};

// ---- the fells -------------------------------------------------------------

// Own layers: heath, scree, lichened rock.
static SNOW: Biome = Biome {
    own: Some("ground_snow"),
    cover: [
        cover(OWN, [2.6, 1.3, 0.45], [0.297, 0.178, 0.057], [[0.0; 3]; 2]),
        FLOOR,
        SOIL,
        PATH,
        cover(
            OWN + 2.0,
            [5.0, 1.8, 0.65],
            [0.166, 0.158, 0.103],
            [[0.11, 0.108, 0.095], [0.23, 0.215, 0.18]],
        ),
        cover(
            7.0,
            [2.6, 1.2, 0.8],
            [0.197, 0.156, 0.110],
            [[0.165, 0.155, 0.135]; 2],
        ),
        EARTH_SQUARE,
        cover(
            8.0,
            [4.0, 0.6, 0.3],
            [0.379, 0.379, 0.389],
            [[0.66, 0.70, 0.79]; 2],
        ),
        cover(
            OWN + 1.0,
            [3.4, 1.6, 0.7],
            [0.191, 0.164, 0.119],
            [[0.155, 0.142, 0.120], [0.25, 0.225, 0.18]],
        ),
    ],
    verge: [0.15, 0.11, 0.065],
    fir: 0.0,
    id: 3.0,
    snowless: Some((6, 8)),
    tints: [
        [1.20, 0.90, 1.15],
        [1.20, 0.90, 1.15],
        [1.22, 0.90, 1.10],
        [1.25, 0.92, 1.0],
        [1.18, 0.98, 0.92],
        [0.98, 1.06, 0.92],
        [0.95, 1.06, 0.95],
        [1.10, 1.0, 0.92],
        [1.30, 0.92, 0.85],
        [1.35, 0.90, 0.90],
        [1.25, 0.90, 1.05],
        [1.20, 0.90, 1.15],
    ],
    dry_by_river: None,
    shore: Shore {
        earth: [0.095, 0.080, 0.060],
        gravel: [0.215, 0.205, 0.180],
        lip: [0.090, 0.068, 0.034],
        deep: [0.09, 0.17, 0.20],
    },
    plot: Plot {
        soil_wet: [0.075, 0.052, 0.038],
        soil_dry: [0.180, 0.135, 0.095],
        // Stones cleared to the edges, heath behind them.
        margin: [
            [0.135, 0.095, 0.055],
            [0.240, 0.225, 0.190],
            [0.260, 0.200, 0.100],
        ],
        basins: false,
    },
    flora: Flora {
        meadow: 0.65,
        vigour: 0.55,
        bloom: 0.3,
        shrubs: 0.13,
        shrub_colour: [0.105, 0.058, 0.045],
        ferns: 0.0,
    },
    air: Air {
        haze: 0.5,
        haze_height: 500.0,
        horizon: [0.88, 0.97, 1.10],
        veil: 0.12,
        mist: 0.6,
    },
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_land_with_scans_of_its_own_names_their_layers() {
        for land in Homeland::ALL {
            let biome = Biome::of(land);
            let own = biome.cover.iter().any(|c| c.layer >= OWN);
            assert_eq!(own, biome.own.is_some(), "{land}");
        }
    }

    #[test]
    fn it_never_snows_in_the_desert_and_longest_on_the_fells() {
        let open = |land| {
            Biome::of(land)
                .snowless
                .map_or(12, |(first, last)| last - first + 1)
        };
        assert_eq!(Biome::of(Homeland::Desert).snowless, None);
        assert!(open(Homeland::Snow) < open(Homeland::Valley));
    }
}
