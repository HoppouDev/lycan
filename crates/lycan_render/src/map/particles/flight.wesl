//! Moves particles in short steps, like the game does in each of its frames.

import lycan_render::map::materials::units::INCH;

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
    /// Is 1 if the gravity only grows up to its value over the whole life.
    ramp: f32,
    /// Is for how many steps it lives.
    life: f32,
}

/// Returns how many steps are over after some seconds, for a particle whose own time has this pace.
fn steps_until(age: f32, pace: f32) -> u32 {
    return u32(max(age * pace, 0.0) / STEP);
}

/// Returns where a particle is after the step number `to`, if it is somewhere after the step `done`.
fn flown(start: Flight, done: u32, to: u32, forces: Forces) -> Flight {
    var now = start;
    for (var i = done; i < to; i++) {
        let speed = length(now.velocity);
        if speed > 0.0 {
            now.velocity *= max(speed - max(speed, SLOW) * forces.damping * STEP, 0.0) / speed;
        }
        now.velocity.y -= forces.gravity * mix(1.0, f32(i) / forces.life, forces.ramp) * STEP;
        now.place += (now.velocity + forces.drift) * STEP;
    }
    return now;
}
