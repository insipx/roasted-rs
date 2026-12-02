use std::{fmt, time::Duration};

use roasted_types::{
    daemon::ShotSet,
    ws::gaggimate::{
        ProcessPhase::{Brew, Infusion},
        ProcessTarget,
    },
};
use serde::{Deserialize, Serialize};

#[derive(Debug, Serialize, Deserialize)]
pub struct ShotSummary {
    pub timing: Timing,
    pub brew_yield: BrewYield,
    pub pressure: Pressure,
    pub temperature: Temperature,
    pub flow: Flow,
}

impl ShotSummary {
    pub fn compute(set: &ShotSet) -> Self {
        Self {
            timing: Timing::compute(set),
            brew_yield: BrewYield::compute(set),
            pressure: Pressure::compute(set),
            temperature: Temperature::compute(set),
            flow: Flow::compute(set),
        }
    }
}

impl fmt::Display for ShotSummary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let seconds = |ms| Duration::from_millis(ms).as_secs_f64();
        let reading = |value: Option<f64>, unit, precision| match value {
            Some(value) => format!("{value:.precision$} {unit}"),
            None => "unavailable".to_owned(),
        };

        writeln!(f, "Shot summary")?;
        writeln!(
            f,
            "  Timing        {:.1} s total ({:.1} s infusion, {:.1} s brew)",
            seconds(self.timing.total_ms),
            seconds(self.timing.infusion_ms),
            seconds(self.timing.brew_ms),
        )?;
        writeln!(
            f,
            "  Yield         {} (target {})",
            reading(self.brew_yield.measured_grams, "g", 1),
            reading(self.brew_yield.target_grams, "g", 1),
        )?;

        let steps = &self.pressure.median_bar_by_step;
        if steps.is_empty() {
            writeln!(f, "  Pressure      unavailable")?;
        } else {
            writeln!(f, "  Pressure      median by step")?;
            for (index, (label, bar)) in steps.iter().enumerate() {
                match label.as_deref().filter(|label| !label.is_empty()) {
                    Some(label) => writeln!(f, "    {label}  {bar:.1} bar")?,
                    None => writeln!(f, "    Step {}  {bar:.1} bar", index + 1)?,
                }
            }
        }

        writeln!(
            f,
            "  Temperature   start {}, change {}",
            reading(self.temperature.start_c, "°C", 1),
            reading(self.temperature.change_c, "°C", 1),
        )?;
        write!(
            f,
            "  Brew flow     start {}, end {}",
            reading(self.flow.start_g_per_s, "g/s", 2),
            reading(self.flow.end_g_per_s, "g/s", 2),
        )
    }
}

/// Total time active and how much time spent in infusion versus brew
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Timing {
    pub total_ms: u64,
    pub infusion_ms: u64,
    pub brew_ms: u64,
}

impl Timing {
    pub fn compute(set: &ShotSet) -> Self {
        let mut timing = Self::default();
        let mut previous_phase = None;
        for frame in set.shot_frames() {
            let Some(elapsed) = frame.process.elapsed_ms else { continue };
            let elapsed_ms = timing.total_ms.max(elapsed.0);
            let duration_ms = elapsed_ms - timing.total_ms;
            match previous_phase.or(frame.process.phase) {
                Some(Infusion) => timing.infusion_ms += duration_ms,
                Some(Brew) => timing.brew_ms += duration_ms,
                _ => (),
            }
            timing.total_ms = elapsed_ms;
            previous_phase = frame.process.phase;
        }
        timing
    }
}

/// start scale weight -> end scale weight vs target yield
/// TODO: ask for dry dose measurement before extracing features
#[derive(Debug, Serialize, Deserialize)]
pub struct BrewYield {
    pub measured_grams: Option<f64>,
    pub target_grams: Option<f64>,
}

impl BrewYield {
    pub fn compute(set: &ShotSet) -> Self {
        let mut weights = set
            .shot_frames()
            .filter(|frame| frame.scale_connected)
            .map(|frame| frame.current_weight);
        let measured_grams = weights.next().zip(weights.last()).map(|(start, end)| end - start);
        let target_grams = set
            .shot_frames()
            .last()
            .filter(|frame| {
                frame.process.phase == Some(Brew)
                    && frame.process.target_type == Some(ProcessTarget::Volumetric)
            })
            .and_then(|frame| frame.process.phase_target)
            .filter(|&target| target > 0.0);
        Self { measured_grams, target_grams }
    }
}

/// median pressure for each step
#[derive(Debug, Serialize, Deserialize)]
pub struct Pressure {
    pub median_bar_by_step: Vec<(Option<String>, f64)>,
}

impl Pressure {
    pub fn compute(set: &ShotSet) -> Self {
        let frames: Vec<_> = set.shot_frames().collect();
        let steps = frames.chunk_by(|a, b| {
            a.process.phase == b.process.phase && a.process.label == b.process.label
        });
        let median_bar_by_step = steps
            .map(|step| {
                let mut pressures: Vec<_> =
                    step.iter().map(|frame| frame.current_pressure).collect();
                pressures.sort_unstable_by(f64::total_cmp);
                let lower = pressures[(pressures.len() - 1) / 2];
                let upper = pressures[pressures.len() / 2];
                (step[0].process.label.clone(), f64::midpoint(lower, upper))
            })
            .collect();
        Self { median_bar_by_step }
    }
}

/// temperature changes
#[derive(Debug, Serialize, Deserialize)]
pub struct Temperature {
    pub start_c: Option<f64>,
    pub change_c: Option<f64>,
}

impl Temperature {
    pub fn compute(set: &ShotSet) -> Self {
        let mut temperatures = set.shot_frames().map(|frame| frame.current_temperature);
        let start_c = temperatures.next();
        let change_c = start_c.zip(temperatures.last()).map(|(start, end)| end - start);
        Self { start_c, change_c }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Flow {
    pub start_g_per_s: Option<f64>,
    pub end_g_per_s: Option<f64>,
}

impl Flow {
    pub fn compute(set: &ShotSet) -> Self {
        let mut flows = set
            .shot_frames()
            .filter(|frame| frame.process.phase == Some(Brew))
            .map(|frame| frame.current_flow);
        Self { start_g_per_s: flows.next(), end_g_per_s: flows.last() }
    }
}
