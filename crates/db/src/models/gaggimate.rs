use bon::Builder;
use diesel::prelude::*;
use roasted_types::{
    daemon::{GaggimateState, GaggimateSystemState},
    db::UUID,
    ws::gaggimate::{MachineMode, ProcessStatus},
};

/// A stored row from `gaggimate_status_frames`.
#[derive(Debug, Clone, Identifiable, Queryable, Selectable)]
#[diesel(table_name = roasted_db_schema::schema::gaggimate_status_frames)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct StatusFrame {
    /// Autoincrementing ID of the frame from SQLite
    pub id: Option<i32>,
    /// Unique ShotID for entire frameset
    pub shot_id: UUID,
    /// frame/measurements of the current process (brew/infusion/etc)
    #[diesel(embed)]
    pub process: ProcessStatus,
    /// Current boiler temperature
    pub current_temperature: f64,
    /// Target temperature set by profile
    pub target_temperature: f64,
    pub current_pressure: f64,
    pub current_flow: f64,
    pub current_weight: f64,
    pub bluetooth_weight: f64,
    pub scale_connected: bool,
    #[diesel(embed)]
    pub system_state: GaggimateSystemState,
    pub target_pressure: f64,
    pub machine_mode: MachineMode,
    pub profile_label: String,
    pub pressure_capable: bool,
    pub dimming_capable: bool,
}

impl StatusFrame {
    /// Move the stored telemetry into a Gaggimate state snapshot.
    pub fn into_state(self) -> GaggimateState {
        GaggimateState {
            process: self.process,
            current_temperature: self.current_temperature,
            target_temperature: self.target_temperature,
            current_pressure: self.current_pressure,
            current_flow: self.current_flow,
            current_weight: self.current_weight,
            bluetooth_weight: self.bluetooth_weight,
            scale_connected: self.scale_connected,
            system_state: self.system_state,
            warnings: Vec::new(),
            target_pressure: self.target_pressure,
            machine_mode: self.machine_mode,
            profile_label: self.profile_label,
            pressure_capable: self.pressure_capable,
            dimming_capable: self.dimming_capable,
        }
    }
}

#[derive(Debug, Clone, Insertable, Builder)]
#[diesel(table_name = roasted_db_schema::schema::gaggimate_status_frames)]
#[diesel(check_for_backend(diesel::sqlite::Sqlite))]
pub struct NewStatusFrame<'a> {
    shot_id: &'a UUID,
    #[diesel(embed)]
    state: &'a GaggimateState,
}
