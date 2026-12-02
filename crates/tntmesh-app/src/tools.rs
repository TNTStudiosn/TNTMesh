use eframe::egui::{self, Color32, Key, RichText};
use glam::DVec3;
use tntmesh_core::{
    Connector, Plane, Transform, calibration::Key as CalibrationKey, stl, three_mf, validate_solid,
};

use crate::{
    app::{App, Lang, Tool},
    work::{Job, Outcome},
};

impl App {
    pub fn inspector(&mut self, ui: &mut egui::Ui) {
        if self.printing {
            self.print_inspector(ui);
            return;
        }
        if self.tool == Tool::Boolean {
            self.boolean_controls(ui);
            return;
        }
        let tool_name = match self.tool {
            Tool::Select => self.t("Properties", "Propiedades"),
            Tool::Transform => self.t("Transform", "Transformar"),
            Tool::Cut => self.t("Straight cut", "Corte recto"),
            Tool::Connect => self.t("Pin and socket", "Espiga y cavidad"),
            Tool::Inspect => self.t("Print check", "Revisión de impresión"),
            Tool::Calibration | Tool::Boolean => return,
            Tool::Decoration => self.t("Text and SVG", "Texto y SVG"),
            Tool::Shapes => self.t("Solid shapes", "Formas sólidas"),
        };
        ui.heading(tool_name);
        ui.add_space(6.);
        if let Some(id) = self.selected {
            let bounds = self.selected_bounds.expect("selected object bounds");
            let size = bounds.size();
            ui.label(
                RichText::new(
                    self.project
                        .object(id)
                        .expect("selection exists")
                        .name
                        .as_str(),
                )
                .strong(),
            );
            ui.monospace(format!("{:.2} × {:.2} × {:.2} mm", size.x, size.y, size.z));
            let fits = self.display_printer().contains(bounds);
            ui.label(if fits {
                RichText::new(self.t("Inside print volume", "Dentro del volumen")).color(
                    if self.light {
                        Color32::from_rgb(24, 111, 78)
                    } else {
                        Color32::from_rgb(139, 215, 174)
                    },
                )
            } else {
                RichText::new(self.t("Outside print volume", "Fuera del volumen"))
                    .color(ui.visuals().warn_fg_color)
            });
            ui.add_space(7.);
            match self.tool {
                Tool::Select | Tool::Decoration | Tool::Shapes => {}
                Tool::Transform => {
                    self.transform_controls(ui, id);
                    ui.separator();
                    self.pattern_controls(ui, id);
                }
                Tool::Cut => self.cut_controls(ui, id),
                Tool::Connect => self.connector_controls(ui, id),
                Tool::Inspect => self.inspect_controls(ui, id),
                Tool::Calibration | Tool::Boolean => return,
            }
            ui.separator();
        }
        if self.tool == Tool::Decoration {
            self.decoration_controls(ui);
            ui.separator();
        }
        if self.tool == Tool::Shapes {
            self.primitive_controls(ui);
            ui.separator();
        }
        self.printer_controls(ui);
    }

    pub(crate) fn printer_controls(&mut self, ui: &mut egui::Ui) {
        ui.label(
            RichText::new(self.t("Project default printer", "Impresora predeterminada")).strong(),
        );
        let mut printer = self.project.printer.clone();
        egui::ComboBox::from_id_salt("printer")
            .selected_text(printer.name())
            .show_ui(ui, |ui| {
                for option in self.printers.choices() {
                    let name = option.name().to_owned();
                    ui.selectable_value(&mut printer, option, name);
                }
            });
        if printer != self.project.printer {
            let mut project = self.project.clone();
            project.printer = printer.clone();
            self.replace(project, self.selected);
            if self.printing {
                self.fit();
            }
        }
        if !self.printing {
            let displayed = self.display_printer();
            if displayed != &printer {
                ui.label(displayed.name());
            }
            let volume = displayed.size();
            ui.weak(format!(
                "{:.2} × {:.2} × {:.0} mm",
                volume.x, volume.y, volume.z
            ));
            ui.checkbox(
                &mut self.volume_visible,
                self.lang
                    .t("Show print volume", "Mostrar volumen de impresión"),
            );
        }
        if !self.printing && !self.project.joints.is_empty() {
            ui.separator();
            ui.label(RichText::new(self.t("Assembly", "Ensamblaje")).strong());
            ui.add(
                egui::Slider::new(&mut self.explode, 0.0..=80.0)
                    .suffix(" mm")
                    .text(self.lang.t("Spread", "Separación")),
            );
            if self.explode > 0.0
                && ui
                    .button(self.t("Assembled view", "Vista ensamblada"))
                    .clicked()
            {
                self.explode = 0.0;
            }
        }
    }

    fn transform_controls(&mut self, ui: &mut egui::Ui, id: u64) {
        let object = self.project.object(id).expect("selection exists");
        let mut transform = object.transform;
        let lang = self.lang;
        ui.label(lang.t("Position (mm)", "Posición (mm)"));
        vector_inputs(ui, &mut transform.position, 0.2, -1_000_000.0..=1_000_000.0);
        ui.label(lang.t("Rotation (°)", "Rotación (°)"));
        vector_inputs(ui, &mut transform.rotation_deg, 0.5, -3600.0..=3600.0);
        ui.label(lang.t("Scale factor", "Factor de escala"));
        vector_inputs(ui, &mut transform.scale, 0.01, -1000.0..=1000.0);
        ui.add_space(7.);
        measure(
            ui,
            lang.t("Target height", "Altura final"),
            &mut self.scale_height,
            0.1..=5000.0,
        );
        if ui
            .button(lang.t("Scale proportionally", "Escalar proporcionalmente"))
            .clicked()
        {
            let before = transform.bounds(&object.mesh);
            let height = before.size().z;
            if height > 0.0 {
                transform.scale *= self.scale_height / height;
                transform.position.z += before.min.z - transform.bounds(&object.mesh).min.z;
            }
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(lang.t("Place on bed", "Colocar en la cama"))
                .clicked()
            {
                transform.position.z -= transform.bounds(&object.mesh).min.z;
            }
            if ui.button(lang.t("Reset", "Restablecer")).clicked() {
                transform = Transform::default();
            }
        });
        if transform != object.transform {
            if let Err(error) = transform.validate() {
                self.report(error.to_string(), true);
                return;
            }
            let mut project = self.project.clone();
            project.object_mut(id).expect("selection exists").transform = transform;
            self.replace(project, Some(id));
        }
    }

    fn cut_controls(&mut self, ui: &mut egui::Ui, id: u64) {
        ui.weak(self.t(
            "Drag a line in the viewport or enter an axis and position.",
            "Traza una línea en el visor o indica el eje y la posición.",
        ));
        let old_axis = self.cut_axis;
        ui.horizontal(|ui| {
            ui.label(self.t("Axis", "Eje"));
            for (index, name) in ["X", "Y", "Z"].into_iter().enumerate() {
                ui.selectable_value(&mut self.cut_axis, index, name);
            }
        });
        let bounds = self.selected_bounds.expect("selected bounds");
        if old_axis != self.cut_axis {
            self.cut_offset = bounds.center()[self.cut_axis];
            self.cut = None;
        }
        if measure(
            ui,
            self.lang.t("Position", "Posición"),
            &mut self.cut_offset,
            -1_000_000.0..=1_000_000.0,
        ) {
            self.cut = None;
        }
        let normal = [DVec3::X, DVec3::Y, DVec3::Z][self.cut_axis];
        let axis_plane =
            Plane::through(normal, normal * self.cut_offset).expect("valid numeric plane");
        if ui
            .button(self.t("Preview axis cut", "Previsualizar corte por eje"))
            .clicked()
        {
            self.cut = Some(axis_plane);
        }
        if submit(ui, self.t("Apply cut", "Aplicar corte")) {
            let plane = self.cut.unwrap_or(axis_plane);
            let mut project = self.project.clone();
            self.start(ui.ctx(), Job::Cut, move |_| {
                let [a, _] = project.cut(id, plane)?;
                Ok(Outcome::Edited(project, Some(a), false))
            });
        }
    }

    fn connector_controls(&mut self, ui: &mut egui::Ui, id: u64) {
        let Some(joint) = self
            .project
            .joints
            .iter()
            .find(|joint| joint.pieces.contains(&id))
        else {
            ui.weak(self.t(
                "Select a piece created with the Cut tool.",
                "Selecciona una pieza creada con Cortar.",
            ));
            return;
        };
        let plane = joint.plane;
        let lang = self.lang;
        let count = joint.connectors().count();
        if count > 0 {
            ui.label(format!(
                "{} · {count}",
                lang.t("Placed connectors", "Conectores colocados")
            ));
        }
        ui.weak(lang.t(
            "Click the cut surface. Spread the pieces to expose the seam.",
            "Haz clic en la superficie del corte. Separa las piezas para ver la unión.",
        ));
        let spec = &mut self.connector;
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut spec.hexagonal, false, lang.t("Round", "Circular"));
            ui.selectable_value(&mut spec.hexagonal, true, lang.t("Hex", "Hexagonal"));
        });
        connector_dimensions(ui, spec, lang);
        let [piece_a, piece_b] = joint.pieces.map(|id| self.project.object(id));
        let key = (|| {
            let [a, b] = [piece_a?, piece_b?];
            if plane.normal.z.abs() < 0.99985 {
                return None;
            }
            let key_for = |object| {
                CalibrationKey::vertical(
                    self.project.part_printer(object),
                    self.project.part_material(object),
                    *spec,
                )
                .and_then(|key| {
                    key.with_material_profile(self.project.part_material_profile(object))
                })
            };
            let key = key_for(a)?;
            (Some(&key) == key_for(b).as_ref()).then_some(key)
        })();
        let measured = key
            .as_ref()
            .and_then(|key| self.measurements.clearance(key));
        if key != self.fit_key {
            self.fit_key = key;
            spec.radial_clearance =
                measured.unwrap_or_else(|| Connector::default().radial_clearance);
        }
        measure(
            ui,
            lang.t("Clearance per side", "Holgura por lado"),
            &mut spec.radial_clearance,
            0.0..=5.0,
        );
        if let Some(clearance) = measured {
            ui.weak(format!(
                "{} · {} · {clearance:.2} mm",
                lang.t("Calibrated", "Calibrado"),
                piece_a.map_or("", |object| self.project.part_material(object))
            ));
            if (spec.radial_clearance - clearance).abs() > 1.0e-8
                && ui
                    .small_button(lang.t("Use measured clearance", "Usar holgura medida"))
                    .clicked()
            {
                spec.radial_clearance = clearance;
            }
        } else if let [Some(a), Some(b)] = [piece_a, piece_b]
            && self.project.part_printer(a) == self.project.part_printer(b)
            && let Some(clearance) = self
                .project
                .part_material_profile(a)
                .filter(|profile| {
                    Some(*profile) == self.project.part_material_profile(b)
                        && profile.family.technology() == self.project.part_printer(a).technology()
                })
                .and_then(|profile| profile.connector_clearance())
                .or_else(|| self.project.part_printer(a).connector_clearance())
        {
            if ui
                .small_button(lang.t("Use profile clearance", "Usar holgura del perfil"))
                .on_hover_text(format!("{clearance:.3} mm"))
                .clicked()
            {
                spec.radial_clearance = clearance;
            }
        } else {
            ui.weak(lang.t("Estimated clearance", "Holgura estimada"));
        }
        if count == 0
            && ui
                .button(lang.t("Use center of cut", "Usar el centro del corte"))
                .clicked()
            && let Some(source) = self.project.object(joint.source)
        {
            self.connector_at = Some(plane.project(source.bounds().center()));
        }
        if let Some(center) = self.connector_at {
            ui.monospace(format!(
                "{:.2} · {:.2} · {:.2} mm",
                center.x, center.y, center.z
            ));
            if submit(ui, lang.t("Apply connector", "Aplicar conector")) {
                let mut project = self.project.clone();
                let spec = self.connector;
                self.start(ui.ctx(), Job::Connector, move |_| {
                    project.add_connector(id, center, spec)?;
                    Ok(Outcome::Edited(project, Some(id), false))
                });
            }
        }
    }

    fn inspect_controls(&mut self, ui: &mut egui::Ui, id: u64) {
        if ui
            .button(self.t("Analyze mesh edges", "Analizar aristas de la malla"))
            .clicked()
        {
            let mesh = self
                .project
                .object(id)
                .expect("selected object")
                .mesh
                .clone();
            self.start(ui.ctx(), Job::Diagnose, move |_| {
                Ok(Outcome::Diagnosed(
                    id,
                    tntmesh_core::mesh_health::analyze(&mesh)?,
                ))
            });
        }
        if let Some((_, report)) = self.topology.as_ref().filter(|(object, _)| *object == id) {
            let lang = self.lang;
            ui.strong(format!(
                "{} · {}",
                lang.t("Connected components", "Componentes conectados"),
                report.components
            ));
            for (count, label, color) in [
                (
                    report.boundary_edges,
                    lang.t("Open edges", "Aristas abiertas"),
                    Color32::from_rgb(66, 221, 251),
                ),
                (
                    report.non_manifold_edges,
                    lang.t(
                        "Edges shared by more than two faces",
                        "Aristas con más de dos caras",
                    ),
                    Color32::from_rgb(255, 100, 135),
                ),
                (
                    report.inconsistent_edges,
                    lang.t("Inconsistent winding", "Orientación inconsistente"),
                    Color32::from_rgb(216, 173, 255),
                ),
            ] {
                ui.horizontal_wrapped(|ui| {
                    let (swatch, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(7.0), egui::Sense::hover());
                    ui.painter().circle_filled(swatch.center(), 3.5, color);
                    ui.label(format!("{label} · {count}"));
                });
            }
            for (count, label) in [
                (
                    report.duplicate_vertices,
                    lang.t("Duplicate vertices", "Vértices duplicados"),
                ),
                (
                    report.duplicate_faces,
                    lang.t("Duplicate faces", "Caras duplicadas"),
                ),
                (
                    report.degenerate_faces,
                    lang.t("Zero-area faces", "Caras sin área"),
                ),
                (
                    report.zero_length_edges,
                    lang.t("Zero-length edges", "Aristas sin longitud"),
                ),
            ] {
                ui.label(format!("{label} · {count}"));
            }
            if !report.examples.is_empty() {
                ui.checkbox(
                    &mut self.show_mesh_issues,
                    lang.t("Show marked edges", "Mostrar aristas marcadas"),
                );
            }
            if report.duplicate_vertices + report.duplicate_faces + report.degenerate_faces > 0
                && ui
                    .button(lang.t("Create clean copy", "Crear copia limpia"))
                    .clicked()
            {
                let suffix = lang.t("Cleaned", "Limpia");
                let mut project = self.project.clone();
                self.start(ui.ctx(), Job::Clean, move |_| {
                    let copy = project.clean_mesh_copy(id, suffix)?;
                    Ok(Outcome::Edited(project, Some(copy), false))
                });
            }
            ui.separator();
        }
        if ui
            .button(self.t("Validate visible solids", "Validar sólidos visibles"))
            .clicked()
        {
            let project = self.project.clone();
            self.start(ui.ctx(), Job::Validate, move |cancel| {
                let results = project
                    .objects
                    .iter()
                    .filter(|object| object.visible)
                    .map(|object| {
                        cancel.checkpoint()?;
                        Ok((
                            object.name.clone(),
                            object
                                .mesh
                                .transformed(object.transform)
                                .and_then(|mesh| validate_solid(&mesh)),
                        ))
                    })
                    .collect::<tntmesh_core::Result<_>>()?;
                Ok(Outcome::Validated(results))
            });
        }
        for (name, result) in &self.validation {
            match result {
                Ok(volume) => {
                    ui.label(format!(
                        "{name} · {} · {:.1} mm³",
                        self.t("Closed", "Cerrado"),
                        volume
                    ));
                }
                Err(error) => {
                    ui.colored_label(ui.visuals().error_fg_color, format!("{name} · {error}"));
                }
            }
        }
        self.export_menu(
            ui,
            self.t("Export selected part", "Exportar pieza seleccionada"),
            true,
            true,
        );
    }

    pub(crate) fn export_menu(
        &mut self,
        ui: &mut egui::Ui,
        label: &str,
        selected_only: bool,
        enabled: bool,
    ) -> egui::Response {
        ui.add_enabled_ui(enabled, |ui| {
            ui.menu_button(label, |ui| {
                if ui.button(self.t("STL pieces…", "Piezas STL…")).clicked() {
                    ui.close();
                    self.export_dialog(ui.ctx(), selected_only);
                }
                if ui.button(self.t("3MF file…", "Archivo 3MF…")).clicked() {
                    ui.close();
                    self.export_3mf_dialog(ui.ctx(), selected_only);
                }
            })
            .response
        })
        .inner
    }

    fn export_3mf_dialog(&mut self, ctx: &egui::Context, selected_only: bool) {
        let (scope, stem) = if self.printing {
            (
                three_mf::Scope::Bed(self.plate),
                format!("TNTMesh-Bed-{:02}", self.plate + 1),
            )
        } else if selected_only {
            let Some(part) = self.selected.and_then(|id| self.project.object(id)) else {
                return;
            };
            (
                three_mf::Scope::Assembly {
                    selected: Some(part.id),
                },
                file_stem(&part.name),
            )
        } else {
            (
                three_mf::Scope::Assembly { selected: None },
                "TNTMesh-Assembly".to_owned(),
            )
        };
        let mut dialog = rfd::FileDialog::new()
            .add_filter("3MF", &["3mf"])
            .set_file_name(format!("{stem}.3mf"));
        if let Some(folder) = self.path.as_deref().and_then(std::path::Path::parent) {
            dialog = dialog.set_directory(folder);
        }
        if let Some(path) = dialog.save_file() {
            let project = self.project.clone();
            self.start(ctx, Job::Export3mf, move |cancel| {
                three_mf::write(&path, &project, scope, true, || cancel.checkpoint())?;
                Ok(Outcome::Exported(path))
            });
        }
    }

    fn export_dialog(&mut self, ctx: &egui::Context, selected_only: bool) {
        let objects: Vec<_> = self
            .project
            .objects
            .iter()
            .filter(|object| {
                object.visible
                    && (!selected_only || Some(object.id) == self.selected)
                    && (!self.printing || object.print_placement().plate == self.plate)
            })
            .map(|object| {
                (
                    object.clone(),
                    if self.printing {
                        let mut transform = object.print_transform();
                        transform.position +=
                            self.project.bed_printer(self.plate).bed().origin_shift();
                        transform
                    } else {
                        object.transform
                    },
                )
            })
            .collect();
        match objects.as_slice() {
            [] => {}
            [(object, transform)] => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("STL", &["stl"])
                    .set_file_name(format!("{}.stl", file_stem(&object.name)))
                    .save_file()
                {
                    let object = object.clone();
                    let transform = *transform;
                    self.start(ctx, Job::Export, move |_| {
                        stl::write(&path, &object.mesh.transformed(transform)?, true)?;
                        Ok(Outcome::Exported(path))
                    });
                }
            }
            _ => {
                if let Some(parent) = rfd::FileDialog::new()
                    .set_title(self.t(
                        "Choose where to export STL pieces",
                        "Elige dónde exportar las piezas STL",
                    ))
                    .pick_folder()
                {
                    self.start(ctx, Job::Export, move |_| {
                        let folder = tempfile::Builder::new()
                            .prefix("TNTMesh-STL-")
                            .tempdir_in(parent)?;
                        for (index, (object, transform)) in objects.iter().enumerate() {
                            let file = folder.path().join(format!(
                                "{:02}-{}.stl",
                                index + 1,
                                file_stem(&object.name)
                            ));
                            stl::write(&file, &object.mesh.transformed(*transform)?, false)?;
                        }
                        Ok(Outcome::Exported(folder.keep()))
                    });
                }
            }
        }
    }
}

fn file_stem(name: &str) -> String {
    let name: String = name
        .chars()
        .take(100)
        .map(|c| {
            if c.is_control() || "<>:\"/\\|?*".contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let name = name.trim_matches([' ', '.']);
    if name.is_empty() {
        "Model".to_owned()
    } else {
        format!("Mesh-{name}")
    }
}

fn submit(ui: &mut egui::Ui, label: &str) -> bool {
    ui.button(label).clicked()
        || ui.is_enabled()
            && ui.input(|i| i.key_pressed(Key::Enter))
            && !ui.ctx().wants_keyboard_input()
}

pub(crate) fn vector_inputs(
    ui: &mut egui::Ui,
    values: &mut DVec3,
    speed: f64,
    range: std::ops::RangeInclusive<f64>,
) -> bool {
    ui.horizontal_wrapped(|ui| {
        let mut changed = false;
        for (index, axis) in ["X", "Y", "Z"].iter().enumerate() {
            changed |= ui
                .add(
                    egui::DragValue::new(&mut values[index])
                        .speed(speed)
                        .range(range.clone())
                        .prefix(format!("{axis} ")),
                )
                .changed();
        }
        changed
    })
    .inner
}

pub(crate) fn measure(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(
            egui::DragValue::new(value)
                .range(range)
                .speed(0.05)
                .max_decimals(2)
                .suffix(" mm"),
        )
        .changed()
    })
    .inner
}

fn connector_dimensions(ui: &mut egui::Ui, spec: &mut Connector, lang: Lang) {
    let width = if spec.hexagonal {
        lang.t("Across flats", "Entre caras")
    } else {
        lang.t("Diameter", "Diámetro")
    };
    measure(ui, width, &mut spec.diameter, 0.5..=100.0);
    measure(
        ui,
        lang.t("Pin length", "Largo de espiga"),
        &mut spec.length,
        0.5..=100.0,
    );
    ui.collapsing(lang.t("Advanced", "Avanzado"), |ui| {
        measure(
            ui,
            lang.t("Axial clearance", "Holgura axial"),
            &mut spec.axial_clearance,
            0.0..=10.0,
        );
        measure(
            ui,
            lang.t("Minimum wall", "Pared mínima"),
            &mut spec.wall,
            0.1..=20.0,
        );
    });
}
