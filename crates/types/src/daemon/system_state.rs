use alloc::string::String;

use super::*;

/// State snapshot about the overall Gaggimate system.
#[derive(Default, Clone, Debug, PartialEq)]
#[cfg_attr(feature = "db", derive(diesel::Insertable, diesel::Queryable, diesel::Selectable))]
#[cfg_attr(feature = "db", diesel(table_name = roasted_db_schema::schema::gaggimate_status_frames))]
#[cfg_attr(feature = "db", diesel(check_for_backend(diesel::sqlite::Sqlite)))]
pub struct GaggimateSystemState {
    ///  Current phase.
    #[cfg_attr(feature = "db", diesel(column_name = "system_phase"))]
    pub phase: SystemPhase,
    /// Display message
    pub message: Option<String>,
    /// Controller error code if any
    pub error_code: Option<i64>,
}
