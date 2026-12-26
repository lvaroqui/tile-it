//! Floor plan and tiling data structures, and the computations on them.

use std::{fs, io, path::Path};

use serde::{Deserialize, Serialize};

mod floor;
mod geometry;
pub mod legacy;
mod outline;
mod plinths;
mod solver;
mod tiling;
mod versioned;

pub use floor::Region;
pub use geometry::{Point, Vector, crosses_box};
pub use outline::{Corner, Edge, Orientation, Outline, Rotation};
pub use plinths::{Bar, EndCut, JointCut, PlinthJoints, PlinthPiece, PlinthSettings, Plinths};
pub use solver::{Conflict, Pin};
pub use tiling::{
    CutPiece, CutTile, LaidTile, Layout, Measure, Offcuts, Offset, Pattern, PatternSettings, Tile,
    Tiling,
};
pub use versioned::VersionedFloorPlan;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("invalid floor plan file: {0}")]
    Json(#[from] serde_json::Error),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;

/// The shape of a room to tile, and how it is tiled.
///
/// This is always the latest schema. It is never serialized bare, but wrapped
/// in a [`VersionedFloorPlan`]. Once the app is released, a change that breaks
/// its serialized form needs a new schema version, see [`legacy`]. Until then
/// the first version is edited in place.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FloorPlan {
    pub outline: Outline,
    /// The gap left between the flooring and the edges of the outline that
    /// do not set their own [inset](Edge::inset), in millimeters.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub default_inset: f64,
    #[serde(default)]
    pub tiling: Tiling,
    #[serde(default)]
    pub plinths: PlinthSettings,
}

fn is_zero(value: &f64) -> bool {
    *value == 0.0
}

impl FloorPlan {
    /// An L-shaped room, with a few pins matching its geometry.
    pub fn dummy() -> Self {
        let mut corners = vec![
            Corner::at(0.0, 0.0),
            Corner::at(4000.0, 0.0),
            Corner::at(4000.0, 2000.0),
            Corner::at(2500.0, 2000.0),
            Corner::at(2500.0, 3000.0),
            Corner::at(0.0, 3000.0),
        ];
        corners[0].angle = Some(90.0);
        corners[0].edge = Edge {
            length: Some(4000.0),
            orientation: Some(Orientation::Horizontal),
            ..Edge::default()
        };
        corners[1].edge.orientation = Some(Orientation::Vertical);
        corners[3].angle = Some(270.0);
        Self {
            outline: Outline { corners },
            default_inset: 0.0,
            tiling: Tiling::default(),
            plinths: PlinthSettings::default(),
        }
    }

    /// The surface the flooring covers, see [`Outline::floor`].
    pub fn floor(&self) -> Vec<Region> {
        self.outline.floor(self.default_inset)
    }

    /// Turn the outline, see [`Outline::rotate`], and the tiling with it.
    pub fn rotate(&mut self, rotation: Rotation) {
        self.outline.rotate(rotation);
        self.tiling.rotate(rotation);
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
        let plan = FloorPlan::dummy();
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
        let json = r#"{
            "version": "V1",
            "outline": {
                "corners": [
                    {
                        "position": { "x": 0.0, "y": 0.0 },
                        "angle": 90.0,
                        "edge": { "length": 1000.0, "orientation": "Horizontal" }
                    },
                    { "position": { "x": 1000.0, "y": 0.0 }, "edge": {} },
                    { "position": { "x": 0.0, "y": 1000.0 } }
                ]
            }
        }"#;
        let mut corners = vec![
            Corner::at(0.0, 0.0),
            Corner::at(1000.0, 0.0),
            Corner::at(0.0, 1000.0),
        ];
        corners[0].angle = Some(90.0);
        corners[0].edge = Edge {
            length: Some(1000.0),
            orientation: Some(Orientation::Horizontal),
            ..Edge::default()
        };
        let expected = FloorPlan {
            outline: Outline { corners },
            default_inset: 0.0,
            tiling: Tiling::default(),
            plinths: PlinthSettings::default(),
        };
        assert_eq!(FloorPlan::from_json(json).unwrap(), expected);
    }

    #[test]
    fn saves_the_latest_version() {
        let json: serde_json::Value =
            serde_json::from_str(&FloorPlan::dummy().to_json().unwrap()).unwrap();
        assert_eq!(json["version"], "V1");
    }

    #[test]
    fn rejects_an_unversioned_file() {
        let result = FloorPlan::from_json(r#"{"outline": {"corners": []}}"#);
        assert!(matches!(result, Err(Error::Json(_))));
    }

    #[test]
    fn rejects_an_unknown_version() {
        let result = FloorPlan::from_json(r#"{"version": "V999", "outline": {"corners": []}}"#);
        assert!(matches!(result, Err(Error::Json(_))));
    }

    #[test]
    fn the_default_inset_is_saved_when_there_is_one() {
        let mut plan = FloorPlan::dummy();
        assert!(!plan.to_json().unwrap().contains("default_inset"));
        plan.default_inset = 8.0;
        let json = plan.to_json().unwrap();
        assert!(json.contains("default_inset"));
        assert_eq!(FloorPlan::from_json(&json).unwrap(), plan);
        let bare: f64 = FloorPlan::dummy().floor().iter().map(Region::area).sum();
        let inset: f64 = plan.floor().iter().map(Region::area).sum();
        assert!(inset < bare);
    }
}
