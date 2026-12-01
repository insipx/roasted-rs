//! Trait for extracting shot features from Gaggimate telemetry data

pub trait Feature {
    fn compute(&self, traces: ShotSet);
}

mod brew_yield;
mod flow;
mod pressure;
mod temperature;
mod timing;

pub use brew_yield::*;
pub use flow::*;
pub use pressure::*;
use roasted_types::daemon::ShotSet;
pub use temperature::*;
pub use timing::*;
