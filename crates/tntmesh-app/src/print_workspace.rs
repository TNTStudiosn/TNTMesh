use eframe::egui::{self, RichText};
use tntmesh_core::{
    Printer, Transform,
    print_layout::{MAX_PLATES, SIZE_BAND_MM},
    printer::Origin,
};

use crate::{
    app::App,
    tools::{measure, vector_inputs},
    work::{Job, Outcome},
};

impl App {
    pub fn print_toolbar(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut plate = self.plate;
        let end = self.last_occupied_plate();
        egui::ComboBox::from_id_salt("active-print-bed")
            .selected_text(format!("{} {}", lang.t("Bed", "Cama"), plate + 1))
            .show_ui(ui, |ui| {
                for bed in 0..=end {
                    ui.selectable_value(
                        &mut plate,
                        bed,
                        format!(
                            "{} {} · {}",
                            lang.t("Bed", "Cama"),
                            bed + 1,
                            self.project.bed_printer(bed).name(),
                        ),
                    );
                }
            });
        if plate != self.plate {
            self.change_plate(plate);
        }
        if ui
            .add_enabled(
                self.project.objects.iter().any(|object| object.visible),
                egui::Button::new(lang.t("Auto arrange", "Distribuir")),
            )
            .clicked()
        {
            let mut project = self.project.clone();
            let selected = self.selected;
            self.start(ui.ctx(), Job::Arrange, move |cancel| {
                project.arrange_print(|| cancel.checkpoint())?;
                Ok(Outcome::Edited(project, selected, true))
            });
        }
        let exportable = !self.print_status.is_empty()
            && self.print_status.iter().all(|part| part.ready_to_export());
        self.export_menu(ui, lang.t("Export bed", "Exportar cama"), false, exportable)
            .on_disabled_hover_text(lang.t(
                "Resolve the print bed warnings before exporting.",
                "Resuelve los avisos de la cama antes de exportar.",
            ));
    }

    pub(crate) fn print_inspector(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        ui.heading(lang.t("Print bed", "Cama de impresión"));
        ui.add_space(6.);
        let printer = self.display_printer();
        let volume = printer.size();
        ui.label(RichText::new(printer.name()).strong());
        ui.weak(format!(
            "{:.2} × {:.2} × {:.0} mm",
            volume.x, volume.y, volume.z
        ));
        ui.checkbox(
            &mut self.volume_visible,
            lang.t("Show print volume", "Mostrar volumen de impresión"),
        );
        ui.collapsing(
            lang.t("Grouping and defaults", "Agrupación y valores iniciales"),
            |ui| {
                self.printer_controls(ui);
                let mut grouping = self.project.print_grouping;
                ui.weak(lang.t("Each bed uses one printer.", "Cada cama usa una impresora."));
                ui.checkbox(
                    &mut grouping.material,
                    lang.t("Group by material", "Agrupar por material"),
                );
                ui.checkbox(
                    &mut grouping.color,
                    lang.t("Group by color", "Agrupar por color"),
                );
                ui.checkbox(
                    &mut grouping.dimensions,
                    format!(
                        "{} · {SIZE_BAND_MM:.0} mm",
                        lang.t("Group by dimensions", "Agrupar por dimensiones")
                    ),
                );
                if grouping != self.project.print_grouping {
                    let mut project = self.project.clone();
                    project.print_grouping = grouping;
                    self.replace(project, self.selected);
                }
            },
        );
        let mut gap = self.project.print_gap;
        if measure(
            ui,
            lang.t("Minimum gap", "Separación mínima"),
            &mut gap,
            0.0..=30.0,
        ) {
            let mut project = self.project.clone();
            project.print_gap = gap;
            self.replace(project, self.selected);
        }
        ui.separator();
        if self.print_status.is_empty() {
            ui.weak(lang.t("This bed is empty.", "Esta cama está vacía."));
            return;
        }
        let check = [
            (
                self.print_status
                    .iter()
                    .filter(|part| part.incompatible_material)
                    .count(),
                lang.t("with an incompatible material", "con material incompatible"),
            ),
            (
                self.print_status.iter().filter(|part| part.outside).count(),
                lang.t("outside volume", "fuera del volumen"),
            ),
            (
                self.print_status
                    .iter()
                    .filter(|part| part.clearance)
                    .count(),
                lang.t(
                    "overlap or insufficient gap",
                    "con superposición o poca separación",
                ),
            ),
            (
                self.print_status
                    .iter()
                    .filter(|part| part.floating)
                    .count(),
                lang.t("above bed", "sobre la cama sin contacto"),
            ),
        ];
        ui.label(format!(
            "{} {}",
            self.print_status.len(),
            match self.print_status.len() {
                1 => lang.t("part on this bed", "pieza en esta cama"),
                _ => lang.t("parts on this bed", "piezas en esta cama"),
            }
        ));
        if self.print_status.iter().any(|part| part.mixed) {
            ui.colored_label(ui.visuals().warn_fg_color, lang.t(
                "Incompatible assignments on this bed. Use Auto arrange or move a part to another bed.",
                "Hay asignaciones incompatibles en esta cama. Usa Distribuir o mueve una pieza a otra cama.",
            ));
        } else if self.project.print_grouping.material
            && let Some(part) = self.project.bed_parts(self.plate).next()
        {
            let material = self.project.part_material(part).trim();
            if !material.is_empty() {
                ui.weak(format!("{} · {material}", lang.t("Material", "Material")));
            }
        }
        for (count, label) in check {
            if count > 0 {
                ui.colored_label(ui.visuals().warn_fg_color, format!("{count} {label}"));
            }
        }
        let Some(id) = self.selected else {
            ui.weak(lang.t(
                "Select a part to orient it.",
                "Selecciona una pieza para orientarla.",
            ));
            return;
        };
        self.selected_part_controls(ui, id);
    }

    fn selected_part_controls(&mut self, ui: &mut egui::Ui, id: u64) {
        let lang = self.lang;
        let object = self.project.object(id).expect("selection exists");
        let status = self
            .print_status
            .iter()
            .find(|status| status.id == id)
            .expect("selected part is on the bed");
        ui.add_space(8.);
        ui.label(RichText::new(&object.name).strong());
        let size = status.bounds.size();
        ui.monospace(format!("{:.2} × {:.2} × {:.2} mm", size.x, size.y, size.z));
        if status.outside {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                lang.t("Outside print volume", "Fuera del volumen"),
            );
            let fit = self.project.part_printer(object).bed().fit(status.bounds);
            let axes = ["X", "Y", "Z"]
                .into_iter()
                .zip(fit.axes)
                .filter_map(|(axis, outside)| outside.then_some(axis))
                .collect::<Vec<_>>();
            if !axes.is_empty() {
                ui.weak(format!(
                    "{} · {}",
                    lang.t("Affected axes", "Ejes afectados"),
                    axes.join(", ")
                ));
            }
            if fit.circular_edge {
                ui.weak(lang.t("Exceeds the circular boundary", "Excede el límite circular"));
            }
            if fit.excluded {
                ui.weak(lang.t("Overlaps an excluded region", "Invade una zona excluida"));
            }
        }
        if status.clearance {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                lang.t(
                    "Insufficient footprint clearance",
                    "Separación insuficiente entre huellas",
                ),
            );
        }
        if (status.outside || status.clearance || status.floating || status.mixed)
            && ui
                .button(lang.t("Fit to printer", "Adaptar a la impresora"))
                .on_hover_text(lang.t(
                    "Tries right-angle rotations and can move this part to an empty bed.",
                    "Prueba giros de 90° y puede mover esta pieza a una cama vacía.",
                ))
                .clicked()
        {
            let mut project = self.project.clone();
            self.start(ui.ctx(), Job::FitPrinter, move |cancel| {
                project.fit_print_part(id, || cancel.checkpoint())?;
                Ok(Outcome::Edited(project, Some(id), true))
            });
        }
        ui.collapsing(
            lang.t("Print assignment", "Asignación de impresión"),
            |ui| {
                self.assignment_controls(ui, id);
            },
        );
        let object = self.project.object(id).expect("selection exists");
        let original = object.print_placement();
        let mut placement = original;
        let bed = self.display_printer().bed();
        let shift = bed.origin_shift();
        let mut position = placement.position + shift;
        ui.label(match bed.origin {
            Origin::Center => lang.t(
                "Position from bed center (mm)",
                "Posición desde el centro (mm)",
            ),
            Origin::FrontLeft => lang.t(
                "Position from front left (mm)",
                "Posición desde la esquina frontal (mm)",
            ),
        });
        if vector_inputs(ui, &mut position, 0.2, -1_000_000.0..=1_000_000.0) {
            placement.position = position - shift;
        }
        ui.label(lang.t("Rotation (°)", "Rotación (°)"));
        vector_inputs(ui, &mut placement.rotation_deg, 0.5, -360_000.0..=360_000.0);
        let mut transform = Transform {
            position: placement.position,
            rotation_deg: placement.rotation_deg,
            scale: object.transform.scale,
        };
        if ui
            .button(lang.t("Place on bed", "Bajar a la cama"))
            .clicked()
        {
            transform.position.z -= transform.bounds(&object.mesh).min.z;
        }
        if ui
            .button(lang.t("Center on bed", "Centrar en la cama"))
            .clicked()
        {
            let center = transform.bounds(&object.mesh).center();
            transform.position -= center.with_z(0.0);
        }
        placement.position = transform.position;
        ui.horizontal_wrapped(|ui| {
            ui.label(lang.t("Move to bed", "Mover a la cama"));
            let end = self.last_occupied_plate();
            egui::ComboBox::from_id_salt("piece-print-bed")
                .selected_text((placement.plate + 1).to_string())
                .show_ui(ui, |ui| {
                    for bed in 0..=end {
                        ui.selectable_value(&mut placement.plate, bed, (bed + 1).to_string());
                    }
                    if end + 1 < MAX_PLATES {
                        ui.selectable_value(
                            &mut placement.plate,
                            end + 1,
                            lang.t("New bed", "Nueva cama"),
                        );
                    }
                });
        });
        if placement != original {
            if let Err(error) = transform.validate() {
                self.report(error.to_string(), true);
                return;
            }
            let mut project = self.project.clone();
            project.object_mut(id).expect("selection exists").print = Some(placement);
            self.replace(project, Some(id));
            if placement.plate != original.plate {
                self.fit();
            }
        }
    }

    fn assignment_controls(&mut self, ui: &mut egui::Ui, id: u64) {
        let lang = self.lang;
        let object = self.project.object(id).expect("selection exists");
        let saved = &object.print_assignment;
        if self
            .print_assignment_draft
            .as_ref()
            .is_none_or(|(original, _)| original != saved)
        {
            self.print_assignment_draft = Some((saved.clone(), saved.clone()));
        }
        let (original, draft) = self
            .print_assignment_draft
            .as_mut()
            .expect("assignment draft");
        let use_default = lang.t("Use project default", "Usar la del proyecto");
        ui.label(lang.t("Printer", "Impresora"));
        egui::ComboBox::from_id_salt(("part-printer", id))
            .selected_text(draft.printer.as_ref().map_or(use_default, Printer::name))
            .show_ui(ui, |ui| {
                ui.selectable_value(&mut draft.printer, None, use_default);
                for option in self.printers.choices() {
                    let name = option.name().to_owned();
                    ui.selectable_value(&mut draft.printer, Some(option), name);
                }
            });
        let label = ui.label(lang.t("Material", "Material"));
        if let Some(profile) = &draft.material_profile {
            ui.label(&profile.name).labelled_by(label.id);
            if ui.small_button(use_default).clicked() {
                draft.material_profile = None;
            }
        } else {
            let inherited = self.project.material_name().trim();
            let material = draft.material.get_or_insert_with(String::new);
            ui.add(
                egui::TextEdit::singleline(material)
                    .char_limit(80)
                    .hint_text(if inherited.is_empty() {
                        lang.t("Unspecified", "Sin asignar")
                    } else {
                        inherited
                    }),
            )
            .labelled_by(label.id);
            if material.is_empty() {
                draft.material = None;
            }
        }
        let printer = draft.printer.as_ref().unwrap_or(&self.project.printer);
        let effective_profile = if draft.material.is_some() {
            None
        } else {
            draft
                .material_profile
                .as_ref()
                .or(self.project.material_profile.as_ref())
        };
        if effective_profile
            .is_some_and(|profile| profile.family.technology() != printer.technology())
        {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                lang.t(
                    "Material incompatible with this printer",
                    "Material incompatible con esta impresora",
                ),
            );
        }
        if self
            .materials
            .compatible(printer.technology())
            .next()
            .is_some()
        {
            ui.menu_button(lang.t("Saved materials", "Materiales guardados"), |ui| {
                for profile in self.materials.compatible(printer.technology()) {
                    if ui.button(&profile.name).clicked() {
                        draft.material_profile = Some(profile.clone());
                        draft.material = None;
                        ui.close();
                    }
                }
            });
        }
        if !printer.material_names().is_empty() {
            ui.menu_button(
                lang.t("Use profile material", "Usar material del perfil"),
                |ui| {
                    for material in printer.material_names() {
                        if ui.button(material).clicked() {
                            draft.material_profile = None;
                            draft.material = Some(material.clone());
                            ui.close();
                        }
                    }
                },
            );
        }
        let mut has_color = draft.color.is_some();
        if ui
            .checkbox(
                &mut has_color,
                lang.t("Custom color", "Color personalizado"),
            )
            .changed()
        {
            draft.color = has_color.then_some([80, 166, 185]);
        }
        if let Some(color) = &mut draft.color {
            ui.horizontal(|ui| {
                let label =
                    ui.monospace(format!("#{:02X}{:02X}{:02X}", color[0], color[1], color[2]));
                ui.color_edit_button_srgb(color).labelled_by(label.id);
            });
        }
        let mut updated = draft.clone();
        updated.material = updated
            .material
            .map(|name| name.trim().to_owned())
            .filter(|name| !name.is_empty());
        if !ui
            .add_enabled(
                &updated != original,
                egui::Button::new(lang.t("Apply assignment", "Aplicar asignación")),
            )
            .clicked()
        {
            return;
        }
        if let Err(error) = updated.validate() {
            self.report(error.to_string(), true);
            return;
        }
        let old_printer = self.display_printer().clone();
        let mut project = self.project.clone();
        project
            .object_mut(id)
            .expect("selection exists")
            .print_assignment = updated;
        self.replace(project, Some(id));
        if self.display_printer() != &old_printer {
            self.fit();
        }
    }
}
