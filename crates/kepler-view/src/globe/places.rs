//! Places on the planet: a dot and a name each, readable at any height. Made
//! for thousands: all are kept in one list, and each frame only the weightiest
//! that have room are drawn.

use bevy::math::{DVec3, Vec2};
use kepler_sim::planet::{RADIUS_KM, Reason, Site, SiteId, Wet};

use super::data::Terrain;

/// The most dots and names on screen at once.
pub const MOST_DOTS: usize = 300;
pub const MOST_NAMES: usize = 48;
/// Dots nearer to each other than this merge into the weightier, pixels.
const APART_PX: f32 = 22.0;
/// The room a name takes: each letter and a line, pixels.
const LETTER_PX: f32 = 7.6;
const LINE_PX: f32 = 18.0;

#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    /// A unit vector in the planet's frame.
    pub at: DVec3,
    /// Kilometres above the sea.
    pub height_km: f64,
    /// The weightier are kept when there is no room for all.
    pub size: f32,
    pub name: String,
    pub site: Option<SiteId>,
    /// Its number in the world of many.
    pub village: Option<u32>,
}

/// All places, the weightiest first.
#[derive(Default, Debug)]
pub struct Places {
    all: Vec<Place>,
}

/// One place that has room on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shown {
    pub place: usize,
    /// Pixels from the picture's top left.
    pub at: Vec2,
    pub named: bool,
}

impl Places {
    pub fn new(mut all: Vec<Place>) -> Self {
        all.sort_by(|a, b| b.size.total_cmp(&a.size).then_with(|| a.name.cmp(&b.name)));
        Self { all }
    }

    pub fn get(&self, place: usize) -> Option<&Place> {
        self.all.get(place)
    }

    pub fn len(&self) -> usize {
        self.all.len()
    }

    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }

    /// Those to draw. `project` gives the pixel of a point, in the planet's
    /// frame and kilometres, if it is in front; `keep` is drawn whatever else.
    pub fn thin(
        &self,
        eye: DVec3,
        screen: Vec2,
        keep: Option<usize>,
        project: impl Fn(DVec3) -> Option<Vec2>,
    ) -> Vec<Shown> {
        // Below this the planet itself is in the way.
        let horizon = (RADIUS_KM / eye.length()).min(1.0);
        let towards = eye.normalize();
        // A plain grid over the screen: thousands ask it every frame. One
        // empty cell all round spares looking for the edges.
        let wide = (screen.x / APART_PX) as usize + 3;
        let high = (screen.y / APART_PX) as usize + 3;
        let mut taken = vec![false; wide * high];
        let mut names: Vec<(Vec2, Vec2)> = Vec::new();
        let mut shown = Vec::new();
        let first = keep.into_iter().filter(|k| *k < self.all.len());
        let rest = (0..self.all.len()).filter(|k| Some(*k) != keep);
        for k in first.chain(rest) {
            if shown.len() >= MOST_DOTS {
                break;
            }
            let place = &self.all[k];
            // A little slack: a place on a mountain shows just beyond.
            if place.at.dot(towards) < horizon - 0.004 {
                continue;
            }
            let Some(at) = project(place.at * (RADIUS_KM + place.height_km)) else {
                continue;
            };
            if at.x < 0.0 || at.y < 0.0 || at.x > screen.x || at.y > screen.y {
                continue;
            }
            let middle = (at.y / APART_PX) as usize * wide + wide + (at.x / APART_PX) as usize + 1;
            let crowded = [middle - wide, middle, middle + wide]
                .iter()
                .any(|&m| taken[m - 1] || taken[m] || taken[m + 1]);
            if crowded && Some(k) != keep {
                continue;
            }
            taken[middle] = true;
            let low = at + Vec2::new(9.0, -LINE_PX / 2.0);
            let high = low + Vec2::new(LETTER_PX * place.name.chars().count() as f32, LINE_PX);
            let free = names.len() < MOST_NAMES
                && !names
                    .iter()
                    .any(|(a, b)| low.x < b.x && high.x > a.x && low.y < b.y && high.y > a.y);
            if free {
                names.push((low, high));
            }
            shown.push(Shown {
                place: k,
                at,
                named: free,
            });
        }
        shown
    }
}

fn capitalised(words: &str) -> String {
    let mut letters = words.chars();
    letters
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

/// The places of the four first villages.
pub fn first_places(terrain: &Terrain) -> Places {
    let first = terrain.planet.first_sites().into_iter().flatten();
    Places::new(
        first
            .map(|site| Place {
                at: DVec3::from(site.place),
                height_km: terrain.surface_km(DVec3::from(site.place)),
                size: site.score() as f32,
                name: capitalised(site.homeland.profile().place),
                site: Some(site.id),
                village: None,
            })
            .collect(),
    )
}

fn reason_words(reason: Reason) -> &'static str {
    match reason {
        Reason::Water => "Sweet water and fish",
        Reason::Soil => "Ground for fields and grazing",
        Reason::Wood => "Timber and game",
        Reason::Harbour => "A shore where boats lie safe",
        Reason::Crossing => "A place to cross the river",
        Reason::Steep => "Steep ground",
        Reason::Harsh => "A harsh climate",
    }
}

/// What the panel says of a place: headings and the lines under them.
pub fn account(terrain: &Terrain, site: &Site) -> Vec<(&'static str, Vec<(String, String)>)> {
    let planet = &terrain.planet;
    let c = site.cell.index();
    let line = |a: &str, b: String| (a.to_string(), b);
    let speaks = site
        .reasons
        .for_it()
        .into_iter()
        .map(|(r, points)| line(reason_words(r), format!("+{points}")))
        .collect();
    let around = planet.sphere.around(site.place);
    let steep: f64 = around
        .iter()
        .map(|(c, s)| s * planet.steep[c.index()])
        .sum();
    let spot = planet.spot(site.place);
    let shape = match steep {
        s if s < 4.0 => "Flat",
        s if s < 14.0 => "Rolling",
        s if s < 40.0 => "Hilly",
        _ => "Mountainous",
    };
    let water = if spot.wet != Wet::Dry {
        "At the water".to_string()
    } else {
        use kepler_sim::planet::Flow;
        match planet.flow_at(site.cell) {
            Flow::Wash => "No running water",
            Flow::Brook => "A brook",
            Flow::Stream => "A stream",
            Flow::River => "A river",
            Flow::GreatRiver => "A great river",
        }
        .to_string()
    };
    let land = vec![
        line(
            "Ground",
            format!("{shape}, {:.0} m up", spot.height.max(0.0)),
        ),
        line(
            "Grows",
            plants_words(planet.plants_at(site.place)).to_string(),
        ),
        line("Water", water),
        line(
            "Trees",
            format!("{:.0} % of the land", planet.wood[c] * 100.0),
        ),
    ];
    let warmth = planet.warmth[c];
    let warmest = warmth.into_iter().fold(f64::MIN, f64::max);
    let coldest = warmth.into_iter().fold(f64::MAX, f64::min);
    let climate = vec![
        line("Warmest season", degrees(warmest)),
        line("Coldest season", degrees(coldest)),
        line(
            "Rain in a year",
            format!("{:.0} mm", planet.year_rain(site.cell)),
        ),
    ];
    vec![
        ("What speaks for it", speaks),
        ("The land", land),
        ("Climate", climate),
    ]
}

fn degrees(t: f64) -> String {
    // No "-0".
    format!("{:.0} °C", t.round() + 0.0)
}

fn plants_words(plants: kepler_sim::planet::Plants) -> &'static str {
    use kepler_sim::planet::Plants;
    match plants {
        Plants::Water => "Water",
        Plants::Ice => "Nothing: ice",
        Plants::Rock => "Lichen on rock",
        Plants::Desert => "Desert",
        Plants::Tundra => "Moss and low shrubs",
        Plants::Steppe => "Dry grass",
        Plants::Savanna => "Tall grass and few trees",
        Plants::Meadow => "Meadow",
        Plants::Marsh => "Marsh",
        Plants::NorthForest => "Spruce, pine and birch",
        Plants::LeafForest => "Oak, beech and lime",
        Plants::RainForest => "Rain forest",
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use super::*;

    fn scattered(n: usize) -> Places {
        let all = (0..n)
            .map(|k| {
                // Spread evenly over the ball by the golden angle.
                let z = 1.0 - 2.0 * (k as f64 + 0.5) / n as f64;
                let turn = k as f64 * 2.399_963;
                let level = (1.0 - z * z).sqrt();
                Place {
                    at: DVec3::new(level * turn.cos(), level * turn.sin(), z),
                    height_km: 0.0,
                    size: ((k * 7_919) % n) as f32,
                    name: format!("Village {k}"),
                    site: None,
                    village: None,
                }
            })
            .collect();
        Places::new(all)
    }

    /// Seen from far along x, flat.
    fn project(p: DVec3) -> Option<Vec2> {
        Some(Vec2::new(
            800.0 + p.y as f32 * 0.4,
            450.0 - p.z as f32 * 0.4,
        ))
    }

    #[test]
    fn ten_thousand_places_are_thinned_to_what_has_room_and_quickly() {
        let places = scattered(10_000);
        let eye = DVec3::X * 3_000.0;
        let screen = Vec2::new(1600.0, 900.0);
        let start = Instant::now();
        let mut shown = Vec::new();
        for _ in 0..20 {
            shown = places.thin(eye, screen, None, project);
        }
        let each = start.elapsed().as_secs_f64() * 1_000.0 / 20.0;
        println!(
            "thinning 10,000 places: {each:.2} ms, {} shown",
            shown.len()
        );
        assert!(each < 5.0, "{each} ms");
        assert!(shown.len() > 100 && shown.len() <= MOST_DOTS);
        assert!(shown.iter().filter(|s| s.named).count() <= MOST_NAMES);
        for (i, a) in shown.iter().enumerate() {
            let place = places.get(a.place).expect("in the list");
            assert!(place.at.x > 0.3, "behind the horizon");
            for b in &shown[i + 1..] {
                assert!(a.at.distance(b.at) >= APART_PX - 1.0);
            }
        }
        // The weightiest in sight is never crowded out, the chosen one neither.
        assert_eq!(
            shown[0].place,
            (0..100).find(|k| places.all[*k].at.x > 0.34).unwrap()
        );
        let small = (0..10_000)
            .rev()
            .find(|k| places.all[*k].at.x > 0.9)
            .unwrap();
        let with = places.thin(eye, screen, Some(small), project);
        assert!(with[0].place == small && with[0].named);
    }
}
