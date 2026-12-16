//! Animation Lifecycle Engine & World-Space Surface Mapping (`ANIM-01`, `REND-09`).
//!
//! Supports:
//! - Timed tweens (`Linear`, `EaseOutCubic`, `EaseInOutCubic`) and velocity-preserving `Spring`
//! - Mid-flight retarget & reversal without visual discontinuities
//! - Replace / Add / Multiply overlay ordering via `(priority, sequence)`
//! - Separate `UiUnscaled` vs `GameSimulation` clocks (UI animates smoothly during game pause)
//! - Clean unmount cleanup & hot-reload progress preservation
//! - Generic 3D world-space quad ray->surface UV mapping (host injects ray; zero game camera in UI core).

use crate::ir::Easing;
use crate::runtime::{AnimComposeMode, AnimOverlay};
use crate::types::{TypedValue, Vec3};
use indexmap::{IndexMap, IndexSet};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ClockDomain {
    UiUnscaled,
    GameSimulation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum FillPolicy {
    /// Default (§7.2): once finished, overlay stops masking subsequent base property updates.
    #[default]
    RemoveOnFinish,
    /// Explicitly retain the terminal value as an overlay until cancelled.
    Hold,
}

#[derive(Debug, Clone)]
pub struct ActiveAnimation {
    pub id: String,
    pub target_id: String,
    pub property: String,
    pub mode: AnimComposeMode,
    pub clock: ClockDomain,
    pub easing: Easing,
    pub fill_policy: FillPolicy,
    pub priority: i32,
    pub sequence: u64,
    /// Stable original endpoints preserved across repeated `reverse()` calls (`P2.6`).
    pub origin_from: f64,
    pub origin_to: f64,
    pub reversed: bool,
    pub from: f64,
    pub to: f64,
    pub current: f64,
    pub velocity: f64,
    pub elapsed_ms: f64,
    pub duration_ms: f64,
    pub paused: bool,
    pub finished: bool,
    pub stiffness: f64,
    pub damping: f64,
}

impl ActiveAnimation {
    pub fn evaluate_t(&self) -> f64 {
        if self.duration_ms <= 0.0 {
            return 1.0;
        }
        let u = (self.elapsed_ms / self.duration_ms).clamp(0.0, 1.0);
        match self.easing {
            Easing::Linear => u,
            Easing::EaseOutCubic => 1.0 - (1.0 - u).powi(3),
            Easing::EaseInOutCubic => {
                if u < 0.5 {
                    4.0 * u * u * u
                } else {
                    1.0 - (-2.0 * u + 2.0).powi(3) / 2.0
                }
            }
            Easing::Spring => u,
        }
    }
}

/// Deterministic, clock-domain-aware Animation Engine (`ANIM-01`).
#[derive(Debug, Clone, Default)]
pub struct AnimationEngine {
    animations: IndexMap<String, ActiveAnimation>,
    next_seq: u64,
    pub game_paused: bool,
}

impl AnimationEngine {
    pub fn new() -> Self {
        Self::default()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn start_tween(
        &mut self,
        id: impl Into<String>,
        target_id: impl Into<String>,
        property: impl Into<String>,
        from: f64,
        to: f64,
        duration_ms: f64,
        easing: Easing,
        mode: AnimComposeMode,
        clock: ClockDomain,
        priority: i32,
    ) {
        let id = id.into();
        let seq = self.next_seq;
        self.next_seq += 1;
        let anim = ActiveAnimation {
            id: id.clone(),
            target_id: target_id.into(),
            property: property.into(),
            mode,
            clock,
            easing,
            fill_policy: FillPolicy::RemoveOnFinish,
            priority,
            sequence: seq,
            origin_from: from,
            origin_to: to,
            reversed: false,
            from,
            to,
            current: from,
            velocity: 0.0,
            elapsed_ms: 0.0,
            duration_ms: duration_ms.max(0.0),
            paused: false,
            finished: duration_ms <= 0.0 && easing != Easing::Spring,
            stiffness: 180.0,
            damping: 22.0,
        };
        self.animations.insert(id, anim);
    }

    pub fn set_fill_policy(&mut self, id: &str, policy: FillPolicy) {
        if let Some(a) = self.animations.get_mut(id) {
            a.fill_policy = policy;
        }
    }

    /// Retarget an active animation mid-flight from its CURRENT presented value, preserving spring velocity (`ANIM-01`).
    pub fn retarget(&mut self, id: &str, new_to: f64, new_duration_ms: f64) -> bool {
        let Some(a) = self.animations.get_mut(id) else {
            return false;
        };
        a.origin_from = a.current;
        a.origin_to = new_to;
        a.reversed = false;
        a.from = a.current;
        a.to = new_to;
        a.elapsed_ms = 0.0;
        a.duration_ms = new_duration_ms.max(0.0);
        a.finished = false;
        true
    }

    /// Reverse an animation smoothly between its true stable endpoints (`origin_from` <-> `origin_to`),
    /// even when called repeatedly mid-flight (`ANIM-01`, `P2.6`).
    pub fn reverse(&mut self, id: &str) -> bool {
        let Some(a) = self.animations.get_mut(id) else {
            return false;
        };
        a.reversed = !a.reversed;
        a.from = a.current;
        a.to = if a.reversed {
            a.origin_from
        } else {
            a.origin_to
        };
        a.elapsed_ms = 0.0;
        a.finished = false;
        true
    }

    pub fn set_paused(&mut self, id: &str, paused: bool) {
        if let Some(a) = self.animations.get_mut(id) {
            a.paused = paused;
        }
    }

    /// Step all active animations cleanly with separate unscaled UI dt vs simulation dt (`ANIM-01`).
    pub fn step(&mut self, ui_unscaled_dt_ms: f64, game_sim_dt_ms: f64) {
        for a in self.animations.values_mut() {
            if a.paused || a.finished {
                continue;
            }
            let dt = match a.clock {
                ClockDomain::UiUnscaled => ui_unscaled_dt_ms.max(0.0),
                ClockDomain::GameSimulation => {
                    if self.game_paused {
                        0.0
                    } else {
                        game_sim_dt_ms.max(0.0)
                    }
                }
            };
            if dt <= 0.0 {
                continue;
            }
            a.elapsed_ms += dt;
            if a.easing == Easing::Spring {
                // Semi-implicit Euler spring integration (substepped for stability)
                let steps = ((dt / 4.0).ceil() as usize).clamp(1, 32);
                let h = (dt / 1000.0) / steps as f64;
                for _ in 0..steps {
                    let force = -a.stiffness * (a.current - a.to) - a.damping * a.velocity;
                    a.velocity += force * h;
                    a.current += a.velocity * h;
                }
                if (a.current - a.to).abs() < 1e-4 && a.velocity.abs() < 1e-4 {
                    a.current = a.to;
                    a.velocity = 0.0;
                    a.finished = true;
                }
            } else {
                let t = a.evaluate_t();
                let prev = a.current;
                a.current = a.from + (a.to - a.from) * t;
                a.velocity = (a.current - prev) / (dt / 1000.0).max(1e-6);
                if a.elapsed_ms >= a.duration_ms {
                    a.current = a.to;
                    a.finished = true;
                }
            }
        }
    }

    /// Extract active `AnimOverlay` entries for `(target_id, property)` to feed `resolve_property` (`PROP-02`, `P2.6`).
    /// Finished animations with `FillPolicy::RemoveOnFinish` (default) are excluded so subsequent base
    /// property updates are revealed immediately per §7.2.
    pub fn overlays_for(&self, target_id: &str, property: &str) -> Vec<AnimOverlay> {
        self.animations
            .values()
            .filter(|a| {
                a.target_id == target_id
                    && a.property == property
                    && (!a.finished || a.fill_policy == FillPolicy::Hold)
            })
            .map(|a| AnimOverlay {
                id: a.id.clone(),
                mode: a.mode,
                value: TypedValue::Float(a.current),
                priority: a.priority,
                sequence: a.sequence,
            })
            .collect()
    }

    pub fn value(&self, id: &str) -> Option<f64> {
        self.animations.get(id).map(|a| a.current)
    }

    pub fn get(&self, id: &str) -> Option<&ActiveAnimation> {
        self.animations.get(id)
    }

    pub fn active_count(&self) -> usize {
        self.animations.values().filter(|a| !a.finished).count()
    }

    pub fn total_count(&self) -> usize {
        self.animations.len()
    }

    /// Unmount cleanup: removes every animation targeting `target_id` (`ANIM-01`).
    pub fn on_unmount(&mut self, target_id: &str) {
        self.animations.retain(|_, a| a.target_id != target_id);
    }

    /// Hot-reload transfer: keeps elapsed progress for surviving IDs, drops vanished targets (`ANIM-01`).
    pub fn hot_reload_transfer(&mut self, surviving_targets: &IndexSet<String>) {
        self.animations
            .retain(|_, a| surviving_targets.contains(&a.target_id));
    }
}

/// Host-injected 3D world-space UI quad for ray-to-surface-UV projection (`REND-09`, `SPECIFICATION.md` §8).
/// UI Core never assumes a game camera; the host provides world ray origin & direction.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct WorldSurfacePlane {
    pub center: Vec3,
    /// Unit right axis spanning half-width.
    pub right: Vec3,
    /// Unit up axis spanning half-height.
    pub up: Vec3,
    pub width: f32,
    pub height: f32,
}

impl WorldSurfacePlane {
    /// Intersect a 3D world ray with this UI quad, returning normalized surface `[u, v]` in `[0, 1]^2`
    /// (with `v=0` at top, `v=1` at bottom matching UI logical space) plus ray distance `t > 0`.
    pub fn ray_to_surface_uv(&self, origin: Vec3, dir: Vec3) -> Option<([f32; 2], f32)> {
        let normal = cross3(self.right, self.up);
        let denom = dot3(normal, dir);
        if denom.abs() < 1e-6 {
            return None;
        }
        let diff = sub3(self.center, origin);
        let t = dot3(diff, normal) / denom;
        if !t.is_finite() || t <= 0.0 {
            return None;
        }
        let hit = Vec3::new(
            origin.x + dir.x * t,
            origin.y + dir.y * t,
            origin.z + dir.z * t,
        );
        let rel = sub3(hit, self.center);
        let lx = dot3(rel, self.right);
        let ly = dot3(rel, self.up);
        let u = lx / self.width.max(1e-5) + 0.5;
        let v = 0.5 - ly / self.height.max(1e-5);
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            Some(([u, v], t))
        } else {
            None
        }
    }
}

fn sub3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(a.x - b.x, a.y - b.y, a.z - b.z)
}

fn dot3(a: Vec3, b: Vec3) -> f32 {
    a.x * b.x + a.y * b.y + a.z * b.z
}

fn cross3(a: Vec3, b: Vec3) -> Vec3 {
    Vec3::new(
        a.y * b.z - a.z * b.y,
        a.z * b.x - a.x * b.z,
        a.x * b.y - a.y * b.x,
    )
}
