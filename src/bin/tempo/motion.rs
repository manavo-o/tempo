#![allow(dead_code)]

use std::time::{Duration, Instant};

/// Micro-interaction duration (hover, press, chevron rotation).
pub const MICRO: Duration = Duration::from_millis(140);
/// Fast transition duration (popovers, inline reveals, small state changes).
pub const FAST: Duration = Duration::from_millis(180);
/// Standard view and card transition duration.
pub const NORMAL: Duration = Duration::from_millis(220);
/// Emphasized transition duration (sheets, modals, segmented pill slides).
pub const EMPHASIS: Duration = Duration::from_millis(260);

#[inline]
fn bezier_sample(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * u * p1 + 3.0 * inv * u * u * p2 + u * u * u
}

#[inline]
fn bezier_derivative(u: f32, p1: f32, p2: f32) -> f32 {
    let inv = 1.0 - u;
    3.0 * inv * inv * p1 + 6.0 * inv * u * (p2 - p1) + 3.0 * u * u * (1.0 - p2)
}

/// Evaluates a 1D cubic-bezier curve `(x1, y1, x2, y2)` at progress `t`, clamped to `[0.0, 1.0]`.
pub fn cubic_bezier(x1: f32, y1: f32, x2: f32, y2: f32, t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }

    let mut u = t;
    let mut lo = 0.0_f32;
    let mut hi = 1.0_f32;

    for _ in 0..8 {
        let x = bezier_sample(u, x1, x2) - t;
        if x.abs() < 1e-5 {
            break;
        }
        if x < 0.0 {
            lo = u;
        } else {
            hi = u;
        }
        let dx = bezier_derivative(u, x1, x2);
        if dx.abs() > 1e-5 {
            let next = u - x / dx;
            if next > lo && next < hi {
                u = next;
                continue;
            }
        }
        u = 0.5 * (lo + hi);
    }

    bezier_sample(u, y1, y2).clamp(0.0, 1.0)
}

/// Safari / AppKit standard decelerating curve: `cubic-bezier(0.20, 0.0, 0.0, 1.0)`.
pub fn apple_ease_out(t: f32) -> f32 {
    cubic_bezier(0.20, 0.0, 0.0, 1.0, t)
}

/// Apple standard symmetric ease curve: `cubic-bezier(0.42, 0.0, 0.58, 1.0)`.
pub fn apple_ease_in_out(t: f32) -> f32 {
    cubic_bezier(0.42, 0.0, 0.58, 1.0, t)
}

/// Analytical damped spring curve strictly clamped to `[0.0, 1.0]` for GPUI `Animation::with_easing`.
pub fn apple_snappy_spring(t: f32) -> f32 {
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    const OMEGA: f32 = 8.5;
    let decay = (-OMEGA * t).exp();
    let raw = 1.0 - decay * ((OMEGA * t).cos() + 0.35 * (OMEGA * t).sin());
    let end_decay = (-OMEGA).exp();
    let end_raw = 1.0 - end_decay * (OMEGA.cos() + 0.35 * OMEGA.sin());
    (raw / end_raw).clamp(0.0, 1.0)
}

/// Interruptible 120Hz spring physics state for sliding pills, progress bars, and modal sheets.
#[derive(Clone, Copy, Debug)]
pub struct SpringValue {
    pub value: f32,
    pub target: f32,
    pub velocity: f32,
    pub stiffness: f32,
    pub damping: f32,
    pub last_tick: Instant,
}

impl SpringValue {
    /// Creates a settled spring at `initial` with snappy Apple-like defaults (`stiffness = 380.0`, `damping = 32.0`).
    pub fn new(initial: f32) -> Self {
        Self::with_params(initial, 380.0, 32.0)
    }

    /// Creates a settled spring at `initial` with custom `stiffness` and `damping`.
    pub fn with_params(initial: f32, stiffness: f32, damping: f32) -> Self {
        Self {
            value: initial,
            target: initial,
            velocity: 0.0,
            stiffness,
            damping,
            last_tick: Instant::now(),
        }
    }

    /// Updates the spring target without resetting velocity, preserving momentum on interruption.
    pub fn set_target(&mut self, target: f32) {
        if (self.target - target).abs() > f32::EPSILON {
            if self.is_settled() {
                self.last_tick = Instant::now();
            }
            self.target = target;
        }
    }

    /// Immediately snaps the spring to `value` and zeroes velocity.
    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
        self.last_tick = Instant::now();
    }

    /// Returns `true` when the spring has reached its target within settle tolerances.
    pub fn is_settled(&self) -> bool {
        (self.target - self.value).abs() < 0.001 && self.velocity.abs() < 0.001
    }

    /// Advances the spring simulation to `now`. Returns `true` if still animating.
    pub fn step(&mut self, now: Instant) -> bool {
        let elapsed = now
            .saturating_duration_since(self.last_tick)
            .as_secs_f32()
            .clamp(0.0, 1.0 / 30.0);
        self.last_tick = now;

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            return false;
        }

        if elapsed > 0.0 {
            let substeps = ((elapsed / (1.0 / 240.0)).ceil() as usize).clamp(1, 8);
            let dt = elapsed / substeps as f32;
            for _ in 0..substeps {
                let displacement = self.value - self.target;
                let force = -self.stiffness * displacement - self.damping * self.velocity;
                self.velocity += force * dt;
                self.value += self.velocity * dt;
            }
        }

        if self.is_settled() {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curves_are_clamped_within_unit_interval() {
        for i in -10..=110 {
            let t = i as f32 / 100.0;
            for f in [apple_ease_out, apple_ease_in_out, apple_snappy_spring] {
                let y = f(t);
                assert!(
                    (0.0..=1.0).contains(&y),
                    "curve output {y} out of [0, 1] at t={t}"
                );
            }
        }
        assert_eq!(apple_ease_out(0.0), 0.0);
        assert_eq!(apple_ease_out(1.0), 1.0);
        assert_eq!(apple_ease_in_out(0.0), 0.0);
        assert_eq!(apple_ease_in_out(1.0), 1.0);
        assert_eq!(apple_snappy_spring(0.0), 0.0);
        assert_eq!(apple_snappy_spring(1.0), 1.0);
    }

    #[test]
    fn spring_value_converges_and_settles() {
        let mut spring = SpringValue::new(0.0);
        spring.set_target(100.0);
        let mut now = spring.last_tick;
        let mut steps = 0;
        while spring.step(now) && steps < 300 {
            now += Duration::from_millis(8);
            steps += 1;
        }
        assert!(spring.is_settled());
        assert_eq!(spring.value, 100.0);
        assert_eq!(spring.velocity, 0.0);
    }
}
