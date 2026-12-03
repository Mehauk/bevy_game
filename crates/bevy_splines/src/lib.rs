mod arc;
mod channel;
mod curve;
mod frame;
#[cfg(feature = "gizmos")]
mod gizmos;
mod mesh;
mod network;
mod query;
mod stamp;

pub use arc::{ArcConfig, ArcSample, SampledSpline};
pub use channel::{
    ChannelInterp, CorridorProfile, ProfileSample, SplineChannel, SplineKey, SplineLerp,
};
pub use curve::{SplineError, SplineKind, SplineSpec};
pub use frame::{FrameMode, ParallelTransport, SplineFrame};
#[cfg(feature = "gizmos")]
pub use gizmos::{Spline, SplineGizmoPlugin};
pub use mesh::{
    CrossSection, ExtrudeConfig, ProfilePoint, extrude_corridor, mesh_indices, mesh_normals,
    mesh_positions, mesh_uvs,
};
pub use network::{EdgeId, NetworkEdge, NetworkNode, NodeId, SplineNetwork};
pub use query::{SplineHit, SplineSpatialIndex};
pub use stamp::{HeightGridMut, StampConfig, StampMode, enforce_downhill, stamp_corridor};
