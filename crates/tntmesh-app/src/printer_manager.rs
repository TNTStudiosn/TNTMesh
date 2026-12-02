use eframe::egui::{self, Color32, RichText, Stroke, StrokeKind, Vec2};
use tntmesh_core::{
    Printer,
    printer::{
        BedShape, Exclusion, MICRONS_PER_MM, Origin, PrinterProfile, Technology, read_profile,
        write_profile,
    },
};

use crate::app::{App, Lang};

pub struct PrinterEditor {
    selected: Option<Printer>,
    draft: PrinterProfile,
    filter: String,
    message: Option<(String, bool)>,
}

impl PrinterEditor {
    fn select(&mut self, printer: Option<Printer>) {
        self.draft = printer
            .as_ref()
            .map_or_else(PrinterProfile::default, Printer::profile);
        self.selected = printer;
        self.message = None;
    }

    fn normalized(&self) -> PrinterProfile {
        let mut profile = self.draft.clone();
        for field in [
            &mut profile.name,
            &mut profile.manufacturer,
            &mut profile.model,
        ] {
            *field = field.trim().to_owned();
        }
        for material in &mut profile.materials {
            *material = material.trim().to_owned();
        }
        profile.materials.retain(|material| !material.is_empty());
        profile
    }
}

impl App {
    pub fn open_printer_manager(&mut self) {
        let printer = self.display_printer().clone();
        self.printer_editor = Some(PrinterEditor {
            draft: printer.profile(),
            selected: Some(printer),
            filter: String::new(),
            message: None,
        });
    }

    pub fn printer_manager(&mut self, ui: &mut egui::Ui) {
        let lang = self.lang;
        let mut editor = self.printer_editor.take().expect("printer manager is open");
        if !ui.ctx().wants_keyboard_input()
            && ui.input(|input| input.key_pressed(egui::Key::Escape))
        {
            return;
        }
        let library = self.printers.choices();
        let default = self.printers.preferred();
        egui::SidePanel::left("printer-library")
            .resizable(false)
            .exact_width(205.0)
            .show_inside(ui, |ui| {
                ui.heading(lang.t("Library", "Biblioteca"));
                ui.add_space(7.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(lang.t("New", "Nueva")).clicked() {
                        editor.select(None);
                    }
                    if ui
                        .button(lang.t("Import JSON…", "Importar JSON…"))
                        .clicked()
                        && let Some(path) = rfd::FileDialog::new()
                            .add_filter("JSON", &["json"])
                            .pick_file()
                    {
                        match read_profile(&path) {
                            Ok(profile) => {
                                editor.select(None);
                                editor.draft = profile;
                            }
                            Err(error) => editor.message = Some((error.to_string(), true)),
                        }
                    }
                });
                let filter_label = ui.label(lang.t("Find a printer", "Buscar impresora"));
                ui.add(egui::TextEdit::singleline(&mut editor.filter).desired_width(192.0))
                    .labelled_by(filter_label.id);
                ui.add_space(9.0);
                let filter = editor.filter.trim().to_lowercase();
                ui.separator();
                egui::ScrollArea::vertical()
                    .id_salt("printer-list")
                    .show(ui, |ui| {
                        for printer in &library {
                            if !printer.name().to_lowercase().contains(&filter) {
                                continue;
                            }
                            let mut caption = printer.name().to_owned();
                            if printer == &default {
                                caption.push_str(lang.t("\nDefault", "\nPredeterminada"));
                            } else if self.printers.is_favorite(printer) {
                                caption.push_str(lang.t("\nFavorite", "\nFavorita"));
                            }
                            if ui
                                .add(
                                    egui::Button::selectable(
                                        editor.selected.as_ref() == Some(printer),
                                        caption,
                                    )
                                    .wrap()
                                    .min_size(Vec2::new(ui.available_width(), 0.0)),
                                )
                                .clicked()
                            {
                                editor.select(Some(printer.clone()));
                            }
                        }
                    });
            });

        egui::Frame::new()
            .inner_margin(egui::Margin {
                left: 20,
                right: 9,
                top: 9,
                bottom: 0,
            })
            .show(ui, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt("printer-profile")
                    .show(ui, |ui| {
                        ui.set_max_width(690.0);
                        self.printer_profile(ui, &mut editor, &default);
                    });
            });
        self.printer_editor = Some(editor);
    }

    fn printer_profile(
        &mut self,
        ui: &mut egui::Ui,
        editor: &mut PrinterEditor,
        default: &Printer,
    ) {
        let lang = self.lang;
        let heading = editor
            .selected
            .as_ref()
            .map_or(lang.t("New printer", "Nueva impresora"), Printer::name);
        ui.heading(RichText::new(heading).size(24.0).strong());
        let editable = editor
            .selected
            .as_ref()
            .is_none_or(|printer| self.printers.editable(printer));
        if let Some(printer) = editor.selected.clone() {
            let in_library = self.printers.choices().contains(&printer);
            ui.horizontal_wrapped(|ui| {
                if ui.button(lang.t("Duplicate", "Duplicar")).clicked() {
                    let mut profile = editor.draft.clone();
                    profile.name = format!("{} {}", profile.name, lang.t("copy", "copia"));
                    editor.select(None);
                    editor.draft = profile;
                }
                if in_library {
                    let favorite = self.printers.is_favorite(&printer);
                    if ui
                        .selectable_label(favorite, lang.t("Favorite", "Favorita"))
                        .clicked()
                    {
                        self.printers.toggle_favorite(printer.clone());
                        self.printers_changed = true;
                    }
                    if ui
                        .add_enabled(
                            &printer != default,
                            egui::Button::new(lang.t("Make default", "Usar como predeterminada")),
                        )
                        .clicked()
                    {
                        self.printers.set_default(printer.clone());
                        self.printers_changed = true;
                        editor.message = Some((
                            lang.t(
                                "Default for new projects updated",
                                "Se actualizó la impresora para proyectos nuevos",
                            )
                            .into(),
                            false,
                        ));
                    }
                }
                if ui
                    .add_enabled(
                        printer != self.project.printer,
                        egui::Button::new(lang.t("Use in project", "Usar en el proyecto")),
                    )
                    .clicked()
                {
                    let mut project = self.project.clone();
                    project.printer = printer;
                    self.replace(project, self.selected);
                    self.fit();
                    editor.message = Some((
                        lang.t(
                            "Printer assigned to this project",
                            "Impresora asignada a este proyecto",
                        )
                        .into(),
                        false,
                    ));
                }
            });
            if !editable && editor.selected.is_some() {
                ui.weak(if in_library {
                    lang.t(
                        "Factory profile · Duplicate to edit",
                        "Perfil de fábrica · Duplica para editar",
                    )
                } else {
                    lang.t(
                        "Saved project profile · Duplicate to add it to your library",
                        "Perfil guardado en el proyecto · Duplica para añadirlo a tu biblioteca",
                    )
                });
            }
        }
        ui.add_space(9.0);
        ui.horizontal_wrapped(|ui| {
            let dirty = editor
                .selected
                .as_ref()
                .is_none_or(|printer| printer.profile() != editor.normalized());
            let save = ui
                .add_enabled(
                    editable && dirty,
                    egui::Button::new(lang.t("Save profile", "Guardar perfil")),
                )
                .clicked();
            if save {
                match self
                    .printers
                    .save_profile(editor.selected.as_ref(), editor.normalized())
                {
                    Ok(printer) => {
                        editor.select(Some(printer));
                        self.printers_changed = true;
                        editor.message =
                            Some((lang.t("Profile saved", "Perfil guardado").into(), false));
                    }
                    Err(error) => editor.message = Some((error.to_string(), true)),
                }
            }
            if ui
                .button(lang.t("Export JSON…", "Exportar JSON…"))
                .clicked()
            {
                let profile = editor.normalized();
                let result = profile.validate();
                if let Err(error) = result {
                    editor.message = Some((error.to_string(), true));
                } else if let Some(path) = rfd::FileDialog::new()
                    .add_filter("JSON", &["json"])
                    .set_file_name("TNTMesh-printer.json")
                    .save_file()
                {
                    editor.message = Some(match write_profile(&path, &profile) {
                        Ok(()) => (
                            format!("{} · {}", lang.t("Exported", "Exportado"), path.display()),
                            false,
                        ),
                        Err(error) => (error.to_string(), true),
                    });
                }
            }
        });
        if let Some((message, error)) = &editor.message {
            if *error {
                ui.colored_label(ui.visuals().error_fg_color, message);
            } else {
                ui.label(message);
            }
        }
        ui.add_space(8.0);

        let draft = &mut editor.draft;
        let editable = editable || editor.selected.is_none();
        if editable {
            ui.push_id("printer-identity", |ui| identity(ui, draft, lang));
            ui.separator();
            ui.push_id("printer-volume", |ui| volume(ui, draft, lang));
        } else {
            profile_summary(ui, draft, lang);
        }
        bed_preview(ui, draft, lang);
        ui.push_id("printer-exclusions", |ui| {
            exclusions(ui, draft, lang, editable)
        });
        ui.separator();
        ui.push_id("printer-process", |ui| process(ui, draft, lang, editable));
    }
}

fn profile_summary(ui: &mut egui::Ui, profile: &PrinterProfile, lang: Lang) {
    ui.heading(lang.t("Printer details", "Datos de la impresora"));
    let technology = match profile.technology {
        Technology::Fdm => "FDM",
        Technology::Resin => lang.t("Resin", "Resina"),
    };
    ui.label(format!(
        "{} · {} · {technology}",
        profile.manufacturer, profile.model
    ));
    ui.separator();
    ui.heading(lang.t("Build volume", "Volumen de impresión"));
    let [x, y, z] = profile
        .size_um
        .map(|value| f64::from(value) / MICRONS_PER_MM);
    ui.monospace(match profile.shape {
        BedShape::Rectangle => format!("{x:.2} × {y:.2} × {z:.2} mm"),
        BedShape::Circle => format!("Ø {x:.2} mm · Z {z:.2} mm"),
    });
    let origin = match profile.origin {
        Origin::Center => lang.t("Center origin", "Origen centrado"),
        Origin::FrontLeft => lang.t("Front-left origin", "Origen frontal izquierdo"),
    };
    ui.label(origin);
    if profile.xy_margin_um > 0 || profile.top_margin_um > 0 {
        let side = f64::from(profile.xy_margin_um) / MICRONS_PER_MM;
        let top = f64::from(profile.top_margin_um) / MICRONS_PER_MM;
        ui.weak(format!(
            "{} {side:.2} mm · {} {top:.2} mm",
            lang.t("Side margin", "Margen lateral"),
            lang.t("Top margin", "Margen superior"),
        ));
    }
    if let Some(nozzle) = profile.nozzle_um {
        let nozzle = f64::from(nozzle) / MICRONS_PER_MM;
        ui.label(format!("{} {nozzle:.3} mm", lang.t("Nozzle", "Boquilla")));
    }
    if let Some([x, y]) = profile.xy_resolution_um {
        ui.label(format!(
            "{} {x} × {y} µm",
            lang.t("XY resolution", "Resolución XY")
        ));
    }
}

fn identity(ui: &mut egui::Ui, profile: &mut PrinterProfile, lang: Lang) {
    ui.heading(lang.t("Printer details", "Datos de la impresora"));
    ui.horizontal_wrapped(|ui| {
        text_field(ui, lang.t("Name", "Nombre"), &mut profile.name, 210.0);
        text_field(
            ui,
            lang.t("Manufacturer", "Fabricante"),
            &mut profile.manufacturer,
            150.0,
        );
        text_field(ui, lang.t("Model", "Modelo"), &mut profile.model, 150.0);
    });
    let previous = profile.technology;
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.t("Technology", "Tecnología"));
        ui.selectable_value(&mut profile.technology, Technology::Fdm, "FDM");
        ui.selectable_value(
            &mut profile.technology,
            Technology::Resin,
            lang.t("Resin", "Resina"),
        );
    });
    if previous != profile.technology {
        match profile.technology {
            Technology::Fdm => {
                profile.xy_resolution_um = None;
                profile.nozzle_um = Some(400);
            }
            Technology::Resin => profile.nozzle_um = None,
        }
    }
}

fn volume(ui: &mut egui::Ui, profile: &mut PrinterProfile, lang: Lang) {
    ui.heading(lang.t("Build volume", "Volumen de impresión"));
    let previous = profile.shape;
    ui.horizontal_wrapped(|ui| {
        ui.selectable_value(
            &mut profile.shape,
            BedShape::Rectangle,
            lang.t("Rectangular bed", "Cama rectangular"),
        );
        ui.selectable_value(
            &mut profile.shape,
            BedShape::Circle,
            lang.t("Circular bed", "Cama circular"),
        );
    });
    if previous != profile.shape && profile.shape == BedShape::Circle {
        profile.size_um[1] = profile.size_um[0];
    }
    ui.horizontal_wrapped(|ui| {
        if profile.shape == BedShape::Circle {
            mm(
                ui,
                lang.t("Diameter", "Diámetro"),
                &mut profile.size_um[0],
                1.0,
                10_000.0,
            );
            profile.size_um[1] = profile.size_um[0];
        } else {
            mm(ui, "X", &mut profile.size_um[0], 1.0, 10_000.0);
            mm(ui, "Y", &mut profile.size_um[1], 1.0, 10_000.0);
        }
        mm(ui, "Z", &mut profile.size_um[2], 1.0, 10_000.0);
    });
    ui.horizontal_wrapped(|ui| {
        ui.label(lang.t("Coordinate origin", "Origen de coordenadas"));
        ui.selectable_value(
            &mut profile.origin,
            Origin::Center,
            lang.t("Center", "Centro"),
        );
        ui.selectable_value(
            &mut profile.origin,
            Origin::FrontLeft,
            lang.t("Front left", "Frontal izquierdo"),
        );
    });
    ui.horizontal_wrapped(|ui| {
        mm(
            ui,
            lang.t("Side margin", "Margen lateral"),
            &mut profile.xy_margin_um,
            0.0,
            4999.0,
        );
        mm(
            ui,
            lang.t("Top margin", "Margen superior"),
            &mut profile.top_margin_um,
            0.0,
            9999.0,
        );
    });
}

fn exclusions(ui: &mut egui::Ui, profile: &mut PrinterProfile, lang: Lang, editable: bool) {
    ui.collapsing(format!("{} ({})", lang.t("Excluded regions", "Zonas excluidas"), profile.exclusions.len()), |ui| {
        if !editable {
            ui.disable();
        }
        ui.weak(lang.t("X and Y are measured from the front-left corner of the bed envelope.",
            "X e Y se miden desde la esquina frontal izquierda del rectángulo que contiene la cama."));
        let mut remove = None;
        for (index, region) in profile.exclusions.iter_mut().enumerate() {
            ui.push_id(index, |ui| {
                ui.horizontal_wrapped(|ui| {
                    mm(ui, "X", &mut region.start_um[0], 0.0, 10_000.0);
                    mm(ui, "Y", &mut region.start_um[1], 0.0, 10_000.0);
                    mm(ui, lang.t("Width", "Ancho"), &mut region.size_um[0], 0.001, 10_000.0);
                    mm(ui, lang.t("Depth", "Fondo"), &mut region.size_um[1], 0.001, 10_000.0);
                    if ui.small_button(lang.t("Remove", "Quitar")).clicked() {
                        remove = Some(index);
                    }
                });
            });
        }
        if let Some(index) = remove {
            profile.exclusions.remove(index);
        }
        if ui.button(lang.t("Add excluded region", "Añadir zona excluida")).clicked() {
            let [width, depth, _] = profile.size_um;
            let size_um = [width / 5, depth / 5].map(|dimension| dimension.min(10_000));
            let start_um = if profile.shape == BedShape::Circle {
                [(width - size_um[0]) / 2, (depth - size_um[1]) / 2]
            } else {
                [0, 0]
            };
            profile.exclusions.push(Exclusion { start_um, size_um });
        }
    });
}

fn process(ui: &mut egui::Ui, profile: &mut PrinterProfile, lang: Lang, editable: bool) {
    ui.collapsing(
        lang.t("Process and materials", "Proceso y materiales"),
        |ui| {
            if !editable {
                ui.disable();
            }
            match profile.technology {
                Technology::Fdm => optional_mm(
                    ui,
                    lang.t("Nozzle diameter", "Diámetro de boquilla"),
                    &mut profile.nozzle_um,
                    400,
                    0.001,
                    10.0,
                ),
                Technology::Resin => {
                    let mut has_resolution = profile.xy_resolution_um.is_some();
                    if ui
                        .checkbox(
                            &mut has_resolution,
                            lang.t("XY resolution", "Resolución XY"),
                        )
                        .changed()
                    {
                        profile.xy_resolution_um = has_resolution.then_some([50, 50]);
                    }
                    if let Some(resolution) = &mut profile.xy_resolution_um {
                        ui.horizontal_wrapped(|ui| {
                            resolution_input(ui, "X", &mut resolution[0]);
                            resolution_input(ui, "Y", &mut resolution[1]);
                        });
                    }
                }
            }
            ui.label(lang.t("Materials", "Materiales"));
            let mut remove = None;
            for (index, name) in profile.materials.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        text_field(ui, lang.t("Material", "Material"), name, 190.0);
                        if ui.small_button(lang.t("Remove", "Quitar")).clicked() {
                            remove = Some(index);
                        }
                    });
                });
            }
            if let Some(index) = remove {
                profile.materials.remove(index);
            }
            if ui
                .button(lang.t("Add material", "Añadir material"))
                .clicked()
            {
                profile.materials.push(String::new());
            }
        },
    );
    ui.collapsing(lang.t("Fit and tolerances", "Ajuste y tolerancias"), |ui| {
        if !editable {
            ui.disable();
        }
        optional_mm(
            ui,
            lang.t(
                "Connector clearance per side",
                "Holgura de conector por lado",
            ),
            &mut profile.connector_clearance_um,
            200,
            0.0,
            5.0,
        );
        optional_mm(
            ui,
            lang.t("Minimum wall", "Pared mínima"),
            &mut profile.minimum_wall_um,
            1000,
            0.001,
            100.0,
        );
        ui.label(lang.t(
            "Dimensional compensation reference",
            "Referencia de compensación dimensional",
        ));
        ui.horizontal_wrapped(|ui| {
            for (axis, value) in ["X", "Y", "Z"]
                .into_iter()
                .zip(&mut profile.compensation_um)
            {
                let label = ui.label(axis);
                let mut amount = f64::from(*value) / MICRONS_PER_MM;
                if ui
                    .add(
                        egui::DragValue::new(&mut amount)
                            .range(-100.0..=100.0)
                            .speed(0.01)
                            .max_decimals(3)
                            .suffix(" mm"),
                    )
                    .labelled_by(label.id)
                    .changed()
                {
                    *value = (amount * MICRONS_PER_MM).round() as i32;
                }
            }
        });
    });
}

fn text_field(ui: &mut egui::Ui, label: &str, value: &mut String, width: f32) {
    ui.vertical(|ui| {
        let caption = ui.label(label);
        ui.add(
            egui::TextEdit::singleline(value)
                .char_limit(120)
                .desired_width(width),
        )
        .labelled_by(caption.id);
    });
}

fn mm(ui: &mut egui::Ui, label: &str, value: &mut u32, min: f64, max: f64) {
    let caption = ui.label(label);
    let mut amount = f64::from(*value) / MICRONS_PER_MM;
    if ui
        .add(
            egui::DragValue::new(&mut amount)
                .range(min..=max)
                .speed(0.1)
                .max_decimals(3)
                .suffix(" mm"),
        )
        .labelled_by(caption.id)
        .changed()
    {
        *value = (amount * MICRONS_PER_MM).round() as u32;
    }
}

fn optional_mm(
    ui: &mut egui::Ui,
    name: &str,
    value: &mut Option<u32>,
    initial: u32,
    min: f64,
    max: f64,
) {
    ui.horizontal_wrapped(|ui| {
        let mut active = value.is_some();
        if ui.checkbox(&mut active, name).changed() {
            *value = active.then_some(initial);
        }
        if let Some(amount) = value {
            mm(ui, name, amount, min, max);
        }
    });
}

fn resolution_input(ui: &mut egui::Ui, axis: &str, value: &mut u32) {
    let label = ui.label(axis);
    ui.add(egui::DragValue::new(value).range(1..=10_000).suffix(" µm"))
        .labelled_by(label.id);
}

fn bed_preview(ui: &mut egui::Ui, profile: &PrinterProfile, lang: Lang) {
    if profile.size_um[0] == 0 || profile.size_um[1] == 0 {
        return;
    }
    ui.add_space(6.0);
    let (area, _) = ui.allocate_exact_size(
        Vec2::new(ui.available_width().min(380.0), 160.0),
        egui::Sense::hover(),
    );
    let available = area.shrink(12.0);
    let size = Vec2::new(profile.size_um[0] as f32, profile.size_um[1] as f32);
    let scale = (available.width() / size.x).min(available.height() / size.y);
    let bed = egui::Rect::from_center_size(available.center(), size * scale);
    let painter = ui.painter_at(area);
    let outline = Stroke::new(1.0_f32, ui.visuals().widgets.noninteractive.fg_stroke.color);
    let usable = Stroke::new(1.5_f32, Color32::from_rgb(65, 182, 190));
    let margin = profile.xy_margin_um as f32 * scale;
    match profile.shape {
        BedShape::Rectangle => {
            painter.rect_filled(bed, 3.0, ui.visuals().faint_bg_color);
            painter.rect_stroke(bed, 3.0, outline, StrokeKind::Inside);
            if bed.width() > 2.0 * margin && bed.height() > 2.0 * margin {
                painter.rect_stroke(bed.shrink(margin), 2.0, usable, StrokeKind::Inside);
            }
        }
        BedShape::Circle => {
            let radius = bed.width().min(bed.height()) * 0.5;
            painter.circle(bed.center(), radius, ui.visuals().faint_bg_color, outline);
            if radius > margin {
                painter.circle_stroke(bed.center(), radius - margin, usable);
            }
        }
    }
    for region in &profile.exclusions {
        let [x, y] = region.start_um.map(|v| v as f32 * scale);
        let [width, height] = region.size_um.map(|v| v as f32 * scale);
        let zone = egui::Rect::from_min_size(
            bed.left_bottom() + Vec2::new(x, -y - height),
            Vec2::new(width, height),
        );
        painter.rect_filled(
            zone.intersect(bed),
            0.0,
            Color32::from_rgba_unmultiplied(224, 107, 68, 145),
        );
    }
    ui.weak(lang.t(
        "Top view · Usable boundary and excluded regions",
        "Vista superior · Límite útil y zonas excluidas",
    ));
}
