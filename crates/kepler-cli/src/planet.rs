//! `planet`: the main numbers of a made-up planet, and a map of it.

use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use kepler_sim::Homeland;
use kepler_sim::planet::sphere::{Dir, distance_km, from_lat_lon, lat_lon};
use kepler_sim::planet::{CellId, Flow, Planet, Plants, RADIUS_KM, Site, VERSION, Wet};

/// The map's height in pixels; it is twice as wide.
const ROWS: usize = 900;
const COLUMNS: usize = 2 * ROWS;
/// The map shows the best site of every region this wide.
const SHOWN_APART_KM: f64 = 75.0;
/// Pieces of land smaller than this are islands, square kilometres.
const CONTINENT_KM2: f64 = 100_000.0;

struct Numbers {
    seconds: f64,
    land_percent: f64,
    continents: usize,
    islands: usize,
    largest_km2: f64,
    highest: (f64, CellId),
    river: (f64, f64, CellId),
    lakes: usize,
    salt_lakes: usize,
    sites: [usize; 4],
    first: Option<[Site; 4]>,
}

fn numbers(planet: &Planet, seconds: f64) -> Numbers {
    let land = &planet.continents;
    let highest = planet.sphere.cells().map(|c| (planet.height[c.index()], c));
    let highest = highest.max_by(|a, b| a.0.total_cmp(&b.0).then(b.1.cmp(&a.1)));
    let (km, way) = planet.longest_river();
    let mouth = way.iter().rev().nth(1).copied().unwrap_or_default();
    Numbers {
        seconds,
        land_percent: planet.land_share() * 100.0,
        continents: land.iter().filter(|a| **a >= CONTINENT_KM2).count(),
        islands: land.iter().filter(|a| **a < CONTINENT_KM2).count(),
        largest_km2: land.first().copied().unwrap_or_default(),
        highest: highest.unwrap_or_default(),
        river: (km, planet.flow[mouth.index()], mouth),
        lakes: planet.lakes.iter().filter(|l| !l.salt).count(),
        salt_lakes: planet.lakes.iter().filter(|l| l.salt).count(),
        sites: Homeland::ALL.map(|h| planet.sites().iter().filter(|s| s.homeland == h).count()),
        first: planet.first_sites(),
    }
}

pub fn show(seed: u64, map: Option<&Path>, json: bool) -> Result<String, String> {
    let clock = Instant::now();
    let planet = Planet::new(seed);
    let numbers = numbers(&planet, clock.elapsed().as_secs_f64());
    if let Some(file) = map {
        let mut bytes = format!("P6\n{COLUMNS} {ROWS}\n255\n").into_bytes();
        bytes.extend(draw(&planet, numbers.first.as_ref()).into_iter().flatten());
        std::fs::write(file, bytes).map_err(|e| format!("cannot write {}: {e}", file.display()))?;
    }
    Ok(if json {
        as_json(&planet, &numbers)
    } else {
        as_text(&planet, &numbers)
    })
}

fn at(d: Dir) -> String {
    let (lat, lon) = lat_lon(d);
    let (ns, ew) = (
        if lat < 0.0 { 'S' } else { 'N' },
        if lon < 0.0 { 'W' } else { 'E' },
    );
    format!("{:.1} {ns} {:.1} {ew}", lat.abs(), lon.abs())
}

fn as_text(planet: &Planet, n: &Numbers) -> String {
    let centre = |c: CellId| at(planet.sphere.centre(c));
    let mut out = format!(
        "planet {} (version {VERSION}), radius {RADIUS_KM:.0} km, {} cells, made in {:.1} s\n",
        planet.seed,
        planet.sphere.len(),
        n.seconds
    );
    let mut row = |name: &str, what: String| {
        let _ = writeln!(out, "{name:<18}{what}");
    };
    row("land:", format!("{:.1} %", n.land_percent));
    row(
        "continents:",
        format!(
            "{} and {} islands, the largest {:.0} km2",
            n.continents, n.islands, n.largest_km2
        ),
    );
    row(
        "highest mountain:",
        format!("{:.0} m at {}", n.highest.0, centre(n.highest.1)),
    );
    row(
        "longest river:",
        format!(
            "{:.0} km, {:.0} m3/s at its mouth, {}",
            n.river.0,
            n.river.1,
            centre(n.river.2)
        ),
    );
    row(
        "lakes:",
        format!("{} and {} salt lakes", n.lakes, n.salt_lakes),
    );
    for (land, count) in Homeland::ALL.into_iter().zip(n.sites) {
        row(&format!("sites, {land}:"), count.to_string());
    }
    for site in n.first.iter().flatten() {
        let why: Vec<String> = site
            .reasons
            .for_it()
            .iter()
            .map(|(r, p)| format!("{} {p}", r.name()))
            .collect();
        row(
            &format!("first, {}:", site.homeland),
            format!(
                "{} at {}, {} points: {}",
                site.id,
                at(site.place),
                site.score(),
                why.join(", ")
            ),
        );
    }
    if let Some([valley, others @ ..]) = &n.first {
        for site in others {
            let way = planet.travel(valley.place, site.place).map_or_else(
                || "over the sea".to_string(),
                |j| format!("{:.0} days, {:.0} km", j.days, j.km),
            );
            row(&format!("valley to {}:", site.homeland), way);
        }
    }
    row("hash:", planet.hash().to_string());
    out
}

fn as_json(planet: &Planet, n: &Numbers) -> String {
    let sites: Vec<String> = Homeland::ALL
        .into_iter()
        .zip(n.sites)
        .map(|(land, count)| format!("\"{land}\":{count}"))
        .collect();
    let first: Vec<String> = n
        .first
        .iter()
        .flatten()
        .map(|s| {
            let (lat, lon) = lat_lon(s.place);
            format!(
                "{{\"homeland\":\"{}\",\"site\":\"{}\",\"lat\":{lat:.3},\"lon\":{lon:.3},\"score\":{}}}",
                s.homeland,
                s.id,
                s.score()
            )
        })
        .collect();
    format!(
        "{{\"seed\":{},\"version\":{VERSION},\"seconds\":{:.2},\"land_percent\":{:.2},\"continents\":{},\
         \"islands\":{},\"largest_km2\":{:.0},\"highest_m\":{:.0},\"longest_river_km\":{:.0},\
         \"longest_river_m3_s\":{:.0},\"lakes\":{},\"salt_lakes\":{},\"sites\":{{{}}},\"first\":[{}],\"hash\":\"{}\"}}\n",
        planet.seed,
        n.seconds,
        n.land_percent,
        n.continents,
        n.islands,
        n.largest_km2,
        n.highest.0,
        n.river.0,
        n.river.1,
        n.lakes,
        n.salt_lakes,
        sites.join(","),
        first.join(","),
        planet.hash()
    )
}

// ---- the map ---------------------------------------------------------------

type Colour = [f64; 3];

fn mix(a: Colour, b: Colour, t: f64) -> Colour {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|k| a[k] + (b[k] - a[k]) * t)
}

fn colour(plants: Plants) -> Colour {
    match plants {
        Plants::Water => [150.0, 160.0, 130.0],
        Plants::Ice => [238.0, 243.0, 247.0],
        Plants::Rock => [139.0, 130.0, 120.0],
        Plants::Desert => [221.0, 196.0, 143.0],
        Plants::Tundra => [158.0, 160.0, 135.0],
        Plants::Steppe => [189.0, 180.0, 116.0],
        Plants::Savanna => [170.0, 169.0, 87.0],
        Plants::Meadow => [130.0, 160.0, 83.0],
        Plants::Marsh => [98.0, 131.0, 96.0],
        Plants::NorthForest => [77.0, 108.0, 80.0],
        Plants::LeafForest => [88.0, 128.0, 67.0],
        Plants::RainForest => [48.0, 103.0, 54.0],
    }
}

fn people(land: Homeland) -> Colour {
    match land {
        Homeland::Valley => [250.0, 236.0, 80.0],
        Homeland::Desert => [226.0, 90.0, 30.0],
        Homeland::Woods => [20.0, 50.0, 30.0],
        Homeland::Snow => [120.0, 60.0, 170.0],
    }
}

/// Plate carrée: every row a latitude, every column a longitude. Light comes
/// from the north-west.
fn draw(planet: &Planet, first: Option<&[Site; 4]>) -> Vec<[u8; 3]> {
    let degree = 180.0 / ROWS as f64;
    let direction = |row: usize, column: usize| {
        let (y, x) = (row as f64 + 0.5, column as f64 + 0.5);
        from_lat_lon(90.0 - y * degree, x * degree - 180.0)
    };
    let mut heights = vec![0.0; ROWS * COLUMNS];
    let mut colours = vec![[0.0; 3]; ROWS * COLUMNS];
    for row in 0..ROWS {
        for column in 0..COLUMNS {
            let d = direction(row, column);
            let spot = planet.relief(d);
            let around = planet.sphere.around(d);
            let slot = row * COLUMNS + column;
            let coldest = around.iter().map(|(c, share)| {
                let year = planet.warmth[c.index()];
                share * year.into_iter().fold(f64::MAX, f64::min)
            });
            let coldest: f64 = coldest.sum();
            colours[slot] = match spot.wet {
                Wet::Sea => {
                    let deep = (-spot.height / 4_200.0).clamp(0.0, 1.0).powf(0.55);
                    let sea = mix([122.0, 176.0, 196.0], [26.0, 62.0, 104.0], deep);
                    mix(
                        sea,
                        [226.0, 235.0, 241.0],
                        (-15.0 - coldest + spot.height / 900.0) / 6.0,
                    )
                }
                Wet::Lake | Wet::River => [70.0, 122.0, 160.0],
                Wet::Dry => {
                    let plants = match planet.plants_at(d) {
                        Plants::Water => Plants::Marsh,
                        plants => plants,
                    };
                    let ground = colour(plants);
                    let bare = mix(
                        ground,
                        [150.0, 138.0, 124.0],
                        (spot.height - 1_900.0) / 2_600.0,
                    );
                    let warm: f64 = around.iter().map(|(c, s)| s * planet.mean_warmth(*c)).sum();
                    let peak = spot.height
                        - around
                            .iter()
                            .map(|(c, s)| s * planet.height[c.index()])
                            .sum::<f64>();
                    let snow = -9.0 - (warm - 0.0055 * peak);
                    mix(
                        bare,
                        [243.0, 246.0, 249.0],
                        snow / 4.0 * f64::from(u8::from(spot.height > 900.0)),
                    )
                }
            };
            heights[slot] = match spot.wet {
                Wet::Sea => spot.height * 0.12,
                _ => spot.surface,
            };
        }
    }
    // Shade.
    let metres = degree.to_radians() * RADIUS_KM * 1_000.0;
    for row in 0..ROWS {
        let narrow = direction(row, 0)[2]
            .mul_add(-direction(row, 0)[2], 1.0)
            .sqrt()
            .max(0.05);
        // As far to the side as up and down, however narrow the columns are here.
        let aside = (1.0 / narrow).round() as usize;
        let narrow = narrow * aside as f64;
        for column in 0..COLUMNS {
            let h = |r: usize, c: usize| heights[r * COLUMNS + c % COLUMNS];
            let east = h(row, column + aside) - h(row, column + COLUMNS - aside);
            let north = h(row.max(1) - 1, column) - h((row + 1).min(ROWS - 1), column);
            let (sx, sy) = (east / (2.0 * metres * narrow), north / (2.0 * metres));
            let light = (1.0 + 7.0 * (sx * 0.7 - sy * 0.7)).clamp(0.45, 1.38);
            let slot = row * COLUMNS + column;
            colours[slot] = colours[slot].map(|v| v * light);
        }
    }
    let mut dot = |d: Dir, radius: f64, paint: Colour, cover: f64| {
        let (lat, lon) = lat_lon(d);
        let (y, x) = ((90.0 - lat) / degree, (lon + 180.0) / degree);
        let reach = radius.ceil() as i64;
        for dy in -reach..=reach {
            for dx in -reach..=reach {
                let (r, c) = (y.floor() as i64 + dy, x.floor() as i64 + dx);
                let (fy, fx) = (r as f64 + 0.5 - y, c as f64 + 0.5 - x);
                let inside = (radius + 0.5 - (fx * fx + fy * fy).sqrt()).clamp(0.0, 1.0);
                if (0..ROWS as i64).contains(&r) {
                    let slot = r as usize * COLUMNS + c.rem_euclid(COLUMNS as i64) as usize;
                    colours[slot] = mix(colours[slot], paint, inside * cover);
                }
            }
        }
    };
    let mut rivers: Vec<CellId> = planet
        .sphere
        .cells()
        .filter(|c| planet.is_land(*c))
        .collect();
    rivers.sort_by(|a, b| planet.flow[a.index()].total_cmp(&planet.flow[b.index()]));
    for c in rivers {
        let (radius, cover) = match planet.flow_at(c) {
            Flow::Wash | Flow::Brook => continue,
            Flow::Stream => (0.0, 0.5),
            Flow::River => (0.3, 0.6),
            Flow::GreatRiver => (0.8, 0.7),
        };
        for (p, _) in planet.reach(c).iter().flat_map(|r| &r.way).step_by(3) {
            if planet.relief(*p).wet != Wet::Sea {
                dot(*p, radius, [52.0, 100.0, 150.0], cover);
            }
        }
    }
    let mut shown: Vec<Dir> = Vec::new();
    for site in planet.sites() {
        if shown
            .iter()
            .all(|o| distance_km(*o, site.place) > SHOWN_APART_KM)
        {
            shown.push(site.place);
            dot(site.place, 1.0, people(site.homeland), 1.0);
        }
    }
    for site in first.into_iter().flatten() {
        dot(site.place, 6.0, [20.0; 3], 1.0);
        dot(site.place, 4.5, people(site.homeland), 1.0);
    }
    colours
        .into_iter()
        .map(|c| c.map(|v| v.clamp(0.0, 255.0) as u8))
        .collect()
}
