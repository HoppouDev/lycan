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

const LOOKS: &str = "import lycan_render::map::particles::looks::{BRIGHTEST, Seen, SORT, VIVID, halo, in_air, is_solid, lit, shining, soft, solid, visible};\n";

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
/// Puts a particle into the air, and limits its light because the game has bloom for the rest.
const AIR: &str = "
    color = vec4<f32>(visible(color.rgb, LIMIT), color.a);
    color = in_air(color, in.position, material_texture_0, material_sampler_0);
";
/// Does the same with something that only adds light, in front of which the haze must not shine again.
const LIGHT: &str = "
    color = vec4<f32>(visible(color.rgb, LIMIT), color.a);
    color = shining(color, in.position, material_texture_0, material_sampler_0);
";
/// Shows a round light instead of a picture.
const HALO: &str = "    color.a *= halo(uv);\n";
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

/// Lets a new particle begin at its [`SpawnPoint`](bevy_hanabi::SpawnPoint).
const BEGIN: &str = "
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
/// Moves a particle by all steps that are due, and ends it if it is from before a jump.
///
/// Counting steps makes a moment look the same after playing up to it and after a jump.
const FLY: &str = "
    let pace = particle.f32x4_2.y;
    let due = steps_until(particle.age, pace);
    let forces = Forces(
        particle.f32x4_0.xyz, particle.f32x4_0.w, particle.f32x4_2.x, particle.f32x4_2.w,
        particle.lifetime * pace / STEP);
    let flight = flown(Flight(particle.position, particle.velocity), particle.u32_1, due, forces);
    particle.position = flight.place;
    particle.velocity = flight.velocity;
    particle.u32_1 = max(due, particle.u32_1);
    is_alive = is_alive && particle.u32_0 == properties[properties_array_index].generation;
";

/// Is code that begins or moves particles.
#[derive(Clone, Debug, Reflect)]
pub(super) struct Move {
    #[reflect(ignore, default = "ModifierContext::empty")]
    pub(super) context: ModifierContext,
    #[reflect(ignore)]
    pub(super) attributes: &'static [Attribute],
    /// Are the lines at the top of the shader.
    pub(super) imports: String,
    /// Is code outside of any function.
    pub(super) outside: String,
    pub(super) code: String,
}

/// Is code that shows particles.
#[derive(Clone, Debug, Default, Reflect)]
pub(super) struct Look {
    #[reflect(ignore)]
    pub(super) attributes: &'static [Attribute],
    /// Are the lines at the top of the shader.
    pub(super) imports: String,
    /// Is code outside of any function.
    pub(super) outside: String,
    pub(super) vertex: String,
    pub(super) fragment: String,
    /// Is whether the light depends on where the mesh is turned.
    pub(super) is_round: bool,
}

/// Returns what lets particles begin where the processor says.
pub(super) fn begin() -> Move {
    Move {
        context: ModifierContext::Init,
        attributes: ATTRIBUTES,
        imports: FLIGHT.to_owned(),
        outside: String::new(),
        code: BEGIN.to_owned(),
    }
}

/// Returns what moves particles up to the shown moment.
pub(super) fn fly() -> Move {
    Move {
        context: ModifierContext::Update,
        code: FLY.to_owned(),
        ..begin()
    }
}

/// Returns what shows particles like their sort.
pub(super) fn look(sort: Sort) -> Look {
    let function = sort.function();
    let is_round = sort == Sort::Ball;
    let fragment = match is_round {
        true => BALL.to_owned(),
        false => {
            let light = match sort.is_lit() {
                true => "    color = lit(color, in.position);\n",
                false => "",
            };
            let soft = match sort {
                Sort::Line => "    color.a *= soft(in.position);\n",
                _ => "",
            };
            let shape = if sort == Sort::Glow { HALO } else { PICTURE };
            let air = if sort.is_bright() { LIGHT } else { AIR };
            let limit = match sort {
                Sort::Spark | Sort::Star | Sort::Ember | Sort::Glow => "VIVID",
                _ => "BRIGHTEST",
            };
            [shape, light, soft, air].concat().replace("LIMIT", limit)
        }
    };
    Look {
        attributes: ATTRIBUTES,
        imports: FLIGHT.to_owned() + &LOOKS.replace("SORT", function),
        outside: if is_round { KEPT } else { "" }.to_owned(),
        vertex: VERTEX.replace("SORT", function),
        fragment,
        is_round,
    }
}

impl Modifier for Move {
    fn context(&self) -> ModifierContext {
        self.context
    }

    fn attributes(&self) -> Cow<'_, [Attribute]> {
        Cow::Borrowed(self.attributes)
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(self.clone())
    }

    fn apply(&self, _: &mut Module, context: &mut ShaderWriter) -> Result<(), ExprError> {
        context.imports += &self.imports;
        context.extra_code += &self.outside;
        context.main_code += &self.code;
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
        Cow::Borrowed(self.attributes)
    }

    fn boxed_clone(&self) -> BoxedModifier {
        Box::new(self.clone())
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
        context.set_needs_uv();
        if self.is_round {
            context.set_needs_normal();
        }
        context.imports += &self.imports;
        context.render_extra += &self.outside;
        context.vertex_code += &self.vertex;
        context.fragment_code += &self.fragment;
        Ok(())
    }

    fn boxed_render_clone(&self) -> Box<dyn RenderModifier> {
        Box::new(self.clone())
    }

    fn as_modifier(&self) -> &dyn Modifier {
        self
    }
}
