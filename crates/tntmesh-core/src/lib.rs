#![forbid(unsafe_code)]

pub mod calibration;
pub mod decoration;
mod geometry;
pub mod mesh_health;
mod model;
pub mod print_layout;
mod project;
pub mod stl;

pub use geometry::{Connector, Plane, connect, example_figure, split, validate_solid};
pub use model::{Bounds, Mesh, Transform};
pub use project::{Joint, Object, Printer, Project, load, save};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("File I/O: {0}")]
    Io(#[from] std::io::Error),
    #[error("Project data: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Invalid(&'static str),
    #[error("{part} cannot fit the {printer} print volume in either horizontal orientation")]
    PrintVolume { part: String, printer: &'static str },
    #[error("The solid could not be processed: {0}")]
    Geometry(#[from] manifold_csg::CsgError),
}

pub type Result<T> = std::result::Result<T, Error>;
