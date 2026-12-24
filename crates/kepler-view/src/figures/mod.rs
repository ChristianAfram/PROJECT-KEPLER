//! Figures: the bodies, clothes and motions of a people, made by
//! `scripts/people.py`, and the material that poses and dresses them.
//!
//! Every resident shares the same few meshes and one material. What tells them
//! apart is their row in a storage buffer: figure, motion, where they are in it
//! and the colours they wear. The row's number is the entity's `MeshTag`. The
//! vertex shader poses the mesh, in the picture and in the shadows alike.
//!
//! A people is one folder of assets, chosen by the homeland. All have the same
//! bodies, motions and layers; what differs is build, skin and clothes.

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

/// Bodies and motions of a homeland's people.
fn people_of(homeland: Homeland) -> [&'static [u8]; 2] {
    macro_rules! people {
        ($name:literal) => {
            [
                include_bytes!(concat!("../../assets/people/", $name, "/figures.bin")),
                include_bytes!(concat!("../../assets/people/", $name, "/motions.bin")),
            ]
        };
    }
    match homeland {
        Homeland::Valley => people!("valley"),
        Homeland::Desert => people!("desert"),
        Homeland::Woods => people!("woods"),
        Homeland::Snow => people!("snow"),
    }
}

/// Levels of detail, and the camera distance up to which each is shown, metres.
pub const LEVELS: usize = 3;
const LEVEL_UP_TO: [f32; LEVELS - 1] = [22.0, 70.0];
/// The bones of the figures and one for the thing they hold.
const BONES: usize = 23;
const FRAMES: usize = 32;

/// The motions, in the order of `CLIPS` in `scripts/people.py`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Clip {
    Stand,
    Talk,
    Walk,
    Run,
    Hoe,
    Chop,
    Hammer,
    Sit,
    Play,
    Weak,
}
const CLIPS: usize = 10;

impl Clip {
    /// Seconds one round takes, for motions that stay in place.
    pub fn seconds(self) -> f32 {
        match self {
            Clip::Stand => 9.0,
            Clip::Talk => 5.0,
            Clip::Hoe => 2.6,
            Clip::Chop => 2.9,
            Clip::Hammer => 1.2,
            Clip::Sit => 11.0,
            Clip::Play => 0.8,
            Clip::Walk | Clip::Run | Clip::Weak => 1.0,
        }
    }

    /// Metres of ground one round covers, for a figure of true size. As
    /// `STRIDE` in the script, times the legs of a grown figure.
    pub fn stride(self) -> Option<f32> {
        match self {
            Clip::Walk => Some(1.3),
            Clip::Run => Some(2.3),
            Clip::Weak => Some(0.7),
            _ => None,
        }
    }

    /// Which of [`Figures::props`] belongs to it.
    pub fn prop(self) -> Option<usize> {
        match self {
            Clip::Hoe => Some(0),
            Clip::Chop => Some(1),
            Clip::Hammer => Some(2),
            Clip::Sit => Some(3),
            _ => None,
        }
    }
}

/// The figures every people has, in the order of the script.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Body {
    Farmer,
    Woodcutter,
    Crafter,
    Farmwife,
    Maid,
    Weaver,
    Grandfather,
    Grandmother,
    Boy,
    Girl,
}
const BODIES: usize = 10;

/// A pose: how far through a motion, 0..1, and what it comes out of.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moment {
    pub clip: Clip,
    pub phase: f32,
    pub from: Clip,
    pub from_phase: f32,
    /// 0 is all `from`, 1 all `clip`.
    pub mix: f32,
}

impl Moment {
    pub fn new(clip: Clip, phase: f32) -> Self {
        Self {
            clip,
            phase,
            from: clip,
            from_phase: phase,
            mix: 1.0,
        }
    }

    fn words(&self) -> [u32; 5] {
        [
            self.clip as u32,
            self.phase.to_bits(),
            self.from as u32,
            self.from_phase.to_bits(),
            self.mix.to_bits(),
        ]
    }
}

/// What somebody wears and how well they are.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dress {
    pub body: Body,
    pub coat: Color,
    pub lower: Color,
    pub hat: Color,
    pub hair: Color,
    /// 0 is well fed, 1 starving: colour leaves the skin.
    pub pale: f32,
}

/// One person as the shader reads them; see `Row` in `figures.wesl`.
pub type Row = [u32; 16];

pub fn row(dress: &Dress, now: &Moment, before: &Moment) -> Row {
    let packed = |colour: Color, extra: f32| {
        // Square roots keep the dark tones apart in eight bits.
        let c = colour.to_linear().to_vec3().max(Vec3::ZERO).map(f32::sqrt);
        let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        u32::from_le_bytes([byte(c.x), byte(c.y), byte(c.z), byte(extra)])
    };
    let [a, b, c, d, e] = now.words();
    let [f, g, h, i, j] = before.words();
    [
        a,
        b,
        c,
        d,
        e,
        f,
        g,
        h,
        i,
        j,
        dress.body as u32,
        packed(dress.coat, dress.pale),
        packed(dress.lower, 0.0),
        packed(dress.hat, 0.0),
        packed(dress.hair, 0.0),
        0,
    ]
}

#[derive(Asset, AsBindGroup, TypePath, Clone, Debug)]
pub struct Posed {
    #[storage(100, read_only)]
    motions: Handle<ShaderBuffer>,
    #[storage(101, read_only)]
    people: Handle<ShaderBuffer>,
    #[texture(102, dimension = "2d_array")]
    #[sampler(103)]
    colour: Handle<Image>,
    #[texture(104, dimension = "2d_array")]
    normal: Handle<Image>,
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
    /// Hoe, axe, hammer, stool.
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
        [colour, normal]: [Handle<Image>; 2],
    ) -> Result<Self, String> {
        let [figures, motions] = people_of(homeland);
        let (bodies, props) = read(figures)?;
        let wanted = BODIES * CLIPS * FRAMES * BONES * 24;
        if motions.len() != wanted {
            return Err(format!("motions.bin should have {wanted} bytes"));
        }
        let motions: Vec<u32> = motions
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        let motions = ShaderBuffer::new(motions, RenderAssetUsages::RENDER_WORLD);
        let people = buffers.add(ShaderBuffer::new(
            vec![Row::default(); 64],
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
                motions: buffers.add(motions),
                people: people.clone(),
                colour,
                normal,
            },
        });
        Ok(Self {
            bodies: bodies
                .into_iter()
                .map(|levels| levels.map(|mesh| meshes.add(mesh)))
                .collect(),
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

    /// Hand everybody's row to the graphics card.
    pub fn show(&self, buffers: &mut Assets<ShaderBuffer>, rows: &[Row]) {
        let Some(mut buffer) = buffers.get_mut(&self.people) else {
            return;
        };
        // Sizes in powers of two, so that the buffer is seldom a new one.
        let room = rows.len().next_power_of_two().max(64);
        buffer.clear();
        buffer.extend_from_slice(rows);
        buffer.resize((room * size_of::<Row>()) as u64);
    }
}

struct Reader<'a>(&'a [u8]);

impl<'a> Reader<'a> {
    fn take(&mut self, bytes: usize) -> Result<&'a [u8], String> {
        let (head, rest) = self
            .0
            .split_at_checked(bytes)
            .ok_or("figures.bin is too short")?;
        self.0 = rest;
        Ok(head)
    }

    fn number(&mut self) -> Result<usize, String> {
        let bytes = self.take(4)?;
        Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]) as usize)
    }

    /// Bones and weights travel in the vertex colour, because that is the one
    /// free attribute that every pass has: x is four bones of five bits, y the
    /// first three weights of eight bits, z the shading in the folds.
    fn mesh(&mut self) -> Result<Mesh, String> {
        const VERTEX: usize = 44;
        let (vertices, indices) = (self.number()?, self.number()?);
        let float = |b: &[u8], i: usize| f32::from_le_bytes([b[i], b[i + 1], b[i + 2], b[i + 3]]);
        let (mut at, mut normal, mut uv, mut kind, mut packed) =
            (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        for v in self.take(vertices * VERTEX)?.as_chunks::<VERTEX>().0 {
            at.push([float(v, 0), float(v, 4), float(v, 8)]);
            normal.push([float(v, 12), float(v, 16), float(v, 20)]);
            uv.push([float(v, 24), float(v, 28)]);
            kind.push([f32::from(v[32]), f32::from(v[33])]);
            let bones = v[36..40]
                .iter()
                .rev()
                .fold(0u32, |a, b| a * 32 + u32::from(*b));
            let weights = v[40..43]
                .iter()
                .rev()
                .fold(0u32, |a, b| a * 256 + u32::from(*b));
            // Both stay below 2^24 and so are exact.
            packed.push([bones as f32, weights as f32, f32::from(v[34]) / 255.0, 1.0]);
        }
        let indices: Vec<u32> = self
            .take(indices * 4)?
            .as_chunks::<4>()
            .0
            .iter()
            .map(|b| u32::from_le_bytes(*b))
            .collect();
        Ok(Mesh::new(
            PrimitiveTopology::TriangleList,
            RenderAssetUsages::RENDER_WORLD,
        )
        .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, at)
        .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normal)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv)
        .with_inserted_attribute(Mesh::ATTRIBUTE_UV_1, kind)
        .with_inserted_attribute(Mesh::ATTRIBUTE_COLOR, packed)
        .with_inserted_indices(Indices::U32(indices)))
    }
}

type Meshes = (Vec<[Mesh; LEVELS]>, Vec<Mesh>);

fn read(bytes: &[u8]) -> Result<Meshes, String> {
    let mut from = Reader(bytes);
    if from.take(4)? != b"KFIG" {
        return Err("figures.bin is something else".into());
    }
    for (what, wanted) in [
        ("figures", BODIES),
        ("levels", LEVELS),
        ("bones", BONES),
        ("clips", CLIPS),
        ("frames", FRAMES),
    ] {
        let found = from.number()?;
        if found != wanted {
            return Err(format!("figures.bin has {found} {what}, not {wanted}"));
        }
    }
    let bodies = (0..BODIES)
        .map(|_| Ok([from.mesh()?, from.mesh()?, from.mesh()?]))
        .collect::<Result<_, String>>()?;
    let props = (0..from.number()?)
        .map(|_| from.mesh())
        .collect::<Result<_, _>>()?;
    Ok((bodies, props))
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
    let images = ["people_colour", "people_normal"].map(|name| {
        let image = server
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
            .load(format!("people/{homeland}/{name}.ktx2"));
        scans.await_image(&image);
        image
    });
    commands.insert_resource(Figures::new(
        homeland,
        &mut meshes,
        &mut materials,
        &mut buffers,
        images,
    )?);
    Ok(())
}

pub struct FiguresPlugin;

impl Plugin for FiguresPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "figures.wesl");
        app.add_plugins(MaterialPlugin::<Skin>::default());
        on_arrival(app, load.in_set(ArriveSet::Build));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_figures_on_disk_are_complete_and_get_coarser() {
        for homeland in Homeland::ALL {
            let (bodies, props) = read(people_of(homeland)[0]).expect("figures.bin");
            assert_eq!((bodies.len(), props.len()), (BODIES, 4));
            for levels in &bodies {
                let count = levels
                    .each_ref()
                    .map(|m| m.indices().map_or(0, |i| i.len() / 3));
                assert!(count[0] < 12_000 && count[2] > 200, "{homeland} {count:?}");
                assert!(
                    count[0] > 2 * count[1] && count[1] > 2 * count[2],
                    "{homeland} {count:?}"
                );
            }
        }
    }

    #[test]
    fn feet_stay_on_the_ground_in_every_motion_but_play() {
        for homeland in Homeland::ALL {
            soles_touch(people_of(homeland)[1]);
        }
    }

    fn soles_touch(motions: &[u8]) {
        // The balls of the feet, through one round of the walk.
        let half = |i: usize| {
            let bits = u16::from_le_bytes([motions[2 * i], motions[2 * i + 1]]);
            let sign = if bits & 0x8000 == 0 { 1.0 } else { -1.0 };
            let (exponent, rest) = (i32::from(bits >> 10 & 31), f32::from(bits & 1023));
            let size = match exponent {
                0 => rest / 1024.0 * 2f32.powi(-14),
                _ => (1.0 + rest / 1024.0) * 2f32.powi(exponent - 15),
            };
            sign * size
        };
        const BALLS: [usize; 2] = [17, 21];
        for clip in (0..CLIPS).filter(|c| *c != Clip::Play as usize && *c != Clip::Run as usize) {
            for frame in 0..FRAMES {
                let lowest = BALLS
                    .map(|bone| {
                        let i = ((clip * FRAMES + frame) * BONES + bone) * 12 + 4;
                        // A point 3 cm up, 14 cm ahead of the ankle, 10 cm out.
                        let point = [0.1, 0.03, -0.14, 1.0];
                        (0..4).map(|k| half(i + k) * point[k]).sum::<f32>()
                    })
                    .into_iter()
                    .fold(f32::MAX, f32::min);
                assert!(
                    (-0.03..0.09).contains(&lowest),
                    "clip {clip} frame {frame}: {lowest}"
                );
            }
        }
    }

    #[test]
    fn short_or_foreign_data_is_refused() {
        let [figures, _] = people_of(Homeland::Valley);
        assert!(read(b"KFIG").is_err());
        assert!(read(b"something else entirely").is_err());
        assert!(read(&figures[..figures.len() / 2]).is_err());
    }
}
