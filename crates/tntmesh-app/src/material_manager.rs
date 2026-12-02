use eframe::egui::{self, RichText, Vec2};
use tntmesh_core::{
    material::{Family, MaterialProfile, Price},
    printer::Technology,
};

use crate::{
    app::{App, Lang, Tool},
    calibration::fit_name,
    dimensional::reading_summary,
};

#[derive(Default)]
pub struct MaterialEditor {
    selected: Option<usize>,
    draft: MaterialProfile,
    filter: String,
    message: Option<(String, bool)>,
}

impl MaterialEditor {
    fn blank(technology: Technology) -> MaterialProfile {
        MaterialProfile {
            family: match technology {
                Technology::Fdm => Family::Pla,
                Technology::Resin => Family::StandardResin,
            },
            ..MaterialProfile::default()
        }
    }

    fn select(&mut self, index: Option<usize>, profile: MaterialProfile) {
        self.selected = index;
        self.draft = profile;
        self.message = None;
    }
}

impl App {
    pub fn open_material_manager(&mut self) {
        let mut editor = MaterialEditor {
            draft: MaterialEditor::blank(self.project.printer.technology()),
            ..MaterialEditor::default()
        };
        if let Some(profile) = &self.project.material_profile {
            let index = self
                .materials
                .profiles()
                .iter()
                .position(|saved| saved == profile);
            editor.select(index, (**profile).clone());
        }
        self.material_editor = Some(editor);
    }

    pub fn material_manager(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut editor = self
            .material_editor
            .take()
            .expect("material manager is open");
        if !ui.ctx().wants_keyboard_input()
            && ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            return;
        }
        egui::SidePanel::left("material-library")
            .resizable(false)
            .exact_width(205.0)
            .show_inside(ui, |ui| {
                ui.heading(lang.t("Library", "Biblioteca"));
                ui.add_space(7.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(lang.t("New", "Nuevo")).clicked() {
                        editor.select(
                            None,
                            MaterialEditor::blank(self.project.printer.technology()),
                        );
                    }
                    ui.menu_button(lang.t("Templates", "Plantillas"), |ui| {
                        for technology in [Technology::Fdm, Technology::Resin] {
                            ui.strong(technology_name(lang, technology));
                            for family in Family::ALL
                                .into_iter()
                                .filter(|f| f.technology() == technology)
                            {
                                let name = family_name(lang, family);
                                if ui.button(name).clicked() {
                                    editor.select(
                                        None,
                                        MaterialProfile {
                                            name: name.to_owned(),
                                            family,
                                            ..MaterialProfile::default()
                                        },
                                    );
                                    ui.close();
                                }
                            }
                        }
                    });
                });
                let label = ui.label(lang.t("Find a material", "Buscar material"));
                ui.add(egui::TextEdit::singleline(&mut editor.filter).desired_width(192.0))
                    .labelled_by(label.id);
                ui.separator();
                let filter = editor.filter.trim().to_lowercase();
                egui::ScrollArea::vertical()
                    .id_salt("material-list")
                    .show(ui, |ui| {
                        for (index, profile) in self.materials.profiles().iter().enumerate() {
                            let caption = format!(
                                "{}\n{}",
                                profile.name,
                                technology_name(lang, profile.family.technology())
                            );
                            if !profile.name.to_lowercase().contains(&filter)
                                && !profile.brand.to_lowercase().contains(&filter)
                            {
                                continue;
                            }
                            if ui
                                .add(
                                    egui::Button::selectable(
                                        editor.selected == Some(index),
                                        caption,
                                    )
                                    .wrap()
                                    .min_size(Vec2::new(ui.available_width(), 0.0)),
                                )
                                .clicked()
                            {
                                editor.select(Some(index), (**profile).clone());
                            }
                        }
                    });
            });

        egui::Frame::NONE
            .inner_margin(egui::Margin {
                left: 20,
                right: 4,
                top: 15,
                bottom: 0,
            })
            .show(ui, |ui| {
                ui.heading(
                    RichText::new(if editor.draft.name.trim().is_empty() {
                        lang.t("New material", "Nuevo material")
                    } else {
                        &editor.draft.name
                    })
                    .size(24.0),
                );
                let printer = &self.project.printer;
                let compatible = printer.technology() == editor.draft.family.technology();
                ui.label(format!(
                    "{} · {}",
                    lang.t("Project printer", "Impresora del proyecto"),
                    printer.name()
                ));
                if !compatible {
                    ui.colored_label(
                        ui.visuals().warn_fg_color,
                        lang.t(
                            "This material is incompatible with the project printer.",
                            "Este material es incompatible con la impresora del proyecto.",
                        ),
                    );
                }
                ui.horizontal_wrapped(|ui| {
                    let mut normalized = editor.draft.clone();
                    normalized.name = normalized.name.trim().to_owned();
                    normalized.brand = normalized.brand.trim().to_owned();
                    let saved = editor
                        .selected
                        .and_then(|index| self.materials.profiles().get(index));
                    let changed = saved.is_none_or(|profile| **profile != normalized);
                    let project_has_profile =
                        saved.is_some() && saved == self.project.material_profile.as_ref();
                    if ui
                        .add_enabled(
                            changed,
                            egui::Button::new(lang.t("Save profile", "Guardar perfil")),
                        )
                        .clicked()
                    {
                        match self.materials.save(editor.selected, normalized) {
                            Ok(index) => {
                                editor.selected = Some(index);
                                self.materials_changed = true;
                                editor.message = Some((
                                    lang.t("Profile saved", "Perfil guardado").to_owned(),
                                    false,
                                ));
                            }
                            Err(error) => {
                                editor.message = Some((profile_error(lang, &error), true))
                            }
                        }
                    } else if ui
                        .add_enabled(
                            !changed && compatible && !project_has_profile,
                            egui::Button::new(lang.t("Use in project", "Usar en el proyecto")),
                        )
                        .clicked()
                        && let Some(profile) = saved
                    {
                        let mut project = self.project.clone();
                        project.material.clear();
                        project.material_profile = Some(profile.clone());
                        self.replace(project, self.selected);
                        if self.tool == Tool::Calibration {
                            self.set_tool(Tool::Calibration);
                        }
                        editor.message = Some((
                            lang.t(
                                "Material applied to project",
                                "Material aplicado al proyecto",
                            )
                            .to_owned(),
                            false,
                        ));
                    }
                    if project_has_profile {
                        ui.weak(lang.t("In use", "En uso"));
                    }
                    if self.project.material_profile.is_some()
                        && ui
                            .small_button(
                                lang.t("Clear project material", "Quitar material del proyecto"),
                            )
                            .clicked()
                    {
                        let mut project = self.project.clone();
                        project.material_profile = None;
                        self.replace(project, self.selected);
                        if self.tool == Tool::Calibration {
                            self.set_tool(Tool::Calibration);
                        }
                        editor.message = None;
                    }
                });
                if let Some((message, error)) = &editor.message {
                    let color = if *error {
                        ui.visuals().error_fg_color
                    } else {
                        ui.visuals().text_color()
                    };
                    ui.colored_label(color, message);
                }
                ui.separator();

                egui::ScrollArea::vertical()
                    .id_salt("material-form")
                    .show(ui, |ui| {
                        ui.set_max_width(640.0);
                        let profile = &mut editor.draft;
                        ui.heading(lang.t("Material", "Material"));
                        field(ui, lang.t("Name", "Nombre"), &mut profile.name, 80);
                        field(ui, lang.t("Brand", "Marca"), &mut profile.brand, 80);
                        ui.horizontal_wrapped(|ui| {
                            let label = ui.label(lang.t("Family", "Familia"));
                            egui::ComboBox::from_id_salt("material-family")
                                .selected_text(family_name(lang, profile.family))
                                .show_ui(ui, |ui| {
                                    for family in Family::ALL {
                                        ui.selectable_value(
                                            &mut profile.family,
                                            family,
                                            family_name(lang, family),
                                        );
                                    }
                                })
                                .response
                                .labelled_by(label.id);
                        });
                        ui.horizontal_wrapped(|ui| {
                            if optional(
                                ui,
                                lang.t("Preview color", "Color de vista previa"),
                                &mut profile.color,
                                || [80, 166, 185],
                            ) && let Some(color) = &mut profile.color
                            {
                                let label = ui.monospace(format!(
                                    "#{:02X}{:02X}{:02X}",
                                    color[0], color[1], color[2]
                                ));
                                ui.color_edit_button_srgb(color).labelled_by(label.id);
                            }
                        });

                        ui.add_space(12.0);
                        ui.heading(lang.t("Density and price", "Densidad y precio"));
                        optional_measure(
                            ui,
                            lang.t("Density", "Densidad"),
                            &mut profile.density_mg_cm3,
                            100.0,
                            " g/cm³",
                        );
                        if optional(
                            ui,
                            lang.t("Set price per kilogram", "Indicar precio por kilogramo"),
                            &mut profile.price,
                            || Price {
                                currency: String::new(),
                                cents_per_kg: 0,
                            },
                        ) && let Some(price) = &mut profile.price
                        {
                            field(
                                ui,
                                lang.t("Currency code (e.g. MXN)", "Código de moneda (ej. MXN)"),
                                &mut price.currency,
                                3,
                            );
                            price.currency.make_ascii_uppercase();
                            let mut amount = price.cents_per_kg as f64 / 100.0;
                            ui.horizontal_wrapped(|ui| {
                                let label =
                                    ui.label(lang.t("Price per kilogram", "Precio por kilogramo"));
                                ui.add(
                                    egui::DragValue::new(&mut amount)
                                        .range(0.0..=1_000_000_000.0)
                                        .speed(0.1)
                                        .fixed_decimals(2),
                                )
                                .labelled_by(label.id);
                            });
                            price.cents_per_kg = (amount * 100.0).round() as u64;
                        }

                        ui.add_space(12.0);
                        ui.heading(lang.t("Fit and wall thickness", "Ajuste y grosor de pared"));
                        optional_measure(
                            ui,
                            lang.t(
                                "Connector clearance per side",
                                "Holgura del conector por lado",
                            ),
                            &mut profile.connector_clearance_um,
                            5.0,
                            " mm",
                        );
                        optional_measure(
                            ui,
                            lang.t("Minimum wall thickness", "Grosor mínimo de pared"),
                            &mut profile.minimum_wall_um,
                            100.0,
                            " mm",
                        );
                        ui.label(lang.t(
                            "Dimensional compensation (mm)",
                            "Compensación dimensional (mm)",
                        ));
                        ui.horizontal_wrapped(|ui| {
                            for (axis, value) in ["X", "Y", "Z"]
                                .into_iter()
                                .zip(&mut profile.compensation_um)
                            {
                                let mut mm = f64::from(*value) / 1000.0;
                                let label = ui.label(axis);
                                ui.add(
                                    egui::DragValue::new(&mut mm)
                                        .range(-100.0..=100.0)
                                        .speed(0.01)
                                        .fixed_decimals(3),
                                )
                                .labelled_by(label.id);
                                *value = (mm * 1000.0).round() as i32;
                            }
                        });
                        let label = ui.label(lang.t("Notes and properties", "Notas y propiedades"));
                        ui.add(
                            egui::TextEdit::multiline(&mut profile.notes)
                                .char_limit(2000)
                                .desired_width(480.0)
                                .desired_rows(3),
                        )
                        .labelled_by(label.id);

                        ui.add_space(12.0);
                        let fit_count = self.measurements.for_material(profile).count();
                        let dimension_count =
                            self.dimensional_measurements.for_material(profile).count();
                        let count = fit_count + dimension_count;
                        ui.collapsing(
                            format!(
                                "{} ({count})",
                                lang.t("Calibration results", "Resultados de calibración")
                            ),
                            |ui| {
                                if count == 0 {
                                    ui.weak(lang.t(
                                        "Record results in Calibration to see them here.",
                                        "Registra resultados en Calibración para verlos aquí.",
                                    ));
                                }
                                if fit_count > 0 {
                                    ui.strong(lang.t("Connector fit", "Ajuste de conectores"));
                                }
                                for (key, gap, fit) in self.measurements.for_material(profile) {
                                    ui.label(format!(
                                        "{} · {:.2} mm · {}",
                                        key.printer_name(),
                                        f64::from(gap) / 100.0,
                                        fit_name(lang, fit)
                                    ));
                                }
                                if dimension_count > 0 {
                                    ui.strong(
                                        lang.t("Dimensional accuracy", "Precisión dimensional"),
                                    );
                                }
                                for (key, reading) in
                                    self.dimensional_measurements.for_material(profile)
                                {
                                    ui.label(reading_summary(lang, key, reading));
                                }
                            },
                        );
                    });
            });
        self.material_editor = Some(editor);
    }
}

fn field(ui: &mut egui::Ui, name: &str, value: &mut String, max_chars: usize) {
    ui.horizontal_wrapped(|ui| {
        let label = ui.label(name);
        ui.add(egui::TextEdit::singleline(value).char_limit(max_chars))
            .labelled_by(label.id);
    });
}

fn optional<T>(
    ui: &mut egui::Ui,
    name: &str,
    value: &mut Option<T>,
    default: impl FnOnce() -> T,
) -> bool {
    let mut enabled = value.is_some();
    if ui.checkbox(&mut enabled, name).changed() {
        *value = enabled.then(default);
    }
    enabled
}

fn optional_measure(ui: &mut egui::Ui, name: &str, value: &mut Option<u32>, max: f64, unit: &str) {
    ui.horizontal_wrapped(|ui| {
        if optional(ui, name, value, || 0)
            && let Some(value) = value
        {
            let mut amount = f64::from(*value) / 1000.0;
            ui.add(
                egui::DragValue::new(&mut amount)
                    .range(0.0..=max)
                    .speed(0.01)
                    .fixed_decimals(3)
                    .suffix(unit),
            )
            .on_hover_text(name);
            *value = (amount * 1000.0).round() as u32;
        }
    });
}

fn technology_name(lang: Lang, technology: Technology) -> &'static str {
    match technology {
        Technology::Fdm => "FDM",
        Technology::Resin => lang.t("Resin", "Resina"),
    }
}

fn family_name(lang: Lang, family: Family) -> &'static str {
    match family {
        Family::Pla => "PLA",
        Family::PlaPlus => "PLA+",
        Family::Petg => "PETG",
        Family::Abs => "ABS",
        Family::Asa => "ASA",
        Family::Tpu => "TPU",
        Family::Nylon => "Nylon",
        Family::CustomFilament => lang.t("Custom filament", "Filamento personalizado"),
        Family::StandardResin => lang.t("Standard resin", "Resina estándar"),
        Family::AbsLikeResin => lang.t("ABS-like resin", "Resina tipo ABS"),
        Family::ToughResin => lang.t("Tough resin", "Resina de alta tenacidad"),
        Family::FlexibleResin => lang.t("Flexible resin", "Resina flexible"),
        Family::WaterWashableResin => lang.t("Water-washable resin", "Resina lavable con agua"),
        Family::ClearResin => lang.t("Clear resin", "Resina transparente"),
        Family::CustomResin => lang.t("Custom resin", "Resina personalizada"),
    }
}

fn profile_error(lang: Lang, error: &tntmesh_core::Error) -> String {
    match error {
        tntmesh_core::Error::Invalid("Enter a valid material name and brand") => lang
            .t(
                "Enter a valid material name and brand.",
                "Introduce un nombre y una marca válidos.",
            )
            .to_owned(),
        tntmesh_core::Error::Invalid("Check the material properties and reference values") => lang
            .t(
                "Check the material properties and reference values.",
                "Revisa las propiedades y los valores de referencia.",
            )
            .to_owned(),
        tntmesh_core::Error::Invalid(
            "Use a three-letter currency code and a valid price per kilogram",
        ) => lang
            .t(
                "Use a three-letter currency code and a valid price per kilogram.",
                "Usa un código de moneda de tres letras y un precio por kilogramo válido.",
            )
            .to_owned(),
        tntmesh_core::Error::Invalid("A material with this name already exists") => lang
            .t(
                "A material with this name already exists.",
                "Ya existe un material con este nombre.",
            )
            .to_owned(),
        _ => error.to_string(),
    }
}
