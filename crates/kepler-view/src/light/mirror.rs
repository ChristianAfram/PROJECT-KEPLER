//! The mirror pass: what wet ground, still water and window panes show of the
//! picture itself, where the lighting could only give them the sky.
//!
//! One full-screen pass between the drawing of the land and the air. A dull
//! pixel costs two texture reads; a shining one follows a ray over the depth of
//! the picture. Materials say how much they mirror with `gloss.wesl`. What the
//! picture does not show stays the sky of `super`.

use bevy::asset::{embedded_asset, load_embedded_asset};
use bevy::camera::Exposure;
use bevy::core_pipeline::prepass::ViewPrepassTextures;
use bevy::core_pipeline::schedule::Core3d;
use bevy::core_pipeline::{Core3dSystems, FullscreenShader};
use bevy::diagnostic::FrameCount;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::extract_component::{
    ComponentUniforms, DynamicUniformIndex, ExtractComponent, ExtractComponentPlugin,
    UniformComponentPlugin,
};
use bevy::render::extract_resource::{ExtractResource, ExtractResourcePlugin};
use bevy::render::render_asset::RenderAssets;
use bevy::render::render_resource::binding_types::{
    sampler, texture_2d, texture_cube, texture_depth_2d, uniform_buffer,
};
use bevy::render::render_resource::*;
use bevy::render::renderer::{RenderContext, RenderDevice, ViewQuery};
use bevy::render::texture::GpuImage;
use bevy::render::view::{ViewDepthStencilTexture, ViewTarget};
use bevy::render::{RenderApp, RenderStartup};
use bevy::shader::load_shader_library;

use crate::bridge::Phase;
use crate::camera::MainCamera;
use crate::quality::Setting;

/// The cube picture of the sky, see `super`.
#[derive(Resource, Clone, Default)]
pub(super) struct Sky {
    pub cube: Handle<Image>,
    /// What it is multiplied by to keep step with the day.
    pub strength: f32,
    /// How wet the land is, 0..=1.
    pub wet: f32,
}

impl ExtractResource<RenderApp> for Sky {
    type Source = Self;

    fn extract_resource(source: &Self::Source) -> Self {
        source.clone()
    }
}

/// What the shader is told, in the order of `mirror.wesl`.
#[derive(Component, Clone, Copy, Default, ExtractComponent, ShaderType)]
#[extract_app(RenderApp)]
struct Mirror {
    eye: Vec4,
    forward: Vec4,
    right: Vec4,
    up: Vec4,
}

fn aim(
    mut commands: Commands,
    setting: Res<Setting>,
    frame: Res<FrameCount>,
    sky: Res<Sky>,
    camera: Single<(Entity, &Transform, &Projection, &Exposure), With<MainCamera>>,
) {
    let (camera, eye, projection, exposure) = camera.into_inner();
    // Nothing that is dry mirrors anything here, and then there is no pass.
    let steps = if sky.wet > 0.0 {
        setting.levers().mirror_steps
    } else {
        0
    };
    let Projection::Perspective(lens) = projection else {
        return;
    };
    if steps == 0 {
        commands.entity(camera).remove::<Mirror>();
        return;
    }
    let tan_up = (lens.fov * 0.5).tan();
    let brightness = exposure.exposure() * sky.strength;
    commands.entity(camera).insert(Mirror {
        eye: eye.translation.extend(lens.near),
        forward: eye.forward().extend((frame.0 % 64) as f32),
        right: (*eye.right() * tan_up * lens.aspect_ratio).extend(steps as f32),
        up: (*eye.up() * tan_up).extend(brightness),
    });
}

#[derive(Resource)]
struct Pipeline {
    layout: BindGroupLayoutDescriptor,
    clamped: Sampler,
    id: CachedRenderPipelineId,
}

fn init_pipeline(
    mut commands: Commands,
    device: Res<RenderDevice>,
    server: Res<AssetServer>,
    fullscreen: Res<FullscreenShader>,
    cache: Res<PipelineCache>,
) {
    let filtered = TextureSampleType::Float { filterable: true };
    let layout = BindGroupLayoutDescriptor::new(
        "mirror_layout",
        &BindGroupLayoutEntries::sequential(
            ShaderStages::FRAGMENT,
            (
                texture_2d(filtered),
                sampler(SamplerBindingType::Filtering),
                texture_depth_2d(),
                texture_2d(filtered),
                texture_cube(filtered),
                uniform_buffer::<Mirror>(true),
            ),
        ),
    );
    let clamped = device.create_sampler(&SamplerDescriptor {
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        ..default()
    });
    let id = cache.queue_render_pipeline(RenderPipelineDescriptor {
        label: Some("mirror_pipeline".into()),
        layout: vec![layout.clone()],
        vertex: fullscreen.to_vertex_state(),
        fragment: Some(FragmentState {
            shader: load_embedded_asset!(server.as_ref(), "mirror.wesl"),
            targets: vec![Some(ColorTargetState {
                format: TextureFormat::Rgba16Float,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            ..default()
        }),
        ..default()
    });
    commands.insert_resource(Pipeline {
        layout,
        clamped,
        id,
    });
}

type Camera = (
    &'static ViewTarget,
    &'static ViewDepthStencilTexture,
    &'static ViewPrepassTextures,
    &'static DynamicUniformIndex<Mirror>,
);

fn mirror_pass(
    view: ViewQuery<Camera>,
    pipeline: Option<Res<Pipeline>>,
    cache: Res<PipelineCache>,
    uniforms: Res<ComponentUniforms<Mirror>>,
    sky: Option<Res<Sky>>,
    images: Res<RenderAssets<GpuImage>>,
    mut ctx: RenderContext,
) {
    let (target, depth, prepass, index) = view.into_inner();
    let (Some(pipeline), Some(sky), Some(uniform)) = (pipeline, sky, uniforms.uniforms().binding())
    else {
        return;
    };
    let (Some(ready), Some(cube), Some(depth_view), Some(normals)) = (
        cache.get_render_pipeline(pipeline.id),
        images.get(&sky.cube),
        depth.attachment.depth_stencil_views().depth_only_view(),
        prepass.normal_view(),
    ) else {
        return;
    };
    let write = target.post_process_write();
    let group = ctx.render_device().create_bind_group(
        "mirror_bind_group",
        &cache.get_bind_group_layout(&pipeline.layout),
        &BindGroupEntries::sequential((
            write.source,
            &pipeline.clamped,
            depth_view,
            normals,
            &cube.texture_view,
            uniform,
        )),
    );
    let diagnostics = ctx.diagnostic_recorder();
    let mut pass = ctx
        .command_encoder()
        .begin_render_pass(&RenderPassDescriptor {
            label: Some("mirror_pass"),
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
    let diagnostics = diagnostics.as_deref();
    let span = diagnostics.pass_span(&mut pass, "mirror");
    pass.set_pipeline(ready);
    pass.set_bind_group(0, &group, &[index.index()]);
    pass.draw(0..3, 0..1);
    span.end(&mut pass);
}

pub(super) struct MirrorPlugin;

impl Plugin for MirrorPlugin {
    fn build(&self, app: &mut App) {
        load_shader_library!(app, "gloss.wesl");
        load_shader_library!(app, "across.wesl");
        load_shader_library!(app, "contact.wesl");
        embedded_asset!(app, "mirror.wesl");
        app.init_resource::<Sky>()
            .add_plugins((
                ExtractComponentPlugin::<Mirror>::default(),
                UniformComponentPlugin::<Mirror>::default(),
                ExtractResourcePlugin::<Sky>::default(),
            ))
            .add_systems(Update, aim.in_set(Phase::Show).after(super::Relight));
        let Some(render_app) = app.get_sub_app_mut(RenderApp) else {
            return;
        };
        render_app
            .add_systems(RenderStartup, init_pipeline)
            .add_systems(
                Core3d,
                mirror_pass
                    .before(crate::sky::air_pass)
                    .before(bevy::anti_alias::taa::temporal_anti_alias)
                    .in_set(Core3dSystems::EarlyPostProcess),
            );
    }
}
