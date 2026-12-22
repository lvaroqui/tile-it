//! The on-disk envelope of a floor plan.

use serde::{Deserialize, Serialize};

use crate::FloorPlan;

/// A floor plan in any schema version ever written to disk.
///
/// This is what gets serialized, tagged by a `version` field, so that files
/// written by older versions of the app stay readable.
///
/// The last variant always holds the current [`FloorPlan`]; the others hold
/// the frozen schemas of [`crate::legacy`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "version")]
pub enum VersionedFloorPlan {
    V1(FloorPlan),
}

impl VersionedFloorPlan {
    /// Upgrade through every schema version up to the current one.
    ///
    /// Each legacy arm upgrades to the next version only and recurses, so a
    /// schema never has to know about more than its direct predecessor:
    ///
    /// ```ignore
    /// Self::V1(plan) => Self::V2(plan.into()).into_latest(),
    /// Self::V2(plan) => plan,
    /// ```
    pub fn into_latest(self) -> FloorPlan {
        match self {
            Self::V1(plan) => plan,
        }
    }
}

impl From<FloorPlan> for VersionedFloorPlan {
    fn from(plan: FloorPlan) -> Self {
        Self::V1(plan)
    }
}
