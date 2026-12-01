use std::fs;

use glam::DVec3;
use tntmesh_core::{
    Connector, Plane, Printer, Project, example_figure, load, save, stl, validate_solid,
};

#[test]
fn scale_cut_connect_reopen_and_export_a_figure() -> Result<(), Box<dyn std::error::Error>> {
    let paths = tempfile::tempdir()?;
    let input = paths.path().join("figure.stl");
    let original = example_figure()?;
    stl::write(&input, &original, false)?;
    let imported = stl::read(&input)?;
    let initial_height = imported.bounds().size().z;
    let mut project = Project::default();
    let source = project.add("Test figure".to_owned(), imported, true)?;
    let object = project.object_mut(source).ok_or("source missing")?;
    object.transform.scale *= 120.0 / initial_height;
    assert!((object.bounds().size().z - 120.0).abs() < 1e-8);
    assert!(Printer::Mars5Ultra.contains(object.bounds()));
    let cut = Plane::through(DVec3::Z, DVec3::Z * 75.0)?;
    let pieces = project.cut(source, cut)?;
    let connector = Connector::default();
    assert!(
        project
            .add_connector(pieces[0], DVec3::new(50.0, 0.0, 75.0), connector)
            .is_err()
    );
    assert!(project.joints[0].connector.is_none());
    project.add_connector(pieces[0], DVec3::Z * 75.0, connector)?;
    assert!(!project.object(source).ok_or("source missing")?.visible);
    assert!(
        (project
            .object(source)
            .ok_or("source missing")?
            .mesh
            .bounds()
            .size()
            .z
            - initial_height)
            .abs()
            < 1e-8
    );
    let saved = paths.path().join("figure.tntmesh");
    save(&saved, &project)?;
    fs::remove_file(&input)?;
    let reopened = load(&saved)?;
    assert!(reopened.joints[0].connector.is_some());
    for (index, id) in pieces.into_iter().enumerate() {
        let object = reopened.object(id).ok_or("missing piece")?;
        let file = paths.path().join(format!("piece-{index}.stl"));
        let expected = validate_solid(&object.mesh)?;
        stl::write(&file, &object.mesh, false)?;
        assert!(stl::write(&file, &object.mesh, false).is_err());
        let actual = stl::read(&file)?;
        assert!((validate_solid(&actual)? - expected).abs() < expected * 1e-5);
        assert!(
            (actual.bounds().size() - object.mesh.bounds().size())
                .abs()
                .max_element()
                < 0.0001
        );
    }
    Ok(())
}

#[test]
fn reads_ascii_stl_and_rejects_a_truncated_facet() -> Result<(), Box<dyn std::error::Error>> {
    let paths = tempfile::tempdir()?;
    let file = paths.path().join("triangle.stl");
    let partial =
        "solid test\nfacet normal 0 0 1\nouter loop\nvertex 0 0 0\nvertex 1 0 0\nvertex 0 1 0\n";
    fs::write(
        &file,
        format!("{partial}endloop\nendfacet\nendsolid test\n"),
    )?;
    let mesh = stl::read(&file)?;
    assert_eq!(mesh.triangles().len(), 1);
    assert!(validate_solid(&mesh).is_err());
    fs::write(&file, partial)?;
    assert!(stl::read(&file).is_err());
    Ok(())
}
