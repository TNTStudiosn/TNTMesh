use manifold_csg::Manifold;
use serde::{Deserialize, Serialize};

use crate::{
    Error, Mesh, Object, Result,
    geometry::{from_solid, to_solid},
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Operation {
    #[default]
    Union,
    Difference,
    Intersection,
    Divide,
    Extract,
}

impl Operation {
    pub const ALL: [Self; 5] = [
        Self::Union,
        Self::Difference,
        Self::Intersection,
        Self::Divide,
        Self::Extract,
    ];

    pub(crate) fn result_count(self, count: usize) -> bool {
        match self {
            Self::Union | Self::Difference | Self::Intersection => count == 1,
            Self::Divide => count == 2,
            Self::Extract => (1..=3).contains(&count),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    Merged,
    Target,
    Shared,
    Tool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Edit {
    pub target: u64,
    pub tool: u64,
    pub operation: Operation,
    pub results: Vec<u64>,
}

pub const NO_OVERLAP: &str = "The selected solids have no shared volume";
pub const EMPTY_TARGET: &str = "The tool covers the entire target";
pub const INVALID_TARGET: &str = "The target must be a closed solid";
pub const INVALID_TOOL: &str = "The tool must be a closed solid";

pub(crate) fn build(
    target: &Object,
    tool: &Object,
    operation: Operation,
    checkpoint: &impl Fn() -> Result<()>,
) -> Result<Vec<(Region, Mesh)>> {
    checkpoint()?;
    let target = to_solid(&target.mesh.transformed(target.transform)?)
        .map_err(|_| Error::Invalid(INVALID_TARGET))?;
    checkpoint()?;
    let tool = to_solid(&tool.mesh.transformed(tool.transform)?)
        .map_err(|_| Error::Invalid(INVALID_TOOL))?;
    checkpoint()?;

    let regions = match operation {
        Operation::Union => vec![(Region::Merged, target.union(&tool))],
        Operation::Intersection => {
            let overlap = target.intersection(&tool);
            require_volume(&overlap, NO_OVERLAP)?;
            vec![(Region::Shared, overlap)]
        }
        Operation::Difference | Operation::Divide | Operation::Extract => {
            let (overlap, remaining) = target.split(&tool);
            require_volume(&overlap, NO_OVERLAP)?;
            checkpoint()?;
            if operation == Operation::Extract {
                remaining.status()?;
                let mut regions = vec![(Region::Shared, overlap)];
                if !remaining.is_empty() {
                    regions.push((Region::Target, remaining));
                }
                let remaining_tool = tool.difference(&target);
                remaining_tool.status()?;
                if !remaining_tool.is_empty() {
                    regions.push((Region::Tool, remaining_tool));
                }
                regions
            } else {
                require_volume(&remaining, EMPTY_TARGET)?;
                let mut regions = vec![(Region::Target, remaining)];
                if operation == Operation::Divide {
                    regions.push((Region::Shared, overlap));
                }
                regions
            }
        }
    };

    regions
        .into_iter()
        .map(|(region, solid)| {
            checkpoint()?;
            let mesh = from_solid(&solid)?;
            Ok((region, mesh))
        })
        .collect()
}

fn require_volume(solid: &Manifold, empty_error: &'static str) -> Result<()> {
    solid.status()?;
    if solid.is_empty() || solid.volume() <= 0.0 {
        return Err(Error::Invalid(empty_error));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::{cell::Cell, fs};

    use glam::DVec3;

    use super::*;
    use crate::{Printer, Project, load, save, stl, three_mf, validate_solid};

    fn boxes(translation: f64) -> Result<(Project, u64, u64)> {
        let mut project = Project::default();
        let mesh = from_solid(&Manifold::cube(20.0, 20.0, 20.0, true))?;
        let target = project.add("Target box".into(), mesh.clone(), true)?;
        let tool = project.add("Tool box".into(), mesh, true)?;
        let position = &mut project.object_mut(tool).unwrap().transform;
        position.position.x = translation;
        position.scale.x = -1.0;
        Ok((project, target, tool))
    }

    fn label(region: Region) -> String {
        format!("{region:?}")
    }

    #[test]
    fn boolean_modes_produce_closed_solids_and_preserve_operand_assignments() -> Result<()> {
        let (mut project, target, tool) = boxes(10.0)?;
        let tool_assignment = &mut project.object_mut(tool).unwrap().print_assignment;
        tool_assignment.printer = Some(Printer::BambuA1Mini);
        tool_assignment.material = Some("PETG".into());
        let expected = [
            vec![(Region::Merged, 12_000.0)],
            vec![(Region::Target, 4_000.0)],
            vec![(Region::Shared, 4_000.0)],
            vec![(Region::Target, 4_000.0), (Region::Shared, 4_000.0)],
            vec![
                (Region::Shared, 4_000.0),
                (Region::Target, 4_000.0),
                (Region::Tool, 4_000.0),
            ],
        ];
        for (operation, expected) in Operation::ALL.into_iter().zip(expected) {
            let mut draft = project.clone();
            let results = draft.apply_boolean(target, tool, operation, label, || Ok(()))?;
            assert_eq!(results.len(), expected.len());
            for ((id, region), (expected_region, volume)) in results.into_iter().zip(expected) {
                assert_eq!(region, expected_region);
                let piece = draft.object(id).unwrap();
                let source = project
                    .object(if region == Region::Tool { tool } else { target })
                    .unwrap();
                assert_eq!(piece.print_assignment, source.print_assignment);
                assert!(
                    (validate_solid(&piece.mesh)? - volume).abs() < 1e-6,
                    "{operation:?} / {region:?}"
                );
            }
            for id in [target, tool] {
                let source = project.object(id).unwrap();
                let retained = draft.object(id).unwrap();
                assert!(!retained.visible);
                assert!(std::sync::Arc::ptr_eq(&source.mesh, &retained.mesh));
                assert_eq!(retained.transform, source.transform);
            }
        }
        Ok(())
    }

    #[test]
    fn empty_and_canceled_results_leave_the_project_intact() -> Result<()> {
        let (mut project, a, b) = boxes(20.0)?;
        let before = serde_json::to_vec(&project)?;
        assert!(matches!(
            project.apply_boolean(a, b, Operation::Divide, label, || Ok(())),
            Err(Error::Invalid(NO_OVERLAP))
        ));
        assert_eq!(serde_json::to_vec(&project)?, before);
        let (mut project, a, b) = boxes(0.0)?;
        let before = serde_json::to_vec(&project)?;
        assert!(matches!(
            project.apply_boolean(a, b, Operation::Difference, label, || Ok(())),
            Err(Error::Invalid(EMPTY_TARGET))
        ));
        assert_eq!(serde_json::to_vec(&project)?, before);
        assert_eq!(
            project
                .apply_boolean(a, b, Operation::Extract, label, || Ok(()))?
                .len(),
            1
        );

        let (mut project, a, b) = boxes(10.0)?;
        let before = serde_json::to_vec(&project)?;
        let checkpoints = Cell::new(0);
        let result = project.apply_boolean(a, b, Operation::Divide, label, || {
            checkpoints.set(checkpoints.get() + 1);
            if checkpoints.get() == 8 {
                Err(Error::Invalid("Operation canceled"))
            } else {
                Ok(())
            }
        });
        assert!(matches!(result, Err(Error::Invalid("Operation canceled"))));
        assert_eq!(serde_json::to_vec(&project)?, before);
        Ok(())
    }

    #[test]
    fn project_round_trip_preserves_operation_relationships_and_exports_derived_parts() -> Result<()>
    {
        let (mut project, a, b) = boxes(10.0)?;
        let results = project.apply_boolean(a, b, Operation::Divide, label, || Ok(()))?;
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("boolean.tntmesh");
        save(&path, &project)?;
        let mut bytes = fs::read(&path)?;
        assert_eq!(&bytes[..8], b"TNTM\x07\0\0\0");
        let restored = load(&path)?;
        assert_eq!(restored.boolean_edits(), project.boolean_edits());
        assert_eq!(
            restored
                .objects
                .iter()
                .filter(|object| object.visible)
                .count(),
            2
        );
        let path_stl = folder.path().join("target.stl");
        let outer = restored.object(results[0].0).unwrap();
        stl::write(&path_stl, &outer.mesh, false)?;
        assert!((validate_solid(&stl::read(&path_stl)?)? - 4_000.0).abs() < 1e-6);
        let path_3mf = folder.path().join("pieces.3mf");
        three_mf::write(
            &path_3mf,
            &restored,
            three_mf::Scope::Assembly { selected: None },
            false,
            || Ok(()),
        )?;
        assert!(path_3mf.metadata()?.len() > 0);
        bytes[4] = 6;
        fs::write(&path, bytes)?;
        assert!(load(&path).is_err());

        let mut chained = restored;
        let outer = results[0].0;
        let additional = chained.add(
            "New cutter".into(),
            from_solid(&Manifold::cube(6.0, 6.0, 6.0, false))?,
            false,
        )?;
        chained.object_mut(additional).unwrap().transform.position = DVec3::new(-3.0, -3.0, 1.0);
        chained.apply_boolean(outer, additional, Operation::Difference, label, || Ok(()))?;
        save(&path, &chained)?;
        assert_eq!(load(&path)?.boolean_edits().len(), 2);
        Ok(())
    }
}
