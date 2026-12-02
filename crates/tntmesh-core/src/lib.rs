#![forbid(unsafe_code)]

pub mod boolean;
pub mod calibration;
pub mod decoration;
pub mod dimensional;
mod geometry;
pub mod material;
pub mod mesh_health;
mod model;
pub mod pattern;
pub mod primitive;
pub mod print_layout;
pub mod printer;
mod project;
pub mod stl;
pub mod three_mf;

pub use geometry::{Connector, Plane, connect, example_figure, split, validate_solid};
pub use model::{Bounds, Mesh, Transform};
pub use printer::Printer;
pub use project::{Joint, Object, Project, load, save};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("File I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("3MF archive: {0}")]
    Archive(#[from] zip::result::ZipError),
    #[error("Project data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{part} cannot fit the {printer} print volume with the tested orientations")]
    PrintVolume { part: String, printer: String },
    #[error("{part} cannot be exported as a closed 3MF solid: {source}")]
    ExportSolid { part: String, source: Box<Self> },
    #[error("The solid could not be processed: {0}")]
    Geometry(#[from] manifold_csg::CsgError),
}

pub type Result<T> = std::result::Result<T, Error>;
