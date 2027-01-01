//! Writes the code with which the graphics card moves and shows particles.

use std::borrow::Cow;

use bevy::prelude::*;
use bevy_hanabi::prelude::*;
use bevy_hanabi::{BoxedModifier, EvalContext, ExprError, RenderContext, RenderModifier};

use super::Sort;

/// Are what a particle needs to know: drift with gravity, shape, damping with pace, pick and ramp, generation and steps.
const ATTRIBUTES: &[Attribute] = &[
    Attribute::POSITION,
    Attribute::AGE,
    Attribute::VELOCITY,
    Attribute::LIFETIME,
    Attribute::HDR_COLOR,
    Attribute::F32X4_0,
    Attribute::F32X4_1,
    Attribute::F32X4_2,
    Attribute::U32_0,
    Attribute::U32_1,
];

/// Are the modules with everything that the code calls.
const FLIGHT: &str =
    "import lycan_render::map::particles::flight::{Flight, Forces, STEP, flown, steps_until};\n";

const LOOKS: &str =
    "import lycan_render::map::particles::looks::{Seen, SORT, in_air, is_solid, lit, solid};\n";

/// Lets balls vanish pixel by pixel, both in the prepass and in the picture.
const KEPT: &str = "
fn is_kept(in: VertexOutput) -> bool {
    return is_solid(in.position, in.color.a, material_texture_1);
}
";
/// Shows a solid ball, over which the haze falls like over the map.
const BALL: &str = "
    if !is_kept(in) {
        discard;
    }
    color = vec4<f32>(solid(color.rgb, in.position, normal), 1.0);
";
/// Shows a square with a picture.
const PICTURE: &str = "    color *= textureSample(material_texture_1, material_sampler_1, uv);\n";

/// Shows a particle where it is between two steps, so that nothing stands still meanwhile.
const VERTEX: &str = "
    let moving = f32x4_2.y * age - f32(u32_1) * STEP;
    position += (velocity + f32x4_0.xyz) * max(moving, 0.0);
    let seen = Seen(position, velocity, saturate(age / lifetime), color, f32x4_1, f32x4_2.w);
    let drawn = SORT(seen, uv);
    axis_x = drawn.right;
    axis_y = drawn.up;
    axis_z = cross(axis_x, axis_y);
    size = drawn.size.xyx;
    color = drawn.color;
    out.uv = drawn.uv;
";

/// Lets a new particle begin at its [`SpawnPoint`].
#[derive(Clone, Copy, Debug, Reflect)]
pub(super) struct FromPoint;

/// Moves a particle by all steps that are due.
///
/// Counting steps makes a moment look the same after playing up to it and after a jump.
#[derive(Clone, Copy, Debug, Reflect)]
pub(super) struct Fly;

/// Ends a particle from before a jump.
#[derive(Clone, Copy, Debug, Reflect)]
pub(super) struct Forget;

/// Shows a particle like its sort.
#[derive(Clone, Copy, Debug, Reflect)]
pub(super) struct Look(#[reflect(ignore, default = "no_sort")] pub(super) Sort);

/// Returns what reflection puts in the place of a sort that it does not know.
fn no_sort() -> Sort {
    Sort::Drop
}

impl Modifier for FromPoint {
    fn context(&self) -> ModifierContext {
        ModifierContext::Init
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(ATTRIBUTES)
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(&self, _: &mut Module, context: &mut ShaderWriter) -> Result<(), ExprError> {
        context.imports += FLIGHT;
        context.main_code += "
    let point = spawn_points[(*spawner).first_point + location.update_index];
    let steps = steps_until(point.age, point.pace);
    let forces = Forces(point.drift, point.gravity, point.damping, point.ramp, point.life * point.pace / STEP);
    let flight = flown(Flight(point.place, point.velocity), 0u, steps, forces);
    particle.position = flight.place;
    particle.velocity = flight.velocity;
    particle.age = point.age;
    particle.lifetime = point.life;
    particle.hdr_color = point.color;
    particle.f32x4_0 = vec4<f32>(point.drift, point.gravity);
    particle.f32x4_1 = point.shape;
    particle.f32x4_2 = vec4<f32>(point.damping, point.pace, point.pick, point.ramp);
    particle.u32_0 = properties[properties_array_index].generation;
    particle.u32_1 = steps;
";
        Ok(())
    }
}

impl Modifier for Fly {
    fn context(&self) -> ModifierContext {
        ModifierContext::Update
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(ATTRIBUTES)
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(&self, _: &mut Module, context: &mut ShaderWriter) -> Result<(), ExprError> {
        context.imports += FLIGHT;
        context.main_code += "
    let pace = particle.f32x4_2.y;
    let due = steps_until(particle.age, pace);
    let forces = Forces(
        particle.f32x4_0.xyz, particle.f32x4_0.w, particle.f32x4_2.x, particle.f32x4_2.w,
        particle.lifetime * pace / STEP);
    let flight = flown(Flight(particle.position, particle.velocity), particle.u32_1, due, forces);
    particle.position = flight.place;
    particle.velocity = flight.velocity;
    particle.u32_1 = max(due, particle.u32_1);
";
        Ok(())
    }
}

impl Modifier for Forget {
    fn context(&self) -> ModifierContext {
        ModifierContext::Update
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(ATTRIBUTES)
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(&self, _: &mut Module, context: &mut ShaderWriter) -> Result<(), ExprError> {
        context.main_code += "    is_alive = is_alive && particle.u32_0 == properties[properties_array_index].generation;\n";
        Ok(())
    }
}

impl Modifier for Look {
    fn context(&self) -> ModifierContext {
        ModifierContext::Render
    }

    fn as_render(&self) -> Option<&dyn RenderModifier> {
        Some(self)
    }

    fn as_render_mut(&mut self) -> Option<&mut dyn RenderModifier> {
        Some(self)
    }

    fn into_boxed_render(self: Box<Self>) -> Option<Box<dyn RenderModifier>> {
        Some(self)
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(ATTRIBUTES)
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(*self)
    }

    fn apply(&self, _: &mut Module, context: &mut ShaderWriter) -> Result<(), ExprError> {
        Err(ExprError::InvalidModifierContext(
            context.modifier_context(),
            ModifierContext::Render,
            "it only shows particles",
        ))
    }
}

impl RenderModifier for Look {
    fn apply_render(&self, _: &mut Module, context: &mut RenderContext) -> Result<(), ExprError> {
        let function = self.0.function();
        context.set_needs_uv();
        context.imports += FLIGHT;
        context.imports += &LOOKS.replace("SORT", function);
        context.vertex_code += &VERTEX.replace("SORT", function);
        if self.0 == Sort::Ball {
            context.set_needs_normal();
            context.render_extra += KEPT;
            context.fragment_code += BALL;
            return Ok(());
        }
        context.fragment_code += PICTURE;
        if self.0.is_lit() {
            context.fragment_code += "    color = lit(color, in.position);\n";
        }
        context.fragment_code +=
            "    color = in_air(color, in.position, material_texture_0, material_sampler_0);\n";
        Ok(())
    }

    fn boxed_render_clone(&self) -> Box<dyn RenderModifier> {
        Box::new(*self)
    }

    fn as_modifier(&self) -> &dyn Modifier {
        self
    }
}
