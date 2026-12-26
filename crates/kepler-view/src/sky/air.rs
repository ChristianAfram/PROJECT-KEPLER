//! The two full-screen passes of `air.wesl` and the pictures they read.
//!
//! `air_pass` runs before temporal anti-aliasing (clouds, stars, cloud shadows,
//! haze, mist), `rain_pass` after it. Both read the colour so far, the depth of
//! the frame and [`Air`], which `super` fills from the sim every frame.

use bevy::asset::{RenderAssetUsages, embedded_asset, load_embedded_asset};
use bevy::core_pipeline::schedule::Core3d;
use bevy::core_pipeline::{Core3dSystems, FullscreenShader};
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_3d, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use bevy::render::{RenderApp, RenderStartup};

use super::noise;
use crate::bridge::Phase;
use crate::quality::Setting;

/// Lamps that glow in rain and mist at most, as in `air.wesl`.
pub const LAMPS: usize = 8;

/// What the shader is told, in the order of `air.wesl`.
#[derive(Component, Clone, Copy, Default, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
pub struct Air {
    pub eye: Vec4,
    pub forward: Vec4,
    pub right: Vec4,
    pub up: Vec4,
    pub sun: Vec4,
    pub sunlit: Vec4,
    pub above: Vec4,
    pub below: Vec4,
    pub haze: Vec4,
    pub glow: Vec4,
    pub mist: Vec4,
    pub drift: Vec4,
    pub weather: Vec4,
    pub march: Vec4,
    /// Lamps whose light hangs in wet air: where, and how far it goes.
    pub lamps: [Vec4; LAMPS],
    pub lamplight: [Vec4; LAMPS],
}

/// How finely the clouds are marched.
fn march(setting: Res<Setting>, mut airs: Query<&mut Air>) {
    let levers = setting.levers();
    for mut air in &mut airs {
        air.march.x = levers.cloud_steps as f32;
        air.march.y = levers.light_steps as f32;
    }
}

#[derive(Resource, Clone)]
pub struct Pictures {
    cloud_map: Handle<Image>,
    billows: Handle<Image>,
}

impl ExtractResource<RenderApp> for Pictures {
    type Source = Self;

    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

fn picture(size: usize, depth: usize, format: TextureFormat, texels: Vec<u8>) -> Image {
    let dimension = if depth > 1 {
        TextureDimension::D3
    } else {
        TextureDimension::D2
    };
    let mut image = Image::new(
        Extent3d {
            width: size as u32,
            height: size as u32,
            depth_or_array_layers: depth as u32,
        },
        dimension,
        texels,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    image.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: ImageAddressMode::Repeat,
        address_mode_v: ImageAddressMode::Repeat,
        address_mode_w: ImageAddressMode::Repeat,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    image
}

fn make_pictures(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let map = picture(
        noise::MAP_SIZE,
        1,
        TextureFormat::Rg8Unorm,
        noise::cloud_map(),
    );
    let billows = picture(
        noise::BILLOW_SIZE,
        noise::BILLOW_SIZE,
        TextureFormat::R8Unorm,
        noise::billows(),
    );
    commands.insert_resource(Pictures {
        cloud_map: images.add(map),
        billows: images.add(billows),
    });
}

#[derive(Resource)]
struct Pipelines {
    layout: BindGroupLayoutDescriptor,
    clamped: Sampler,
    repeat: Sampler,
    air: CachedRenderPipelineId,
    rain: CachedRenderPipelineId,
}

fn init_pipelines(
    mut commands: Commands,
    device: Res<RenderDevice>,
    server: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let layout = BindGroupLayoutDescriptor::new(
        "air_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                texture_depth_2d(),
                uniform_buffer::<Air>(true),
                texture_2d(TextureSampleType::Float { filterable: true }),
                sampler(SamplerBindingType::Filtering),
                texture_3d(TextureSampleType::Float { filterable: true }),
            ),
        ),
    );
    let clamped = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let repeat = device.create_sampler(&SamplerDescriptor {
        address_mode_u: AddressMode::Repeat,
        address_mode_v: AddressMode::Repeat,
        address_mode_w: AddressMode::Repeat,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let shader = load_embedded_asset!(server.as_ref(), "air.wesl");
    let pipeline = |label: &'static str, entry: &'static str| {
        cache.queue_render_pipeline(RenderPipelineDescriptor {
            label: Some(label.into()),
            layout: vec![layout.clone()],
            vertex: fullscreen.to_vertex_state(),
            fragment: Some(FragmentState {
                shader: shader.clone(),
                entry_point: Some(entry.into()),
                targets: vec![Some(ColorTargetState {
                    format: TextureFormat::Rgba16Float,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                ..default()
            }),
            ..default()
        })
    };
    let (air, rain) = (
        pipeline("air_pipeline", "air_pass"),
        pipeline("rain_pipeline", "rain_pass"),
    );
    commands.insert_resource(Pipelines {
        layout,
        clamped,
        repeat,
        air,
        rain,
    });
}

#[derive(Clone, Copy)]
enum Pass {
    Air,
    Rain,
}

pub(crate) type Camera = (
    &'static ViewTarget,
    &'static ViewDepthStencilTexture,
    &'static Air,
    &'static DynamicUniformIndex<Air>,
);

/// What one pass needs of the render world.
#[derive(bevy::ecs::system::SystemParam)]
pub(crate) struct Shared<'w> {
    pipelines: Option<Res<'w, Pipelines>>,
    cache: Res<'w, PipelineCache>,
    uniforms: Res<'w, ComponentUniforms<Air>>,
    pictures: Option<Res<'w, Pictures>>,
    images: Res<'w, RenderAssets<GpuImage>>,
}

fn draw(pass: Pass, view: ViewQuery<Camera>, shared: Shared, mut ctx: RenderContext) {
    let (target, depth, air, index) = view.into_inner();
    // No rain, no pass.
    if matches!(pass, Pass::Rain) && air.weather.x <= 0.0 {
        return;
    }
    let (Some(pipelines), Some(pictures), Some(uniform)) = (
        shared.pipelines,
        shared.pictures,
        shared.uniforms.uniforms().binding(),
    ) else {
        return;
    };
    let (Some(cloud_map), Some(billows), Some(depth_view)) = (
        shared.images.get(&pictures.cloud_map),
        shared.images.get(&pictures.billows),
        depth.attachment.depth_stencil_views().depth_only_view(),
    ) else {
        return;
    };
    let id = match pass {
        Pass::Air => pipelines.air,
        Pass::Rain => pipelines.rain,
    };
    let Some(pipeline) = shared.cache.get_render_pipeline(id) else {
        return;
    };
    let write = target.post_process_write();
    let group = ctx.render_device().create_bind_group(
        "air_bind_group",
        &shared.cache.get_bind_group_layout(&pipelines.layout),
        &BindGroupEntries::sequential((
            write.source,
            &pipelines.clamped,
            depth_view,
            uniform,
            &cloud_map.texture_view,
            &pipelines.repeat,
            &billows.texture_view,
        )),
    );
    let diagnostics = ctx.diagnostic_recorder();
    let mut render_pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("air_pass"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: write.destination,
                depth_slice: None,
                resolve_target: None,
                ops: Operations::default(),
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
            multiview_mask: None,
        });
    // Timed for the quality governor, as Bevy's own passes are.
    let name = match pass {
        Pass::Air => "air",
        Pass::Rain => "rain",
    };
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.pass_span(&mut render_pass, name);
    render_pass.set_pipeline(pipeline);
    render_pass.set_bind_group(0, &group, &[index.index()]);
    render_pass.draw(0..3, 0..1);
    span.end(&mut render_pass);
}

pub(crate) fn air_pass(view: ViewQuery<Camera>, shared: Shared, ctx: RenderContext) {
    draw(Pass::Air, view, shared, ctx);
}

fn rain_pass(view: ViewQuery<Camera>, shared: Shared, ctx: RenderContext) {
    draw(Pass::Rain, view, shared, ctx);
}

pub struct AirPlugin;

impl Plugin for AirPlugin {
    fn build(&self, app: &mut App) {
        embedded_asset!(app, "air.wesl");
        app.add_plugins((
            ExtractComponentPlugin::<Air>::default(),
            UniformComponentPlugin::<Air>::default(),
            ExtractResourcePlugin::<Pictures>::default(),
        ))
        .add_systems(Startup, make_pictures)
        .add_systems(Update, march.in_set(Phase::Show));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, init_pipelines)
            .add_systems(
                Core3d,
                (
                    air_pass.before(bevy::anti_alias::taa::temporal_anti_alias),
                    rain_pass.after(bevy::anti_alias::taa::temporal_anti_alias),
                )
                    .in_set(Core3dSystems::EarlyPostProcess),
            );
    }
}
