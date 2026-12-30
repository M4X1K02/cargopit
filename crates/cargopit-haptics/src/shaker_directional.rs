//! Shared direction-aware effect levels.

use crate::shaker_effects::{EffectLevels, LevelShape, ToneCommand};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DirectionalValue {
    pub command: ToneCommand,
    pub levels: EffectLevels,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DirectionalOutput {
    pub aggregate: DirectionalValue,
    pub left: DirectionalValue,
    pub right: DirectionalValue,
}

pub(crate) fn value(raw: f64, shape: LevelShape, frequency_hz: f64) -> DirectionalValue {
    let raw = raw.clamp(0.0, 1.0);
    let shaped = shape.apply(raw);
    let command = if shaped > 0.0 {
        ToneCommand {
            frequency_hz,
            level: shaped,
        }
    } else {
        ToneCommand::default()
    };
    DirectionalValue {
        command,
        levels: EffectLevels {
            raw: Some(raw),
            shaped: Some(shaped),
            envelope: Some(shaped),
        },
    }
}
