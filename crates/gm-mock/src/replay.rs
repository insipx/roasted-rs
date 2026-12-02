use std::{str::FromStr, time::Duration};

use roasted_types::ws::gaggimate::{
    ElapsedMs, MachineMode, Message, Patch, ProcessPhase, ProcessStatus, ProcessTarget, Status,
};
use serde::{Deserialize, Serialize};

const INFUSION_SECS: u32 = 5;
const TEMPERATURE_C: f64 = 93.0;
const TARGET_WEIGHT_G: f64 = 36.0;

#[derive(Debug, Clone, Copy, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Preset {
    Balanced,
    Fast,
    Slow,
}

impl FromStr for Preset {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        match value {
            "balanced" => Ok(Self::Balanced),
            "fast" => Ok(Self::Fast),
            "slow" => Ok(Self::Slow),
            _ => Err(()),
        }
    }
}

impl Preset {
    pub(crate) const ALL: [Self; 3] = [Self::Balanced, Self::Fast, Self::Slow];

    pub(crate) fn frames(self) -> serde_json::Result<Vec<Frame>> {
        let (label, brew_secs, yield_g) = match self {
            Self::Balanced => ("Mock balanced", 25, 36.0),
            Self::Fast => ("Mock fast", 13, 36.0),
            Self::Slow => ("Mock slow", 35, 28.0),
        };
        let duration_secs = INFUSION_SECS + brew_secs;
        let mut frames = Vec::new();

        // ProcessStatus exposes the activity as a predicate. Seed it from its wire value.
        let mut active: ProcessStatus = serde_json::from_str(r#"{"a":1}"#)?;
        let flow = yield_g / f64::from(brew_secs);
        for second in 0..=duration_secs {
            let elapsed_ms = u64::from(second) * 1_000;
            let brew = second >= INFUSION_SECS;
            let weight =
                yield_g * f64::from(second.saturating_sub(INFUSION_SECS)) / f64::from(brew_secs);

            active.elapsed_ms = Some(ElapsedMs(elapsed_ms));
            let (phase, phase_label, target_type, target, progress, pressure, current_flow) =
                if brew {
                    (
                        ProcessPhase::Brew,
                        "Extraction",
                        ProcessTarget::Volumetric,
                        TARGET_WEIGHT_G,
                        weight,
                        9.0,
                        flow,
                    )
                } else {
                    (
                        ProcessPhase::Infusion,
                        "Infusion",
                        ProcessTarget::Time,
                        f64::from(INFUSION_SECS) * 1_000.0,
                        elapsed_ms as f64,
                        3.0,
                        0.0,
                    )
                };
            active.phase = Some(phase);
            active.label = Some(phase_label.into());
            active.target_type = Some(target_type);
            active.phase_target = Some(target);
            active.phase_progress = Some(progress);

            frames.push(Frame::new(
                label,
                active.clone(),
                (pressure, current_flow, weight),
                second == 0,
            )?);
        }

        let mut finished = ProcessStatus::default();
        finished.phase = active.phase;
        finished.label = Some("Finished".into());
        finished.elapsed_ms = active.elapsed_ms;
        finished.target_type = active.target_type;
        finished.phase_target = active.phase_target;
        finished.phase_progress = active.phase_progress;
        frames.push(Frame::new(label, finished, (0.0, 0.0, yield_g), false)?);
        Ok(frames)
    }
}

#[derive(Debug, Default, Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Speed {
    #[default]
    Fast,
    Realtime,
}

impl Speed {
    pub(crate) fn offset(self, index: u32, frame: &Frame) -> Duration {
        match self {
            Self::Fast => Duration::from_millis(10) * index,
            Self::Realtime => frame.elapsed,
        }
    }
}

#[derive(Clone)]
pub(crate) struct Frame {
    elapsed: Duration,
    pub(crate) starts_shot: bool,
    pub(crate) text: String,
}

impl Frame {
    fn new(
        label: &str,
        process: ProcessStatus,
        (pressure, flow, weight): (f64, f64, f64),
        starts_shot: bool,
    ) -> serde_json::Result<Self> {
        let elapsed = Duration::from_millis(process.elapsed_ms.map_or(0, |elapsed| elapsed.0));
        Ok(Self {
            elapsed,
            starts_shot,
            text: encode(Status {
                process: Patch::Value(process),
                profile_label: Patch::Value(label.into()),
                machine_mode: Patch::Value(MachineMode::Brew),
                current_pressure: Patch::Value(pressure),
                target_pressure: Patch::Value(pressure),
                current_flow: Patch::Value(flow),
                current_weight: Patch::Value(weight),
                bluetooth_weight: Patch::Value(weight),
                ..status_defaults()
            })?,
        })
    }
}

pub(crate) fn idle_status() -> serde_json::Result<String> {
    encode(Status {
        process: Patch::Value(ProcessStatus::default()),
        machine_mode: Patch::Value(MachineMode::Standby),
        current_pressure: Patch::Value(0.0),
        target_pressure: Patch::Value(0.0),
        current_flow: Patch::Value(0.0),
        current_weight: Patch::Value(0.0),
        bluetooth_weight: Patch::Value(0.0),
        ..status_defaults()
    })
}

fn status_defaults() -> Status {
    Status {
        current_temperature: Patch::Value(TEMPERATURE_C),
        target_temperature: Patch::Value(TEMPERATURE_C),
        scale_connected: Patch::Value(true),
        pressure_capable: Patch::Value(true),
        ..Status::default()
    }
}

fn encode(status: Status) -> serde_json::Result<String> {
    serde_json::to_string(&Message::Status(Box::new(status)))
}
