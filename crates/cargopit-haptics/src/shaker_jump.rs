//! Provisional jump-landing effect from per-axle landing forces.
//!
//! Reference behavior: each axle placement reads its landing force; a force
//! above zero re-arms the placement, and the output holds the normalized
//! force for `Offset(force, 0, 5) * 90 + 80` milliseconds. The reference
//! leaves the level unclamped; this detector clamps it to 0..1.
//! Mapper units and the capability gates require independent verification.

use std::time::Duration;

use crate::shaker_common::MAX_FREQUENCY_HZ;
use crate::shaker_directional::{value, DirectionalValue};
use crate::shaker_effects::LevelShape;

pub const DEFAULT_FULL_SCALE_FORCE: f64 = 5.0;
pub const DEFAULT_FREQUENCY_HZ: f64 = 50.0;
/// Reference hold floor in milliseconds.
const HOLD_BASE_MS: f64 = 80.0;
/// Reference additional hold per full-scale force, in milliseconds.
const HOLD_SPAN_MS: f64 = 90.0;

#[derive(Clone, Copy, Debug)]
pub struct JumpSettings {
    pub full_scale_force: f64,
    pub frequency_hz: f64,
}

impl Default for JumpSettings {
    fn default() -> Self {
        Self {
            full_scale_force: DEFAULT_FULL_SCALE_FORCE,
            frequency_hz: DEFAULT_FREQUENCY_HZ,
        }
    }
}

impl JumpSettings {
    pub fn valid(self) -> bool {
        self.full_scale_force.is_finite()
            && self.full_scale_force > 0.0
            && self.frequency_hz.is_finite()
            && self.frequency_hz > 0.0
            && self.frequency_hz <= MAX_FREQUENCY_HZ
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct JumpOutput {
    pub aggregate: DirectionalValue,
    pub front: DirectionalValue,
    pub rear: DirectionalValue,
}

#[derive(Clone, Copy, Debug, Default)]
struct Placement {
    last_impact: Option<(Duration, f64)>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Jump {
    front: Placement,
    rear: Placement,
}

impl Jump {
    /// Consume one fresh sample. Each axle is independent: a missing force
    /// clears only that placement. Invalid settings or shape clear both.
    pub fn update(
        &mut self,
        now: Duration,
        front_force: Option<f64>,
        rear_force: Option<f64>,
        fresh: bool,
        settings: JumpSettings,
        shape: LevelShape,
    ) -> JumpOutput {
        if !fresh || !settings.valid() || !shape.valid() {
            return self.clear();
        }
        let front = placement_update(&mut self.front, now, front_force, settings, shape);
        let rear = placement_update(&mut self.rear, now, rear_force, settings, shape);
        aggregate(front, rear, settings, shape)
    }

    /// Re-evaluate the hold windows without arming a new impact.
    pub fn advance(
        &mut self,
        now: Duration,
        fresh: bool,
        settings: JumpSettings,
        shape: LevelShape,
    ) -> JumpOutput {
        if !fresh {
            return self.clear();
        }
        let front = evaluate(&mut self.front, now, settings, shape);
        let rear = evaluate(&mut self.rear, now, settings, shape);
        aggregate(front, rear, settings, shape)
    }

    fn clear(&mut self) -> JumpOutput {
        *self = Self::default();
        JumpOutput::default()
    }
}

fn placement_update(
    state: &mut Placement,
    now: Duration,
    force: Option<f64>,
    settings: JumpSettings,
    shape: LevelShape,
) -> DirectionalValue {
    let Some(force) = force else {
        state.last_impact = None;
        return DirectionalValue::default();
    };
    if !force.is_finite() || force < 0.0 {
        state.last_impact = None;
        return DirectionalValue::default();
    }
    if force > 0.0 {
        state.last_impact = Some((now, force));
    }
    evaluate(state, now, settings, shape)
}

fn evaluate(
    state: &mut Placement,
    now: Duration,
    settings: JumpSettings,
    shape: LevelShape,
) -> DirectionalValue {
    let Some((impact_time, impact_force)) = state.last_impact else {
        // Armed without an impact yet: available and quiet.
        return value(0.0, shape, settings.frequency_hz);
    };
    if now < impact_time {
        state.last_impact = None;
        return DirectionalValue::default();
    }
    let normalized = (impact_force / settings.full_scale_force).clamp(0.0, 1.0);
    let hold = Duration::from_millis((normalized * HOLD_SPAN_MS + HOLD_BASE_MS) as u64);
    let active = now < impact_time + hold;
    value(
        if active { normalized } else { 0.0 },
        shape,
        settings.frequency_hz,
    )
}

fn aggregate(
    front: DirectionalValue,
    rear: DirectionalValue,
    settings: JumpSettings,
    shape: LevelShape,
) -> JumpOutput {
    let aggregate = match (front.levels.raw, rear.levels.raw) {
        (Some(front), Some(rear)) => value(front.max(rear), shape, settings.frequency_hz),
        (Some(raw), None) | (None, Some(raw)) => value(raw, shape, settings.frequency_hz),
        (None, None) => DirectionalValue::default(),
    };
    JumpOutput {
        aggregate,
        front,
        rear,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> JumpSettings {
        JumpSettings::default()
    }

    #[test]
    fn force_arms_and_holds_for_force_scaled_duration() {
        let mut jump = Jump::default();
        let shape = LevelShape::default();
        // Full-scale force: hold is 90 + 80 = 170 ms at level 1.
        let armed = jump.update(Duration::ZERO, Some(5.0), None, true, settings(), shape);
        assert_eq!(armed.front.levels.raw, Some(1.0));
        assert_eq!(armed.front.command.level, 1.0);
        let held = jump.advance(Duration::from_millis(169), true, settings(), shape);
        assert_eq!(held.front.command.level, 1.0);
        let expired = jump.advance(Duration::from_millis(170), true, settings(), shape);
        assert_eq!(expired.front.command.level, 0.0);
        assert_eq!(expired.front.levels.raw, Some(0.0));
    }

    #[test]
    fn partial_force_scales_level_and_shortens_hold() {
        let mut jump = Jump::default();
        let shape = LevelShape::default();
        // Half-scale force: hold is 45 + 80 = 125 ms at level 0.5.
        jump.update(Duration::ZERO, Some(2.5), None, true, settings(), shape);
        let held = jump.advance(Duration::from_millis(124), true, settings(), shape);
        assert_eq!(held.front.command.level, 0.5);
        let expired = jump.advance(Duration::from_millis(125), true, settings(), shape);
        assert_eq!(expired.front.command.level, 0.0);
    }

    #[test]
    fn placements_are_independent_and_aggregate_is_stronger() {
        let mut jump = Jump::default();
        let shape = LevelShape::default();
        let output = jump.update(
            Duration::ZERO,
            Some(5.0),
            Some(2.5),
            true,
            settings(),
            shape,
        );
        assert_eq!(output.front.command.level, 1.0);
        assert_eq!(output.rear.command.level, 0.5);
        assert_eq!(output.aggregate.command.level, 1.0);
        // A missing rear force clears only the rear placement; the front
        // hold from the first impact is still active.
        let mixed = jump.update(
            Duration::from_millis(10),
            Some(0.0),
            None,
            true,
            settings(),
            shape,
        );
        assert_eq!(mixed.rear.levels.raw, None);
        assert_eq!(mixed.front.command.level, 1.0);
        assert_eq!(mixed.aggregate.command.level, 1.0);
    }

    #[test]
    fn missing_invalid_and_negative_forces_are_unavailable() {
        let mut jump = Jump::default();
        let shape = LevelShape::default();
        let missing = jump.update(Duration::ZERO, None, None, true, settings(), shape);
        assert_eq!(missing.front.levels.raw, None);
        assert_eq!(missing.aggregate.levels.raw, None);
        let invalid = jump.update(
            Duration::ZERO,
            Some(f64::NAN),
            Some(-1.0),
            true,
            settings(),
            shape,
        );
        assert_eq!(invalid.front.levels.raw, None);
        assert_eq!(invalid.rear.levels.raw, None);
        assert!(!JumpSettings {
            full_scale_force: 0.0,
            ..settings()
        }
        .valid());
    }

    #[test]
    fn level_clamps_instead_of_overflowing() {
        let mut jump = Jump::default();
        let shape = LevelShape::default();
        // Deviation: the reference leaves Offset unclamped; 10 with a full
        // scale of 5 must read 1.0, not 2.0.
        let output = jump.update(Duration::ZERO, Some(10.0), None, true, settings(), shape);
        assert_eq!(output.front.levels.raw, Some(1.0));
        assert_eq!(output.front.command.level, 1.0);
    }
}
