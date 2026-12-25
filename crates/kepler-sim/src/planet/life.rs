//! What grows where, how good the ground is, and which people would feel at
//! home there.
//!
//! `approximate`: there are four homelands and more kinds of land than that; each
//! place gets the one whose way of life would feed it best.

use serde::{Deserialize, Serialize};

use super::climate::Climate;
use super::crust::Crust;
use super::grain::{Grain, smooth};
use super::sphere::{CellId, Sphere};
use super::water::{Flow, Water, thirst_mm};
use crate::homeland::Homeland;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Plants {
    /// Under the sea or a lake.
    Water,
    Ice,
    /// Too high or too steep for more than lichen.
    Rock,
    Desert,
    /// Moss, low shrubs and grass on frozen ground.
    Tundra,
    /// Dry grassland with few trees.
    Steppe,
    /// Tall grass with scattered trees, where it is hot.
    Savanna,
    Meadow,
    Marsh,
    /// Spruce, pine and birch.
    NorthForest,
    /// Oak, beech and lime.
    LeafForest,
    RainForest,
}

pub struct Life {
    pub damp: Vec<f64>,
    pub steep: Vec<f64>,
    pub plants: Vec<Plants>,
    /// How well the ground bears, 0..=1.
    pub soil: Vec<f64>,
    /// Share of the ground under trees.
    pub wood: Vec<f64>,
    pub homeland: Vec<Option<Homeland>>,
}

fn steepness(sphere: &Sphere, height: &[f64], c: CellId) -> f64 {
    let ring = sphere.neighbours(c);
    let rise = |m: &CellId| {
        (height[m.index()].max(0.0) - height[c.index()].max(0.0)).abs() / sphere.distance_km(c, *m)
    };
    ring.iter().map(rise).sum::<f64>() / ring.len() as f64
}

pub fn build(sphere: &Sphere, seed: u64, crust: &Crust, climate: &Climate, water: &Water) -> Life {
    let n = sphere.len();
    let patches = Grain::new(seed, "planet-patches");
    let mut life = Life {
        damp: vec![1.0; n],
        steep: vec![0.0; n],
        plants: vec![Plants::Water; n],
        soil: vec![0.0; n],
        wood: vec![0.0; n],
        homeland: vec![None; n],
    };
    for c in sphere.cells() {
        let i = c.index();
        let warmth = &climate.warmth[i];
        let mean = warmth.iter().sum::<f64>() / 4.0;
        let summer = warmth.iter().copied().fold(f64::MIN, f64::max);
        let rain: f64 = climate.rain[i].iter().sum();
        let patch = patches.rough(sphere.centre(c), 16.0, 3);
        // 1 where as much falls as the sun could take.
        let wet = rain / thirst_mm(warmth).max(120.0) * (1.0 + 0.25 * patch);
        life.damp[i] = wet;
        let steep = steepness(sphere, &crust.height, c);
        life.steep[i] = steep;
        if crust.sea[i] || water.lake[i].is_some() {
            continue;
        }
        let flow = Flow::of(water.flow[i]);
        let plants = plants(mean, summer + 1.5 * patch, wet, steep, flow);
        let trees = match plants {
            Plants::RainForest => 0.95,
            Plants::LeafForest | Plants::NorthForest => 0.80 + 0.15 * patch,
            Plants::Marsh => 0.30,
            Plants::Meadow => 0.28 + 0.25 * patch,
            Plants::Savanna => 0.16,
            Plants::Steppe | Plants::Tundra => 0.05,
            Plants::Water | Plants::Ice | Plants::Rock | Plants::Desert => 0.0,
        };
        let washed_out = 1.0 - 0.55 * smooth(1.6, 3.2, wet) * smooth(16.0, 22.0, mean);
        let grows = smooth(-3.0, 9.0, mean) * smooth(0.10, 0.65, wet) * washed_out;
        let mud = match flow {
            Flow::Wash | Flow::Brook => 0.0,
            Flow::Stream => 0.12,
            Flow::River => 0.25,
            Flow::GreatRiver => 0.35,
        };
        let flat = 1.0 - smooth(6.0, 45.0, steep);
        let soil = (0.62 * grows + 0.10 * patch + 0.35 * crust.ash[i] * grows)
            * (0.35 + 0.65 * flat)
            + mud * flat * smooth(-4.0, 6.0, mean);
        life.plants[i] = plants;
        life.wood[i] = f64::clamp(trees, 0.0, 1.0);
        life.soil[i] = match plants {
            Plants::Ice | Plants::Rock => 0.0,
            _ => soil.clamp(0.0, 1.0),
        };
        life.homeland[i] = Some(homeland(plants, mean));
    }
    life
}

pub(super) fn plants(mean: f64, summer: f64, wet: f64, steep: f64, flow: Flow) -> Plants {
    if summer < 0.5 {
        Plants::Ice
    } else if summer < 4.0 && steep > 25.0 || steep > 130.0 {
        Plants::Rock
    } else if wet < 0.16 && mean > 1.5 {
        Plants::Desert
    } else if summer < 8.5 {
        Plants::Tundra
    } else if steep < 1.6 && wet > 1.5 && flow >= Flow::Stream {
        Plants::Marsh
    } else if mean > 18.0 {
        match wet {
            w if w < 0.34 => Plants::Steppe,
            w if w < 0.95 => Plants::Savanna,
            w if w < 1.15 => Plants::LeafForest,
            _ => Plants::RainForest,
        }
    } else if wet < 0.42 {
        Plants::Steppe
    } else if mean < 4.5 {
        Plants::NorthForest
    } else if wet < 1.05 {
        Plants::Meadow
    } else {
        Plants::LeafForest
    }
}

fn homeland(plants: Plants, mean: f64) -> Homeland {
    match plants {
        _ if mean < 1.5 => Homeland::Snow,
        Plants::Desert => Homeland::Desert,
        Plants::RainForest | Plants::NorthForest | Plants::LeafForest => Homeland::Woods,
        Plants::Steppe if mean > 16.0 => Homeland::Desert,
        _ => Homeland::Valley,
    }
}
