//! Development only, not committed: some dressed figures under the game's light.
//! folk LAND OUT 'name@eye@look@fov;...' - TURN,ELEVATION [body:who:age:clip:phase:x:z:yaw:size:temp:clock ...]
use bevy::anti_alias::taa::TemporalAntiAliasing;
use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::light::{
    Atmosphere, AtmosphereEnvironmentMapLight, ShadowFilteringMethod, atmosphere::ScatteringMedium,
};
use bevy::mesh::MeshTag;
use bevy::pbr::{AtmosphereSettings, ScreenSpaceAmbientOcclusion};
use bevy::prelude::*;
use bevy::render::storage::ShaderBuffer;
use bevy::render::view::screenshot::{Screenshot, save_to_disk};
use kepler_sim::Homeland;
#[allow(unused_imports)]
use kepler_view::{bridge, scans};
/// Stand-ins for what the figures' plugin wants of the game.
#[allow(dead_code)]
mod moving {
    pub use bevy::prelude::*;
    #[derive(SystemSet, Clone, Debug, PartialEq, Eq, Hash)]
    pub enum ArriveSet {
        Build,
    }
    pub fn on_arrival<M>(
        _: &mut App,
        _: impl bevy::ecs::schedule::IntoScheduleConfigs<bevy::ecs::system::ScheduleSystem, M>,
    ) {
    }
}
#[allow(dead_code, unused_imports)]
#[path = "../src/figures/mod.rs"]
mod figures;
use figures::*;

#[derive(Resource)]
struct Args(Vec<String>);

#[derive(Component)]
struct Folk(Body);

fn views(args: &Args) -> Vec<(String, Transform, f32)> {
    args.0[2]
        .split(';')
        .map(|v| {
            let f: Vec<&str> = v.split('@').collect();
            (
                f[0].into(),
                Transform::from_translation(v3(f[1])).looking_at(v3(f[2]), Vec3::Y),
                f[3].parse().unwrap(),
            )
        })
        .collect()
}

static VARS: std::sync::OnceLock<Vec<(String, String)>> = std::sync::OnceLock::new();

/// KEY=value words among the arguments.
fn var(name: &str) -> Result<String, ()> {
    VARS.get()
        .unwrap()
        .iter()
        .find(|v| v.0 == name)
        .map(|v| v.1.clone())
        .ok_or(())
}

fn v3(s: &str) -> Vec3 {
    let v: Vec<f32> = s.split(',').map(|x| x.parse().unwrap()).collect();
    Vec3::new(v[0], v[1], v[2])
}

fn main() {
    let (vars, args): (Vec<String>, Vec<String>) = std::env::args()
        .skip(1)
        .partition(|a| a.contains('=') && !a.contains(':'));
    VARS.set(
        vars.iter()
            .filter_map(|v| v.split_once('='))
            .map(|(a, b)| (a.into(), b.into()))
            .collect(),
    )
    .unwrap();
    App::new()
        .add_plugins(
            DefaultPlugins
                .set(kepler_view::scans::asset_plugin())
                .set(WindowPlugin {
                    primary_window: Some(Window {
                        resolution: (
                            var("W").map_or(1000, |w| w.parse().unwrap()),
                            var("H").map_or(800, |w| w.parse().unwrap()),
                        )
                            .into(),
                        ..default()
                    }),
                    ..default()
                }),
        )
        .add_plugins((
            kepler_view::figures::MaterialOnly,
            MaterialPlugin::<Skin>::default(),
        ))
        .insert_resource(Args(args))
        .add_systems(Startup, setup)
        .add_systems(Update, shoot)
        .run();
}

fn setup(
    mut commands: Commands,
    args: Res<Args>,
    server: Res<AssetServer>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<Skin>>,
    mut plain: ResMut<Assets<StandardMaterial>>,
    mut buffers: ResMut<Assets<ShaderBuffer>>,
    mut media: ResMut<Assets<ScatteringMedium>>,
) {
    let land = Homeland::ALL
        .into_iter()
        .find(|h| h.to_string() == args.0[0])
        .unwrap();
    let images = pictures(land, &server);
    commands.insert_resource(Wait(images.to_vec()));
    let figures = Figures::new(land, &mut meshes, &mut materials, &mut buffers, images).unwrap();
    let air = Atmosphere::earth(media.add(ScatteringMedium::default()));
    let centre = -Vec3::Y * air.inner_radius;
    commands.spawn((
        Transform::from_translation(centre),
        GlobalTransform::from_translation(centre),
        air,
    ));
    let sun: Vec<f32> = args.0[4].split(',').map(|x| x.parse().unwrap()).collect();
    commands.spawn((
        DirectionalLight {
            shadow_maps_enabled: true,
            illuminance: 100_000.0,
            shadow_normal_bias: 1.2,
            ..default()
        },
        bevy::light::CascadeShadowConfigBuilder {
            maximum_distance: 40.0,
            first_cascade_far_bound: 6.0,
            ..default()
        }
        .build(),
        Transform::from_rotation(
            Quat::from_rotation_y(sun[0].to_radians())
                * Quat::from_rotation_x(-sun[1].to_radians()),
        ),
    ));
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection {
            near: 0.1,
            far: 1000.0,
            fov: var("FOV").map_or(0.65, |f| f.parse().unwrap()),
            ..default()
        }),
        Msaa::Off,
        (
            TemporalAntiAliasing::default(),
            ScreenSpaceAmbientOcclusion::default(),
            ShadowFilteringMethod::Temporal,
        ),
        AtmosphereSettings::default(),
        AtmosphereEnvironmentMapLight::default(),
        Exposure {
            ev100: var("EV").map_or(13.0, |f| f.parse().unwrap()),
        },
        Tonemapping::AgX,
        views(&args)[0].1,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Plane3d::default().mesh().size(300.0, 300.0))),
        MeshMaterial3d(plain.add(StandardMaterial {
            base_color: Color::srgb(0.36, 0.36, 0.27),
            perceptual_roughness: 1.0,
            ..default()
        })),
        Transform::default(),
    ));
    let eye = views(&args)[0].1.translation;
    let mut rows = Vec::new();
    for spec in &args.0[5..] {
        let f: Vec<&str> = spec.split(':').collect();
        let n = |i: usize| f[i].parse::<f32>().unwrap();
        let body = [
            Body::Man,
            Body::Woman,
            Body::Grandfather,
            Body::Grandmother,
            Body::Boy,
            Body::Girl,
        ][n(0) as usize];
        let who = n(1) as u32;
        let age = n(2);
        let clip = CLIPS
            .into_iter()
            .find(|c| format!("{c:?}") == f[3])
            .expect("clip");
        let need = Need {
            temperature_c: n(9),
            wealth: chance(who, 1),
            rain: var("RAIN").is_ok(),
            ..default()
        };
        let dress = Dress::of(land, body, who, [None; 2], age, &need);
        let manner = Manner::of(who, age);
        let pose = stance(clip, n(4), n(10), &manner);
        let at = Vec3::new(n(5), 0.0, n(6));
        let turn = Quat::from_rotation_y(n(7).to_radians());
        let size = n(8);
        let way = turn.inverse() * (eye - at - Vec3::Y * 1.58 * size);
        let g = Vec2::new((-way.x).atan2(-way.z), way.y.atan2(way.x.hypot(way.z)));
        let g = if var("AWAY").is_ok() { Vec2::ZERO } else { g };
        let build = Build {
            gaze: g,
            eyes: g,
            heed: clip.heed(),
            head: size.powf(-0.55),
            ..default()
        };
        let bones = solve(figures.frame(body), &build, &pose, &pose, 1.0);
        let mut life = Life {
            now: bones,
            before: bones,
            wet: if var("RAIN").is_ok() { 0.8 } else { 0.0 },
            mud: 0.3,
            ..default()
        };
        life.does[GRIP[0] - BLINK] = pose.grip[0];
        life.does[GRIP[1] - BLINK] = pose.grip[1];
        life.does[SMILE - BLINK] = 0.35 * chance(who, 72);
        life.does[SPEAK - BLINK] = if clip == Clip::Talk { 0.3 } else { 0.0 };
        life.does[BLINK - BLINK] = var("SHUT").map_or(0.14, |f| f.parse().unwrap());
        life.does[SQUINT - BLINK] = 0.15;
        let place = Transform {
            translation: at,
            rotation: turn,
            scale: Vec3::splat(size),
        };
        let far = var("FAR").map_or(at.distance(eye), |f| f.parse().unwrap());
        let tag = MeshTag::new(rows.len() as u32);
        commands.spawn((
            Folk(body),
            Mesh3d(figures.mesh(body, far).clone()),
            MeshMaterial3d(figures.material.clone()),
            tag.clone(),
            place,
            bevy::camera::visibility::NoFrustumCulling,
        ));
        if let Some(p) = clip.prop() {
            commands.spawn((
                Mesh3d(figures.props[p].clone()),
                MeshMaterial3d(figures.material.clone()),
                tag,
                place,
                bevy::camera::visibility::NoFrustumCulling,
            ));
        }
        println!(
            "{body:?} {who} wears {:?}",
            (0..21)
                .filter(|i| dress.worn >> i & 1 == 1)
                .collect::<Vec<_>>()
        );
        rows.push(row(&dress, &life));
    }
    figures.show(&mut buffers, &rows);
    commands.insert_resource(figures);
}

#[derive(Resource)]
struct Wait(Vec<Handle<Image>>);

fn shoot(
    mut commands: Commands,
    args: Res<Args>,
    wait: Res<Wait>,
    server: Res<AssetServer>,
    mut n: Local<u32>,
    mut shaders: ResMut<Assets<Shader>>,
    mut held: Local<Option<Handle<Shader>>>,
    figures: Res<Figures>,
    time: Res<Time<Real>>,
    mut since: Local<Option<f32>>,
    camera: Single<(&mut Transform, &mut Projection), (With<Camera3d>, Without<Folk>)>,
    mut people: Query<(&Folk, &Transform, &mut Mesh3d)>,
    mut exit: MessageWriter<AppExit>,
) {
    let mut camera = camera.into_inner();
    const PATH: &str = "embedded://kepler_view/figures/figures.wesl";
    let shader = held.get_or_insert_with(|| server.load(PATH));
    if !server.is_loaded_with_dependencies(&*shader) {
        return;
    }
    if since.is_none() {
        *since = Some(f32::MAX);
        // The one on disk, so that it can be tried without building anything.
        let text = std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/src/figures/figures.wesl"
        ))
        .unwrap();
        shaders
            .insert(shader.id(), Shader::from_wesl(text, PATH))
            .unwrap();
    }
    if !wait.0.iter().all(|h| server.is_loaded_with_dependencies(h)) {
        return;
    }
    let now = time.elapsed_secs();
    if *since == Some(f32::MAX) {
        *since = Some(now);
    }
    // Time for the pipelines to be built.
    if now < *since.get_or_insert(now) + var("WARM").map_or(30.0, |f| f.parse().unwrap()) {
        return;
    }
    *n += 1;
    let each = var("FRAMES").map_or(14, |f| f.parse().unwrap());
    let all = views(&args);
    let (view, frame) = ((*n - 1) as usize / each, (*n - 1) as usize % each);
    let file = |name: &str| format!("{}_{name}.png", args.0[1].trim_end_matches(".png"));
    if view > all.len() + 60
        || view > all.len()
            && all
                .iter()
                .all(|v| std::path::Path::new(&file(&v.0)).exists())
    {
        exit.write(AppExit::Success);
        return;
    }
    if view >= all.len() {
        return;
    }
    if frame == 0 {
        let (_, stands, fov) = &all[view];
        *camera.0 = *stands;
        if let Projection::Perspective(p) = &mut *camera.1 {
            p.fov = *fov;
        }
        for (folk, at, mut mesh) in &mut people {
            let far = var("FAR").map_or(at.translation.distance(stands.translation), |f| {
                f.parse().unwrap()
            });
            mesh.0 = figures.mesh(folk.0, far).clone();
        }
    }
    if frame == each - 1 {
        commands
            .spawn(Screenshot::primary_window())
            .observe(save_to_disk(format!(
                "{}_{}.png",
                args.0[1].trim_end_matches(".png"),
                all[view].0
            )));
    }
}
