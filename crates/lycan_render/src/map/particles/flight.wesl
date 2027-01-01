//! Moves particles in short steps, like the game does in each of its frames.

import lycan_render::map::materials::units::INCH;
import lycan_render::map::particles::curve::curve;

/// Is the time of a step in seconds, which is about a frame of the game.
const STEP: f32 = 1.0 / 60.0;
/// Is the speed below which friction gets no weaker, in meters per second (`WithFriction`).
const SLOW: f32 = 100.0 * INCH;

/// Says where a particle is and how fast it moves.
struct Flight {
    place: vec3<f32>,
    velocity: vec3<f32>,
}

/// Says what changes the way of a particle.
struct Forces {
    /// Moves it without any friction.
    drift: vec3<f32>,
    /// Is how much faster it falls each second.
    gravity: f32,
    damping: f32,
    /// Is 1 if the gravity only grows up to its value over the whole life, and 2 for a star of an explosion.
    ramp: f32,
    /// Is for how many steps it lives.
    life: f32,
}

/// Returns how many steps are over after some seconds, for a particle whose own time has this pace.
fn steps_until(age: f32, pace: f32) -> u32 {
    return u32(max(age * pace, 0.0) / STEP);
}

/// Returns which share of their friction stars of an explosion have, which only slows them down early in their life.
fn slowing(share: f32) -> f32 {
    let at = share / 0.4;
    if at >= 1.0 {
        return 0.0;
    }
    let one = vec2<f32>(0.125, 1.0);
    let other = vec2<f32>(0.2693, 1.0);
    let low = vec2<f32>(0.375, 0.1666);
    var height = curve(vec2<f32>(0.0), one, vec2<f32>(6.976, 0.1116), at);
    height = select(height, curve(one, other, vec2<f32>(0.1116, 0.0), at), at > one.x);
    height = select(height, curve(other, low, vec2<f32>(0.0, -0.708), at), at > other.x);
    return select(height, curve(low, vec2<f32>(1.0, 0.0), vec2<f32>(-0.708, -0.523), at), at > low.x);
}

/// Returns where a particle is after the step number `to`, if it is somewhere after the step `done`.
fn flown(start: Flight, done: u32, to: u32, forces: Forces) -> Flight {
    var now = start;
    let is_star = forces.ramp > 1.5;
    for (var i = done; i < to; i++) {
        let share = f32(i) / forces.life;
        let friction = forces.damping * select(1.0, slowing(share), is_star);
        let weight = select(
            mix(1.0, share, forces.ramp), curve(vec2<f32>(0.0), vec2<f32>(1.0), vec2<f32>(2.6667, 0.0), share), is_star);
        let speed = length(now.velocity);
        if speed > 0.0 {
            now.velocity *= max(speed - max(speed, SLOW) * friction * STEP, 0.0) / speed;
        }
        now.velocity.y -= forces.gravity * weight * STEP;
        now.place += (now.velocity + forces.drift) * STEP;
    }
    return now;
}
