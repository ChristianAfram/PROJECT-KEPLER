//! Figures: the bodies, faces, hair and clothes of a people, made by
//! `scripts/people.py`, and the material that poses and dresses them.
//!
//! Every resident shares the same few meshes and one material. What tells them
//! apart is their row in a storage buffer: where their bones are, the shape of
//! their face, which of the clothes they wear and in what colours. The row's
//! number is the entity's `MeshTag`. The vertex shader poses the mesh, in the
//! picture and in the shadows alike, and folds away the pieces not worn. What
//! covers trunk, arms and legs is always worn, and there is nothing beneath it.
//!
//! A people is one folder of assets, chosen by the homeland.

#[cfg(test)]
mod layers;
mod looks;
mod motion;
mod skeleton;

use bevy::asset::{RenderAssetUsages, embedded_asset};
use bevy::image::{
    ImageAddressMode, ImageFilterMode, ImageLoaderSettings, ImageSampler, ImageSamplerDescriptor,
};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::AsBindGroup;
use bevy::render::storage::ShaderBuffer;
use bevy::shader::ShaderRef;

use kepler_sim::homeland::Homeland;

use crate::bridge::Timeline;
use crate::moving::{ArriveSet, on_arrival};
use crate::scans::{Scans, is_colour};

#[cfg(test)]
use bevy::mesh::VertexAttributeValues;
pub use looks::{BLINK, BROWS, Body, Dress, GRIP, Need, OPEN, Piece, SMILE, SPEAK, SQUINT, chance};
use looks::{BODIES, CHANNELS, TRAITS};
pub use motion::{CLIPS, Clip, Manner, Moment, stance};
#[cfg(test)]
use skeleton::RIGID;
pub use skeleton::{AT_REST, BONES, Bones, Build, Frame, solve};

/// The figures of a homeland's people.
fn people_of(homeland: Homeland) -> &'static [u8] {
    macro_rules! people {
        ($name:literal) => {
            include_bytes!(concat!("../../assets/people/", $name, "/figures.bin"))
        };
    }
    match homeland {
        Homeland::Valley => people!("valley"),
        Homeland::Desert => people!("desert"),
        Homeland::Woods => people!("woods"),
        Homeland::Snow => people!("snow"),
    }
}

/// How heads and hands may differ, for all peoples.
const SHAPES: &[u8] = include_bytes!("../../assets/people/shapes.bin");

/// Pictures all peoples share, and the two of each family of skins.
const PICTURES: [&str; 5] = [
    "cloth_colour",
    "cloth_normal",
    "hair_strands",
    "skin_FAMILY_colour",
    "skin_FAMILY_relief",
];

fn family(homeland: Homeland) -> &'static str {
    match homeland {
        Homeland::Desert => "brown",
        _ => "fair",
    }
}

/// Levels of detail, and the camera distance up to which each is shown, metres.
pub const LEVELS: usize = 4;
const LEVEL_UP_TO: [f32; LEVELS - 1] = [8.0, 22.0, 70.0];
/// Things to hold: hoe, axe, hammer, stool, staff, rod, basket.
const PROPS: usize = 7;

/// What changes from frame to frame about somebody.
#[derive(Clone, Copy, Debug)]
pub struct Life {
    pub now: Bones,
    /// Last frame's, for motion blur and antialiasing.
    pub before: Bones,
    /// How far what hangs is swung aside and back, metres at the hem.
    pub swing: Vec2,
    pub swung: Vec2,
    /// From [`BLINK`] on: what the face and the hands do.
    pub does: [f32; CHANNELS - TRAITS],
    pub wet: f32,
    pub mud: f32,
}

impl Default for Life {
    fn default() -> Self {
        Self {
            now: AT_REST,
            before: AT_REST,
            swing: Vec2::ZERO,
            swung: Vec2::ZERO,
            does: [0.0; CHANNELS - TRAITS],
            wet: 0.0,
            mud: 0.0,
        }
    }
}

/// One person as the shader reads them; see `Row` in `figures.wesl`.
#[derive(Clone, Copy, Debug)]
pub struct Row {
    now: Bones,
    before: Bones,
    looks: [u32; 20],
}

const ROW_BYTES: usize = 2 * size_of::<Bones>() + size_of::<[u32; 20]>();

fn bytes(v: [f32; 4]) -> u32 {
    u32::from_le_bytes(v.map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8))
}

fn tinted(colour: Color, extra: f32) -> u32 {
    // Square roots keep the dark tones apart in eight bits.
    let c = colour.to_linear().to_vec3().max(Vec3::ZERO).map(f32::sqrt);
    bytes([c.x, c.y, c.z, extra])
}

pub fn row(dress: &Dress, life: &Life) -> Row {
    let mut channels = [0.0; CHANNELS];
    channels[..TRAITS].copy_from_slice(&dress.face);
    channels[TRAITS..].copy_from_slice(&life.does);
    let shape: [u32; CHANNELS / 4] = std::array::from_fn(|i| {
        let four: [u8; 4] = std::array::from_fn(|k| {
            ((channels[i * 4 + k].clamp(-1.0, 1.0) * 127.0).round() as i8).cast_unsigned()
        });
        u32::from_le_bytes(four)
    });
    let mut looks = [0; 20];
    let swing = [life.swing.x, life.swing.y, life.swung.x, life.swung.y];
    looks[..4].copy_from_slice(&swing.map(f32::to_bits));
    looks[4..11].copy_from_slice(&shape);
    let (first, second, share) = dress.skin;
    let weave = dress.weave[0] | dress.weave[1] << 4;
    // How far the scalp is as dark as the hair on it, in the highest bits; before
    // them a number of their own, above the 21 pieces.
    const SEEDS: u32 = 127;
    let roots = (dress.roots.clamp(0.0, 1.0) * 15.0).round() as u32;
    looks[11..].copy_from_slice(&[
        tinted(dress.coat, dress.pale),
        tinted(dress.lower, life.wet),
        tinted(dress.hat, life.mud),
        tinted(dress.hair, dress.sun),
        tinted(dress.second, f32::from(weave) / 255.0),
        tinted(dress.linen, dress.worn_out),
        dress.worn | Piece::Always.bit() | (dress.who & SEEDS) << 21 | roots << 28,
        u32::from_le_bytes([
            first,
            second,
            (share.clamp(0.0, 1.0) * 255.0).round() as u8,
            (dress.tone.clamp(0.0, 2.0) * 127.0).round() as u8,
        ]),
        tinted(dress.iris, dress.stubble),
    ]);
    Row {
        now: life.now,
        before: life.before,
        looks,
    }
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Posed {
    #[storage(100, read_only)]
    shapes: Handle<ShaderBuffer>,
    #[storage(101, read_only)]
    people: Handle<ShaderBuffer>,
    #[texture(102, dimension = "2d_array")]
    #[sampler(103)]
    cloth: Handle<Image>,
    #[texture(104, dimension = "2d_array")]
    weave: Handle<Image>,
    #[texture(105, dimension = "2d_array")]
    hair: Handle<Image>,
    #[texture(106, dimension = "2d_array")]
    skin: Handle<Image>,
    #[texture(107, dimension = "2d_array")]
    relief: Handle<Image>,
}

const SHADER: &str = "embedded://kepler_view/figures/figures.wesl";

impl MaterialExtension for Posed {
    fn vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn fragment_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_vertex_shader() -> ShaderRef {
        SHADER.into()
    }

    fn prepass_fragment_shader() -> ShaderRef {
        SHADER.into()
    }
}

pub type Skin = ExtendedMaterial<StandardMaterial, Posed>;

#[derive(Resource)]
pub struct Figures {
    bodies: Vec<[Handle<Mesh>; LEVELS]>,
    frames: Vec<Frame>,
    /// In the order of [`Clip::prop`].
    pub props: Vec<Handle<Mesh>>,
    pub material: Handle<Skin>,
    people: Handle<ShaderBuffer>,
}

impl Figures {
    pub fn new(
        homeland: Homeland,
        meshes: &mut Assets<Mesh>,
        materials: &mut Assets<Skin>,
        buffers: &mut Assets<ShaderBuffer>,
        [cloth, weave, hair, skin, relief]: [Handle<Image>; PICTURES.len()],
    ) -> Result<Self, String> {
        let (figures, props) = read(people_of(homeland))?;
        let shapes = shapes(SHAPES)?;
        let people = buffers.add(ShaderBuffer::new(
            vec![0u32; ROW_BYTES / 4],
            RenderAssetUsages::default(),
        ));
        let material = materials.add(Skin {
            base: StandardMaterial {
                alpha_mode: AlphaMode::Mask(0.5),
                // Hair and hems are seen from both sides.
                cull_mode: None,
                double_sided: true,
                ..default()
            },
            extension: Posed {
                shapes: buffers.add(ShaderBuffer::new(shapes, RenderAssetUsages::RENDER_WORLD)),
                people: people.clone(),
                cloth,
                weave,
                hair,
                skin,
                relief,
            },
        });
        let (frames, bodies) = figures
            .into_iter()
            .map(|(frame, levels)| (frame, levels.map(|mesh| meshes.add(mesh))))
            .unzip();
        Ok(Self {
            bodies,
            frames,
            props: props.into_iter().map(|mesh| meshes.add(mesh)).collect(),
            material,
            people,
        })
    }

    /// The mesh of a body as seen from this many metres.
    pub fn mesh(&self, body: Body, distance: f32) -> &Handle<Mesh> {
        let level = LEVEL_UP_TO.iter().filter(|m| distance > **m).count();
        &self.bodies[body as usize][level]
    }

    pub fn frame(&self, body: Body) -> &Frame {
        &self.frames[body as usize]
    }

    /// Hand everybody's row to the graphics card.
    pub fn show(&self, buffers: &mut Assets<ShaderBuffer>, rows: &[Row]) {
        let Some(mut buffer) = buffers.get_mut(&self.people) else {
            return;
        };
        // Sizes in powers of two, so that the buffer is seldom a new one.
        let room = rows.len().next_power_of_two().max(64);
        buffer.clear();
        for row in rows {
            buffer.extend_from_slice(&row.now);
            buffer.extend_from_slice(&row.before);
            buffer.extend_from_slice(&row.looks);
        }
        buffer.resize((room * ROW_BYTES) as u64);
    }
}

/// The table of shapes as the shader takes it: its four counts and the rows.
fn shapes(bytes: &[u8]) -> Result<Vec<u32>, String> {
    let mut from = Reader(bytes);
    if from.take(4)? != b"KSHP" {
        return Err("shapes.bin is something else".into());
    }
    let counts = [
        from.number()?,
        from.number()?,
        from.number()?,
        from.number()?,
    ];
    let [heads, face, hands, grips] = counts;
    if (face, grips) != (GRIP[0], 2) {
        return Err(format!(
            "shapes.bin has {face} shapes of faces, {grips} of hands"
        ));
    }
    let words = from
        .take((heads * face + hands * grips) * 12)?
        .as_chunks::<4>()
        .0;
    let mut out: Vec<u32> = counts.iter().map(|n| *n as u32).collect();
    out.extend(words.iter().map(|b| u32::from_le_bytes(*b)));
    Ok(out)
}

struct Reader<'a>(&'a [u8]);

fn float(b: &[u8], i: usize) -> f32 {
    f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]])
}

impl<'a> Reader<'a> {
    fn take(&mut self, bytes: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self
            .0
            .split_at_checked(bytes)
            .ok_or("a file of the figures is too short")?;
        self.0 = rest;
        Ok(head)
    }

    fn number(&mut self) -> Result<usize, String> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
    }

    fn metres(&mut self) -> Result<f32, String> {
        Ok(float(self.take(4)?, 0))
    }

    fn point(&mut self) -> Result<Vec3, String> {
        let b = self.take(12)?;
        Ok(Vec3::new(float(b, 0), float(b, 4), float(b, 8)))
    }

    fn frame(&mut self) -> Result<Frame, String> {
        let mut joint = [Vec3::ZERO; BONES];
        for j in &mut joint {
            *j = self.point()?;
        }
        Ok(Frame {
            joint,
            tip: [self.point()?, self.point()?],
            head: self.metres()?,
            hand: self.metres()?,
            height: self.metres()?,
            pieces: self.number()? as u32,
        })
    }

    /// `head` and `hand` are the sizes of these against the table's.
    ///
    /// What a vertex carries beyond the usual travels in the vertex colour,
    /// because that is the one free attribute that every pass has: x is four
    /// bones of six bits, y the first three weights, z shade, hang and wear, all
    /// of eight bits, w the row in the table of shapes or, for cloth, which way
    /// it goes under other cloth. uv_b has `what_of` of the script in one number; in the other the
    /// size of what the shape moves or, for cloth, what lies over it and how far
    /// it goes.
    fn mesh(&mut self, head: f32, hand: f32) -> Result<Mesh, String> {
        const VERTEX: usize = 36;
        /// The box positions are told in, metres; as `AT_M` in the script.
        const AT_M: (f32, f32) = (-1.2, 3.6);
        const SKIN: u8 = 8;
        const HANDS: std::ops::RangeInclusive<u8> = 7..=13;
        let (vertices, indices) = (self.number()?, self.number()?);
        let short = |b: &[u8], i: usize| u16::from_le_bytes([b[i], b[i + 1]]);
        let part = |b: &[u8], i: usize| f32::from(short(b, i).cast_signed()) / 32767.0;
        let (mut at, mut normal, mut uv, mut kind, mut packed) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let three = |b: &[u8], bits: u32| {
            // Below 2^24 and so exact.
            b.iter()
                .rev()
                .fold(0u32, |a, b| (a << bits) + u32::from(*b)) as f32
        };
        for v in self.take(vertices * VERTEX)?.as_chunks::<VERTEX>().0 {
            at.push([0, 2, 4].map(|i| AT_M.0 + f32::from(short(v, i)) / 65535.0 * AT_M.1));
            let (x, y) = (part(v, 8), part(v, 10));
            let z = 1.0 - x.abs() - y.abs();
            let fold = (-z).max(0.0);
            let n = Vec3::new(x - fold.copysign(x), y - fold.copysign(y), z);
            normal.push(n.normalize_or(Vec3::Y).to_array());
            uv.push([float(v, 12), float(v, 16)]);
            let look = &v[20..28];
            let more = if look[0] & 15 < SKIN {
                three(&look[6..8], 8)
            } else if HANDS.contains(&v[28]) {
                hand
            } else {
                head
            };
            kind.push([three(&look[..3], 8), more]);
            packed.push([
                three(&v[28..32], 6),
                three(&v[32..35], 8),
                three(&look[3..6], 8),
                f32::from(short(v, 6)),
            ]);
        }
        let indices = if vertices <= usize::from(u16::MAX) {
            let all = self.take(indices * 2)?.as_chunks::<2>().0;
            Indices::U16(all.iter().map(|b| u16::from_le_bytes(*b)).collect())
        } else {
            let all = self.take(indices * 4)?.as_chunks::<4>().0;
            Indices::U32(all.iter().map(|b| u32::from_le_bytes(*b)).collect())
        };
        Ok(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, kind)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, packed)
        .with_inserted_indices(indices))
    }
}

type Read = (Vec<(Frame, [Mesh; LEVELS])>, Vec<Mesh>);

fn read(bytes: &[u8]) -> Result<Read, String> {
    let mut from = Reader(bytes);
    if from.take(4)? != b"KFG3" {
        return Err("figures.bin is something else".into());
    }
    for (what, wanted) in [("figures", BODIES), ("levels", LEVELS), ("bones", BONES)] {
        let found = from.number()?;
        if found != wanted {
            return Err(format!("figures.bin has {found} {what}, not {wanted}"));
        }
    }
    let figures = (0..BODIES)
        .map(|_| {
            let frame = from.frame()?;
            let mut level = || from.mesh(frame.head, frame.hand);
            let levels = [level()?, level()?, level()?, level()?];
            Ok((frame, levels))
        })
        .collect::<Result<_, String>>()?;
    let count = from.number()?;
    if count != PROPS {
        return Err(format!("figures.bin has {count} props, not {PROPS}"));
    }
    let props = (0..count)
        .map(|_| from.mesh(1.0, 1.0))
        .collect::<Result<_, _>>()?;
    Ok((figures, props))
}

/// The pictures a people needs, on their way.
pub fn pictures(homeland: Homeland, server: &AssetServer) -> [Handle<Image>; PICTURES.len()] {
    PICTURES.map(|name| {
        server
            .load_builder()
            .with_settings(move |settings: &mut ImageLoaderSettings| {
                settings.is_srgb = is_colour(name);
                settings.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
                    address_mode_u: ImageAddressMode::Repeat,
                    address_mode_v: ImageAddressMode::Repeat,
                    mag_filter: ImageFilterMode::Linear,
                    min_filter: ImageFilterMode::Linear,
                    mipmap_filter: ImageFilterMode::Linear,
                    anisotropy_clamp: 4,
                    ..default()
                });
            })
            .load(format!(
                "people/{}.ktx2",
                name.replace("FAMILY", family(homeland))
            ))
    })
}

fn load(
    mut commands: Commands,
    server: Res<AssetServer>,
    timeline: Res<Timeline>,
    mut scans: ResMut<Scans>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Skin>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
) -> Result {
    let homeland = timeline.world().homeland;
    let images = pictures(homeland, &server);
    for image in &images {
        scans.await_image(image);
    }
    commands.insert_resource(Figures::new(
        homeland,
        &mut meshes,
        &mut materials,
        &mut buffers,
        images,
    )?);
    Ok(())
}

/// The material alone, for whoever brings figures of their own.
pub struct MaterialOnly;

impl Plugin for MaterialOnly {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "figures.wesl");
        app.add_plugins(MaterialPlugin::<Skin>::default());
    }
}

pub struct FiguresPlugin;

impl Plugin for FiguresPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialOnly);
        on_arrival(app, load.in_set(ArriveSet::Build));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    pub fn figures(homeland: Homeland) -> Vec<(Frame, [Mesh; LEVELS])> {
        read(people_of(homeland)).expect("figures.bin").0
    }

    pub fn points(mesh: &Mesh) -> &[[f32; 3]] {
        match mesh.attribute(Mesh::ATTRIBUTE_POSITION) {
            Some(VertexAttributeValues::Float32x3(at)) => at,
            _ => panic!("no positions"),
        }
    }

    pub fn packed(mesh: &Mesh) -> &[[f32; 4]] {
        match mesh.attribute(Mesh::ATTRIBUTE_COLOR) {
            Some(VertexAttributeValues::Float32x4(v)) => v,
            _ => panic!("no bones"),
        }
    }

    /// Layer, tint and piece of every vertex, and the bits of what hides it.
    fn kinds(mesh: &Mesh) -> Vec<[u32; 4]> {
        match mesh.attribute(Mesh::ATTRIBUTE_UV_1) {
            Some(VertexAttributeValues::Float32x2(v)) => v
                .iter()
                .map(|[what, _]| *what as u32)
                .map(|what| [what & 15, what >> 4 & 15, what >> 8 & 31, what >> 17])
                .collect(),
            _ => panic!("no kinds"),
        }
    }

    /// Layers below this are cloth; see `scripts/people_body.py`.
    pub const FABRICS: u32 = 6;
    const SKIN: u32 = 8;

    #[test]
    fn the_figures_on_disk_are_complete_and_get_coarser() {
        for homeland in Homeland::ALL {
            for (_, levels) in figures(homeland) {
                let count = levels
                    .each_ref()
                    .map(|m| m.indices().map_or(0, |i| i.len() / 3));
                assert!(count[0] < 60_000 && count[3] > 200, "{homeland} {count:?}");
                for pair in count.windows(2) {
                    assert!(pair[0] > 2 * pair[1], "{homeland} {count:?}");
                }
            }
        }
    }

    /// The crown is bare under a hat, so nothing worn below the chin may hide it.
    #[test]
    fn no_shawl_or_coat_takes_a_hat_off() {
        let headwear = [Piece::Hat, Piece::SecondHat, Piece::Cap].map(|p| p as u32);
        let below = layers::covers(&layers::OVER[..5]);
        for homeland in Homeland::ALL {
            for (body, (_, levels)) in figures(homeland).iter().enumerate() {
                for (level, mesh) in levels.iter().enumerate() {
                    for [_, _, piece, hidden] in kinds(mesh) {
                        assert!(
                            !headwear.contains(&piece) || hidden & below == 0,
                            "{homeland} figure {body} level {level} piece {piece}"
                        );
                    }
                }
            }
        }
    }

    /// The one rule above all others: whatever is left off or put on, cloth
    /// covers trunk and legs all round at every level, and no skin is under it.
    #[test]
    fn everybody_is_dressed_whatever_they_leave_off() {
        const ROUND: usize = 12;
        const BANDS: usize = 8;
        // Points all over a triangle, no two much further apart than 2 cm.
        let over = |[a, b, c]: [Vec3; 3]| {
            let longest = a.distance(b).max(b.distance(c)).max(c.distance(a));
            let n = (longest / 0.02).ceil().clamp(1.0, 16.0) as usize;
            (0..=n).flat_map(move |i| {
                (0..=n - i).map(move |j| {
                    let (u, v) = (i as f32 / n as f32, j as f32 / n as f32);
                    a * u + b * v + c * (1.0 - u - v)
                })
            })
        };
        let along = |axis: &[Vec3], high: f32| {
            let pair = axis.windows(2).find(|p| {
                let (a, b) = (p[0].y.min(p[1].y), p[0].y.max(p[1].y));
                (a..=b).contains(&high)
            });
            match pair {
                Some(&[a, b]) => a.lerp(b, (high - a.y) / (b.y - a.y)),
                _ => axis[0],
            }
        };
        for homeland in Homeland::ALL {
            for (body, (frame, levels)) in figures(homeland).iter().enumerate() {
                let [neck, hips] = [frame.joint[4].y, frame.leg()];
                let ankle = frame.joint[16].y;
                // Hip, knee and ankle of each leg; the trunk from hips to neck.
                let axes = [&frame.joint[14..17], &frame.joint[18..21]];
                let trunk = [frame.joint[0], frame.joint[4]];
                for (level, mesh) in levels.iter().enumerate() {
                    let what = format!("{homeland} figure {body} level {level}");
                    let (at, kind) = (points(mesh), kinds(mesh));
                    // What is always worn alone, with one piece more, with all.
                    let more = layers::OVER.map(|piece| vec![piece]);
                    let worn = [vec![], layers::OVER.to_vec()].into_iter().chain(more);
                    let faces: Vec<([u32; 2], Vec<Vec3>)> = triangles(mesh)
                        .into_iter()
                        .filter(|t| kind[t[0]][0] < FABRICS)
                        .map(|t| {
                            let [_, _, piece, hidden] = kind[t[0]];
                            (
                                [piece, hidden],
                                over(t.map(|i| Vec3::from(at[i]))).collect(),
                            )
                        })
                        .collect();
                    for worn in worn {
                        let under = layers::covers(&worn);
                        let seen: Vec<Vec3> = faces
                            .iter()
                            .filter(|([piece, hidden], _)| {
                                (*piece == 0 || worn.contains(piece)) && hidden & under == 0
                            })
                            .flat_map(|(_, points)| points.iter().copied())
                            .collect();
                        for band in 0..BANDS {
                            let high = |k: usize| {
                                let (low, top) = (ankle + 0.10 * hips, neck - 0.10 * hips);
                                low + (top - low) * k as f32 / BANDS as f32
                            };
                            let (low, top) = (high(band), high(band + 1));
                            let middle = (low + top) / 2.0;
                            let within: Vec<_> =
                                seen.iter().filter(|p| (low..top).contains(&p.y)).collect();
                            for leg in axes {
                                let axis = if middle < leg[0].y - 0.03 {
                                    leg
                                } else {
                                    &trunk[..]
                                };
                                let c = along(axis, middle);
                                let mut covered = [false; ROUND];
                                for p in &within {
                                    let turn = (p.x - c.x).atan2(p.z - c.z) / std::f32::consts::TAU;
                                    covered[((turn + 0.5) * ROUND as f32) as usize % ROUND] = true;
                                }
                                assert!(
                                    covered == [true; ROUND],
                                    "{what} in {worn:?} at {middle}: {covered:?}"
                                );
                            }
                        }
                    }
                    let chest = neck - 0.12 * hips;
                    for (p, kind) in at.iter().zip(&kind).filter(|(_, k)| k[0] == SKIN) {
                        // Neck and face above, hands and forearms aside.
                        let arm = p[0].abs() > 0.13 * hips;
                        assert!(p[1] > chest || arm, "{what}: skin at {p:?} {kind:?}");
                        assert!(p[1] > 0.45 * hips, "{what}: skin at {p:?}");
                    }
                }
            }
        }
    }

    pub fn triangles(mesh: &Mesh) -> Vec<[usize; 3]> {
        let all: Vec<usize> = mesh.indices().expect("indices").iter().collect();
        all.as_chunks::<3>().0.to_vec()
    }

    /// How much each dye shows of the clothes always worn, from in front and behind.
    /// What lies under other cloth does not count: the levels leave out more or less of it.
    fn dyes_seen(mesh: &Mesh) -> [f32; 16] {
        const CELL: f32 = 0.012;
        const WIDE: usize = 100;
        const TALL: usize = 180;
        let (at, kind) = (points(mesh), kinds(mesh));
        // Of every cell the nearest cloth, from both sides.
        let mut seen = vec![(f32::MIN, 0u32); 2 * WIDE * TALL];
        for t in triangles(mesh) {
            let [layer, tint, piece, _] = kind[t[0]];
            if layer >= FABRICS || piece != 0 {
                continue;
            }
            let [a, b, c] =
                t.map(|i| Vec3::from(at[i]) / CELL + Vec3::new(WIDE as f32 / 2.0, 2.0, 0.0));
            let whole = (b - a).truncate().perp_dot((c - a).truncate());
            if whole.abs() < 1e-6 {
                continue;
            }
            let (low, high) = (a.min(b).min(c), a.max(b).max(c));
            for y in low.y.max(0.0) as usize..=(high.y as usize).min(TALL - 1) {
                for x in low.x.max(0.0) as usize..=(high.x as usize).min(WIDE - 1) {
                    let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                    let v = (p - a.truncate()).perp_dot((c - a).truncate()) / whole;
                    let w = (b - a).truncate().perp_dot(p - a.truncate()) / whole;
                    if v < 0.0 || w < 0.0 || v + w > 1.0 {
                        continue;
                    }
                    let z = a.z + v * (b.z - a.z) + w * (c.z - a.z);
                    for (side, near) in [(0, z), (1, -z)] {
                        let cell = &mut seen[(side * TALL + y) * WIDE + x];
                        if near > cell.0 {
                            *cell = (near, tint);
                        }
                    }
                }
            }
        }
        let mut dyes = [0.0; 16];
        for (_, tint) in seen.iter().filter(|(z, _)| *z > f32::MIN) {
            dyes[*tint as usize] += 1.0;
        }
        dyes
    }

    #[test]
    fn every_level_is_as_tall_and_as_coloured_as_the_close_one() {
        for homeland in Homeland::ALL {
            for (frame, levels) in figures(homeland) {
                let looks = levels.each_ref().map(|mesh| {
                    let (at, kind) = (points(mesh), kinds(mesh));
                    let top = at
                        .iter()
                        .zip(&kind)
                        .filter(|(_, k)| k[0] == SKIN)
                        .map(|(p, _)| p[1])
                        .fold(0.0, f32::max);
                    let low = at.iter().map(|p| p[1]).fold(f32::MAX, f32::min);
                    let dyes = dyes_seen(mesh);
                    let whole: f32 = dyes.iter().sum();
                    (top, low, dyes.map(|d| d / whole))
                });
                for (top, low, dyes) in &looks[1..] {
                    assert!((top - looks[0].0).abs() < 0.03, "{homeland}: {top} tall");
                    assert!(low.abs() < 0.03, "{homeland}: soles at {low}");
                    assert!(*top < frame.height + 0.05);
                    for (d, close) in dyes.iter().zip(looks[0].2) {
                        assert!((d - close).abs() < 0.09, "{homeland}: {d} of {close}");
                    }
                }
            }
        }
    }

    /// The soles of the boots in every motion, for every figure.
    #[test]
    fn feet_stay_on_the_ground_in_every_motion_but_running() {
        for homeland in Homeland::ALL {
            for (frame, levels) in figures(homeland) {
                let soles: Vec<(usize, Vec3)> = points(&levels[0])
                    .iter()
                    .zip(packed(&levels[0]))
                    .filter(|(p, _)| p[1] < 0.02)
                    .map(|(p, v)| (v[0] as usize & 63, Vec3::from(*p)))
                    .collect();
                assert!(soles.len() > 20);
                for clip in CLIPS {
                    if matches!(clip, Clip::Run | Clip::Play) {
                        continue;
                    }
                    for step in 0..24 {
                        let t = step as f32 / 24.0;
                        let manner = Manner::of(step, 30.0);
                        let pose = stance(clip, t, 40.0 * t, &manner);
                        let bones = solve(&frame, &Build::default(), &pose, &pose, 1.0);
                        let low = soles
                            .iter()
                            .map(|(bone, p)| skeleton::moved(&bones, *bone, *p).y)
                            .fold(f32::MAX, f32::min);
                        assert!(
                            (-0.02..0.02).contains(&low),
                            "{homeland} {clip:?} {t}: {low}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn feet_follow_the_slope() {
        let figures = figures(Homeland::Valley);
        let frame = &figures[0].0;
        let pose = stance(Clip::Stand, 0.0, 3.0, &Manner::of(1, 30.0));
        for rise in [-0.3f32, -0.1, 0.1, 0.3] {
            // Uphill to the right.
            let build = Build {
                ground: pose.foot.map(|f| f.x * frame.leg() * rise),
                slope: Vec2::new(0.0, rise.atan()),
                ..default()
            };
            let bones = solve(frame, &build, &pose, &pose, 1.0);
            for (s, ball) in [17, 21].into_iter().enumerate() {
                let rest = frame.joint[ball].with_y(0.0);
                let sole = skeleton::moved(&bones, ball, rest);
                let ground = build.ground[s] + (sole.x - pose.foot[s].x * frame.leg()) * rise;
                assert!(
                    (sole.y - ground).abs() < 0.02,
                    "{rise}: {} {ground}",
                    sole.y
                );
            }
        }
    }

    #[test]
    fn a_row_is_as_long_as_the_shader_takes_it() {
        assert_eq!(ROW_BYTES, 2 * RIGID * 48 + 80);
        assert_eq!(ROW_BYTES % 16, 0);
    }

    #[test]
    fn short_or_foreign_data_is_refused() {
        let figures = people_of(Homeland::Valley);
        assert!(read(b"KFG3").is_err());
        assert!(read(b"something else entirely").is_err());
        assert!(read(&figures[..figures.len() / 2]).is_err());
        assert!(shapes(b"KSHP").is_err());
        assert!(shapes(SHAPES).is_ok());
    }
}
