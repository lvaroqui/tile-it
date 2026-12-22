//! Floor plan and tiling data structures, and the computations on them.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

pub mod legacy;
mod versioned;

pub use versioned::VersionedFloorPlan;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("invalid floor plan file: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The shape of a room to tile.
///
/// Placeholder: for now a floor plan is only a description.
///
/// This is always the latest schema. It is never serialized bare, but wrapped
/// in a [`VersionedFloorPlan`]. Once the app is released, a change that breaks
/// its serialized form needs a new schema version, see [`legacy`]. Until then
/// the first version is edited in place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloorPlan {
    pub description: String,
}

impl FloorPlan {
    pub fn dummy() -> Self {
        Self {
            description: "Dummy floor plan".to_owned(),
        }
    }

    pub fn to_json(&self) -> Result<String> {
        let versioned = VersionedFloorPlan::from(self.clone());
        Ok(serde_json::to_string_pretty(&versioned)?)
    }

    pub fn from_json(json: &str) -> Result<Self> {
        let versioned: VersionedFloorPlan = serde_json::from_str(json)?;
        Ok(versioned.into_latest())
    }

    pub fn save(&self, path: impl AsRef<Path>) -> Result<()> {
        Ok(fs::write(path, self.to_json()?)?)
    }

    pub fn load(path: impl AsRef<Path>) -> Result<Self> {
        Self::from_json(&fs::read_to_string(path)?)
    }
}

impl Default for FloorPlan {
    fn default() -> Self {
        Self::dummy()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip() {
        let plan = FloorPlan {
            description: "Kitchen".to_owned(),
        };
        let json = plan.to_json().unwrap();
        assert_eq!(FloorPlan::from_json(&json).unwrap(), plan);
    }

    #[test]
    fn file_round_trip() {
        let path = std::env::temp_dir().join(format!("tile-it-test-{}.json", std::process::id()));
        let plan = FloorPlan::dummy();
        plan.save(&path).unwrap();
        let loaded = FloorPlan::load(&path);
        fs::remove_file(&path).unwrap();
        assert_eq!(loaded.unwrap(), plan);
    }

    /// Pins the on-disk format: once the app is released, this exact file must
    /// stay loadable forever.
    #[test]
    fn loads_a_v1_file() {
        let plan = FloorPlan::from_json(r#"{"version": "V1", "description": "Kitchen"}"#).unwrap();
        assert_eq!(plan.description, "Kitchen");
    }

    #[test]
    fn saves_the_latest_version() {
        let json: serde_json::Value =
            serde_json::from_str(&FloorPlan::dummy().to_json().unwrap()).unwrap();
        assert_eq!(json["version"], "V1");
    }

    #[test]
    fn rejects_an_unversioned_file() {
        let result = FloorPlan::from_json(r#"{"description": "Kitchen"}"#);
        assert!(matches!(result, Err(Error::Json(_))));
    }

    #[test]
    fn rejects_an_unknown_version() {
        let result = FloorPlan::from_json(r#"{"version": "V999", "description": "Kitchen"}"#);
        assert!(matches!(result, Err(Error::Json(_))));
    }
}
