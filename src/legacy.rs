//! Frozen schemas of past floor plan versions, kept to read old files.
//!
//! Nothing here yet: the current [`crate::FloorPlan`] is still the first
//! version, and as long as the app has no release it is edited in place, as no
//! file to stay compatible with exists.
//!
//! From the first release on, when a change to [`crate::FloorPlan`] breaks its
//! serialized form:
//!
//! 1. Copy the struct as it is, with the types it uses, here as
//!    `FloorPlanV<n>`, and never change it again.
//! 2. Implement `From<FloorPlanV<n - 1>> for FloorPlanV<n>` on the copy, moved
//!    from the `From<FloorPlanV<n - 1>> for FloorPlan` it replaces.
//! 3. Change [`crate::FloorPlan`] and implement `From<FloorPlanV<n>>` for it.
//! 4. In [`crate::VersionedFloorPlan`], point `V<n>` to the copy, add
//!    `V<n + 1>` for [`crate::FloorPlan`], and update `into_latest` and
//!    `From<FloorPlan>`.
//! 5. Add a test loading a literal `V<n>` file.
