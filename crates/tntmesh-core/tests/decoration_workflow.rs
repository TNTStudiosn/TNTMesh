use glam::DVec3;
use tntmesh_core::{
    Project,
    decoration::{DEFAULT_FONT, Placement, Stencil, SurfaceMode, read_svg},
    example_figure, load, save, stl, validate_solid,
};

#[test]
fn decorates_a_figure_with_text_and_svg_then_reopens_exported_solids()
-> Result<(), Box<dyn std::error::Error>> {
    let files = tempfile::tempdir()?;
    let svg = files.path().join("ring.svg");
    std::fs::write(
        &svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 20 20" width="20" height="20"><path fill-rule="evenodd" d="M1 1H19V19H1Z M6 6H14V14H6Z"/></svg>"#,
    )?;
    let mut project = Project::default();
    let mesh = example_figure()?;
    let original_volume = validate_solid(&mesh)?;
    let top = mesh.bounds().max.z;
    let origin = project.add("Figure".to_owned(), mesh, false)?;
    let text = Stencil::text("O", DEFAULT_FONT, 12.0)?;
    let placement = Placement::new(DVec3::Z * top, DVec3::Z, DVec3::X)?;
    let labeled =
        project.decorate_surface(origin, &text, placement, SurfaceMode::Raised, 1.2, "O")?;
    let symbol = read_svg(&svg, 4.0)?;
    let floor = Placement::new(DVec3::new(18.0, 0.0, 9.0), DVec3::Z, DVec3::X)?;
    project.decorate_surface(
        labeled,
        &symbol,
        floor,
        SurfaceMode::Inlay { clearance: 0.18 },
        1.3,
        "Insert",
    )?;
    let saved = files.path().join("decoration.tntmesh");
    save(&saved, &project)?;
    let restored = load(&saved)?;
    let original = restored.object(origin).ok_or("Missing source")?;
    assert!(!original.visible);
    assert!((validate_solid(&original.mesh)? - original_volume).abs() < 1e-8);
    let visible: Vec<_> = restored
        .objects
        .iter()
        .filter(|object| object.visible)
        .collect();
    assert_eq!(visible.len(), 2);
    for (index, item) in visible.iter().enumerate() {
        let path = files.path().join(format!("part-{index}.stl"));
        stl::write(&path, &item.mesh, false)?;
        let copy = stl::read(&path)?;
        let volume = validate_solid(&item.mesh)?;
        assert!((validate_solid(&copy)? - volume).abs() <= volume * 1e-5);
    }
    Ok(())
}
