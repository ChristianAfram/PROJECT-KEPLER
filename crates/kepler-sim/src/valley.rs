//! CONTRACT (stub): the shape of the valley, a pure function of the seed.

pub const SIZE_M: f32 = 64_000.0;
/// Height samples per side; cells are 250 m.
pub const GRID: usize = 257;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cover {
    Water,
    Farmland,
    Meadow,
    Forest,
    Rock,
}

/// A rectangular field. Positions are metres from the south-west corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub centre: [f32; 2],
    /// Full width and length, metres.
    pub size: [f32; 2],
    /// Radians, counter-clockwise.
    pub angle: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Valley {
    pub seed: u64,
    /// Metres above sea level, `GRID * GRID`, row by row from the south.
    pub heights: Vec<f32>,
    /// Same layout as `heights`.
    pub cover: Vec<Cover>,
    /// River centre line from source to mouth.
    pub river: Vec<[f32; 2]>,
    pub square: [f32; 2],
    /// One position per home plot, best plots first.
    pub homes: Vec<[f32; 2]>,
    pub workshops: Vec<[f32; 2]>,
    /// Where woodcutters work.
    pub forest_sites: Vec<[f32; 2]>,
    pub fields: Vec<Field>,
}

impl Valley {
    pub fn generate(seed: u64) -> Self {
        Self {
            seed,
            heights: vec![0.0; GRID * GRID],
            cover: vec![Cover::Meadow; GRID * GRID],
            river: vec![[0.0, 32_000.0], [SIZE_M, 32_000.0]],
            square: [32_000.0, 32_000.0],
            homes: (0..120)
                .map(|n| [32_000.0 + 20.0 * n as f32, 32_100.0])
                .collect(),
            workshops: vec![[32_000.0, 31_900.0]],
            forest_sites: vec![[33_000.0, 33_000.0]],
            fields: Vec::new(),
        }
    }

    /// Height anywhere, interpolated bilinearly. Clamps at the edges.
    pub fn height_at(&self, _at: [f32; 2]) -> f32 {
        0.0
    }

    /// The physical facts the simulation depends on.
    pub fn land(&self) -> crate::world::Land {
        crate::world::Land {
            arable_ha: 170,
            forest_permille: 400,
            runoff_permille: 250,
            home_plots: self.homes.len() as u32,
        }
    }
}
