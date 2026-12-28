//! Fills pictures with a shader, one pass after the other.

use bevy::camera::Viewport;
use bevy::prelude::*;
use bevy::render::diagnostic::RecordDiagnostics;
use bevy::render::render_resource::{
    BindGroup, LoadOp, Operations, RenderPassColorAttachment, RenderPassDepthStencilAttachment,
    RenderPassDescriptor, RenderPipeline, StoreOp, TextureView,
};
use bevy::render::renderer::RenderContext;

/// Is one pass that fills a picture.
pub(crate) struct Stroke<'a> {
    /// Is the name under which its time can be found.
    pub(crate) name: &'static str,
    /// Are used one after the other, and each fills the picture.
    pub(crate) pipelines: &'a [&'a RenderPipeline],
    /// Has what the pass before drew.
    pub(crate) before: Option<&'a BindGroup>,
    pub(crate) onto: RenderPassColorAttachment<'a>,
    pub(crate) depth: Option<RenderPassDepthStencilAttachment<'a>>,
    pub(crate) size: UVec2,
    /// Is how much the pass counts, if it adds to an average.
    pub(crate) share: f32,
}

/// Fills a picture. `group` has what all passes of a view need.
pub(crate) fn paint(context: &mut RenderContext, group: (&BindGroup, &[u32]), stroke: Stroke) {
    let recorder = context.diagnostic_recorder();
    let recorder = recorder.as_deref();
    let mut drawing = context.begin_tracked_render_pass(RenderPassDescriptor {
        label: Some(stroke.name),
        color_attachments: &[Some(stroke.onto)],
        depth_stencil_attachment: stroke.depth,
        timestamp_writes: None,
        occlusion_query_set: None,
        multiview_mask: None,
    });
    let span = recorder.pass_span(&mut drawing, stroke.name);
    drawing.set_camera_viewport(&Viewport {
        physical_size: stroke.size,
        ..default()
    });
    drawing.set_bind_group(0, group.0, group.1);
    if let Some(before) = stroke.before {
        drawing.set_bind_group(1, before, &[]);
    }
    let share = stroke.share;
    drawing.set_blend_constant(LinearRgba::new(share, share, share, share));
    for pipeline in stroke.pipelines {
        drawing.set_render_pipeline(pipeline);
        drawing.draw(0..3, 0..1);
    }
    span.end(&mut drawing);
}

/// Returns a picture to draw onto, which is empty at first.
pub(crate) fn emptied(view: &TextureView) -> RenderPassColorAttachment<'_> {
    let mut onto = kept(view);
    onto.ops.load = LoadOp::Clear(LinearRgba::NONE.into());
    onto
}

/// Returns a picture to draw onto, which keeps what it has.
pub(crate) fn kept(view: &TextureView) -> RenderPassColorAttachment<'_> {
    RenderPassColorAttachment {
        view,
        depth_slice: None,
        resolve_target: None,
        ops: Operations {
            load: LoadOp::Load,
            store: StoreOp::Store,
        },
    }
}

/// Returns a depth that starts at the same value everywhere.
pub(crate) fn cleared(view: &TextureView, depth: f32) -> RenderPassDepthStencilAttachment<'_> {
    RenderPassDepthStencilAttachment {
        view,
        depth_ops: Some(Operations {
            load: LoadOp::Clear(depth),
            store: StoreOp::Store,
        }),
        stencil_ops: None,
    }
}
