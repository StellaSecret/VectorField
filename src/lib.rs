//! Vector-field puzzle game core. Nothing in this crate touches rendering or UI,
//! so every module (and every gameplay mode) can be tested headlessly.
pub mod catalog;
pub mod field;
pub mod level;
pub mod levels;
pub mod modes;
pub mod save;
pub mod sim;
pub mod validate;
pub mod validate_combo;
pub mod validate_probe;
pub mod validate_scout;
pub mod validate_shape;
pub mod validate_steer;
pub mod validate_survey;
pub mod validate_sync;

pub use field::{v2, Field, Layer, SourceKind, Term, V2};
pub use level::{
    Challenge, Chapter, Companion, GustDirs, Level, Reveal, Rules, ScoutAct, ScoutRules, Slot,
    SteerSources, SurveyGoal, SyncCond, TempoProbe, Zone,
};
pub use sim::{simulate, Outcome, Rect, Region, RegionKind, SimConfig, Trajectory};
