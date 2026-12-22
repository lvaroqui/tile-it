//! Floor plan and tiling data structures, and the computations on them.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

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
        Ok(serde_json::to_string_pretty(self)?)
    }

    pub fn from_json(json: &str) -> Result<Self> {
        Ok(serde_json::from_str(json)?)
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

    #[test]
    fn invalid_json_is_an_error() {
        assert!(matches!(
            FloorPlan::from_json("{\"nope\": 1}"),
            Err(Error::Json(_))
        ));
    }
}
