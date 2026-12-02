use std::{path::PathBuf, sync::mpsc::TryRecvError};

use eframe::egui::{
    self, Align, Color32, Frame, Key, Layout, Modifiers, Pos2, Rect, RichText, Stroke, Vec2,
};
use glam::DVec3;
use tntmesh_core::calibration::{Key as CalibrationKey, Measurements};
use tntmesh_core::dimensional::Measurements as DimensionalMeasurements;
use tntmesh_core::material::MaterialLibrary;
use tntmesh_core::mesh_health::{EdgeProblem, Topology};
use tntmesh_core::primitive::Primitive;
use tntmesh_core::print_layout::{PrintAssignment, PrintStatus};
use tntmesh_core::printer::PrinterLibrary;
use tntmesh_core::{Bounds, Connector, Object, Plane, Printer, Project, Transform, stl};

use crate::{
    boolean::{BooleanDraft, BooleanPreview, boolean_message},
    calibration::Lab,
    decoration::Design,
    material_manager::MaterialEditor,
    pattern::{PatternDraft, pattern_message},
    printer_manager::PrinterEditor,
    recovery::{Entry, Recovery},
    render::{self, Camera},
    work::{Cancellation, Job, Outcome, Worker},
};

const ORANGE: Color32 = Color32::from_rgb(255, 156, 99);
const INK: Color32 = Color32::from_rgb(25, 23, 27);
const PANEL: Color32 = Color32::from_rgb(31, 29, 34);
const VIEW: Color32 = Color32::from_rgb(21, 20, 24);

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Lang {
    #[default]
    En,
    Es,
}

impl Lang {
    pub fn t<'a>(self, en: &'a str, es: &'a str) -> &'a str {
        match self {
            Self::En => en,
            Self::Es => es,
        }
    }
}

#[derive(Clone, Copy, Default, PartialEq)]
pub enum Tool {
    #[default]
    Select,
    Transform,
    Cut,
    Connect,
    Inspect,
    Calibration,
    Decoration,
    Shapes,
    Boolean,
}

#[derive(Clone)]
enum Next {
    New,
    Open,
    Close,
    Recover(Entry),
}

#[derive(Clone)]
struct Snapshot {
    project: Project,
    selected: Option<u64>,
    revision: u64,
}

pub struct App {
    pub lang: Lang,
    pub project: Project,
    pub selected: Option<u64>,
    pub selected_bounds: Option<Bounds>,
    pub path: Option<PathBuf>,
    pub tool: Tool,
    pub primitive: Primitive,
    pub boolean: BooleanDraft,
    pub pattern: PatternDraft,
    pub camera: Camera,
    pub printing: bool,
    pub plate: usize,
    pub print_status: Vec<PrintStatus>,
    pub print_assignment_draft: Option<(PrintAssignment, PrintAssignment)>,
    pub printers: PrinterLibrary,
    pub printer_editor: Option<PrinterEditor>,
    pub printers_changed: bool,
    pub materials: MaterialLibrary,
    pub material_editor: Option<MaterialEditor>,
    pub materials_changed: bool,
    alternate_camera: Camera,
    pub volume_visible: bool,
    pub light: bool,
    pub explode: f64,
    pub cut: Option<Plane>,
    pub cut_axis: usize,
    pub cut_offset: f64,
    pub connector: Connector,
    pub connector_at: Option<DVec3>,
    pub fit_key: Option<CalibrationKey>,
    pub measurements: Measurements,
    pub dimensional_measurements: DimensionalMeasurements,
    pub measurements_changed: bool,
    pub lab: Lab,
    pub design: Design,
    pub validation: Vec<(String, tntmesh_core::Result<f64>)>,
    pub topology: Option<(u64, Topology)>,
    pub show_mesh_issues: bool,
    pub scale_height: f64,
    pub busy: Option<Worker>,
    drag_start: Option<Pos2>,
    notice: (String, bool),
    undo: Vec<Snapshot>,
    redo: Vec<Snapshot>,
    revision: u64,
    next_revision: u64,
    saved_revision: u64,
    pending: Option<Next>,
    after_save: Option<Next>,
    close_confirmed: bool,
    compact_panels: bool,
    recovery: Recovery,
    recoverable: Option<Vec<Entry>>,
}

impl App {
    pub fn new(
        context: &eframe::CreationContext<'_>,
        input: Option<PathBuf>,
        recovery_path: Option<PathBuf>,
    ) -> Self {
        let get = |key| context.storage.and_then(|storage| storage.get_string(key));
        let printers: PrinterLibrary = context
            .storage
            .and_then(|storage| eframe::get_value(storage, "printers-v1"))
            .filter(|library: &PrinterLibrary| library.validate().is_ok())
            .unwrap_or_default();
        let materials = context
            .storage
            .and_then(|storage| eframe::get_value(storage, "materials-v1"))
            .filter(|library: &MaterialLibrary| library.validate().is_ok())
            .unwrap_or_default();
        let mut project = Project::default();
        project.printer = printers.preferred();
        let mut app = Self {
            lang: if get("lang").as_deref() == Some("es-MX") {
                Lang::Es
            } else {
                Lang::En
            },
            light: get("light").as_deref() == Some("true"),
            project,
            selected: None,
            selected_bounds: None,
            path: None,
            tool: Tool::Select,
            primitive: Primitive::TEMPLATES[0],
            boolean: BooleanDraft::default(),
            pattern: PatternDraft::default(),
            camera: Camera::default(),
            printing: false,
            plate: 0,
            print_status: Vec::new(),
            print_assignment_draft: None,
            printers,
            printer_editor: None,
            printers_changed: false,
            materials,
            material_editor: None,
            materials_changed: false,
            alternate_camera: Camera::default(),
            volume_visible: true,
            explode: 0.0,
            cut: None,
            cut_axis: 2,
            cut_offset: 0.0,
            connector: Connector::default(),
            connector_at: None,
            fit_key: None,
            measurements: context
                .storage
                .and_then(|storage| eframe::get_value(storage, "calibrations-v1"))
                .unwrap_or_default(),
            measurements_changed: false,
            dimensional_measurements: context
                .storage
                .and_then(|storage| eframe::get_value(storage, "dimensional-calibrations-v1"))
                .unwrap_or_default(),
            lab: Lab::default(),
            design: Design::default(),
            validation: Vec::new(),
            topology: None,
            show_mesh_issues: true,
            scale_height: 120.0,
            busy: None,
            drag_start: None,
            notice: (String::new(), false),
            undo: Vec::new(),
            redo: Vec::new(),
            revision: 0,
            next_revision: 0,
            saved_revision: 0,
            pending: None,
            after_save: None,
            close_confirmed: false,
            compact_panels: false,
            recovery: Recovery::new(recovery_path),
            recoverable: None,
        };
        app.set_style(&context.egui_ctx);
        if let Some(path) = input {
            if path
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("tntmesh"))
            {
                app.open_path(&context.egui_ctx, path);
            } else {
                app.import_paths(&context.egui_ctx, vec![path]);
            }
        } else {
            app.list_recovery(false);
        }
        app
    }

    fn set_style(&self, ctx: &egui::Context) {
        let mut style = egui::Style {
            visuals: if self.light {
                egui::Visuals::light()
            } else {
                egui::Visuals::dark()
            },
            ..Default::default()
        };
        style.spacing.item_spacing = Vec2::new(8., 8.);
        style.spacing.button_padding = Vec2::new(10., 6.);
        if !self.light {
            style.visuals.panel_fill = PANEL;
            style.visuals.window_fill = PANEL;
            style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(48, 45, 51);
            style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(67, 60, 65);
            style.visuals.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(218, 213, 218);
            style.visuals.widgets.active.bg_stroke = Stroke::new(1.0_f32, ORANGE);
            style.visuals.selection.bg_fill = Color32::from_rgb(106, 61, 39);
            style.visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
        }
        ctx.set_style(style);
    }

    pub fn t<'a>(&self, en: &'a str, es: &'a str) -> &'a str {
        self.lang.t(en, es)
    }

    pub fn report(&mut self, text: impl Into<String>, error: bool) {
        self.notice = (text.into(), error);
    }

    pub fn start(
        &mut self,
        ctx: &egui::Context,
        job: Job,
        execute: impl FnOnce(Cancellation) -> tntmesh_core::Result<Outcome> + Send + 'static,
    ) {
        if self.busy.is_none() {
            self.notice.0.clear();
            self.busy = Some(Worker::start(ctx, job, execute));
        }
    }

    fn collect(&mut self, ctx: &egui::Context) {
        let Some(worker) = &self.busy else { return };
        let result = match worker.inbox.try_recv() {
            Ok(result) => result,
            Err(TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(TryRecvError::Disconnected) => Err(tntmesh_core::Error::Invalid(
                "The background task stopped unexpectedly",
            )),
        };
        let job = worker.job;
        let canceled = worker.canceled();
        self.busy = None;
        if canceled && !matches!(&result, Ok(Outcome::Exported(_))) {
            self.report(self.t("Operation canceled", "Operación cancelada"), false);
            return;
        }
        match result {
            Ok(Outcome::BooleanPreview(project, pieces)) => {
                self.boolean.preview = Some(BooleanPreview {
                    project,
                    pieces,
                    isolated: None,
                });
                self.fit();
                self.report(
                    self.t(
                        "Boolean preview ready",
                        "Vista previa de la operación lista",
                    ),
                    false,
                );
            }
            Ok(Outcome::Edited(project, selected, fit)) => {
                self.replace(project, selected);
                if fit {
                    self.fit()
                }
                let message = match job {
                    Job::Import | Job::Example => self.t("Model loaded", "Modelo cargado"),
                    Job::Cut => self.t("Cut complete · 2 pieces", "Corte completo · 2 piezas"),
                    Job::Connector => self.t("Pin and socket created", "Espiga y cavidad creadas"),
                    Job::Decoration => {
                        self.t("Printable design created", "Diseño imprimible creado")
                    }
                    Job::Clean => self.t("Clean copy created", "Copia limpia creada"),
                    Job::Primitive => self.t("Shape added", "Forma añadida"),
                    Job::Pattern => self.t("Copies created", "Copias creadas"),
                    Job::Arrange => self.t("Print beds arranged", "Camas de impresión organizadas"),
                    Job::FitPrinter => self.t(
                        "Print orientation updated",
                        "Orientación de impresión actualizada",
                    ),
                    _ => "",
                };
                if matches!(job, Job::Cut) {
                    self.set_tool(Tool::Inspect);
                }
                self.report(message, false);
            }
            Ok(Outcome::Opened(project, path)) => {
                let selected = project
                    .objects
                    .iter()
                    .find(|item| item.visible)
                    .map(|item| item.id);
                self.reset_document(project, Some(path));
                self.select(selected);
                self.fit();
                self.report(self.t("Project opened", "Proyecto abierto"), false);
            }
            Ok(Outcome::Recovered(project, draft, name)) => {
                let selected = project
                    .objects
                    .iter()
                    .find(|item| item.visible)
                    .map(|item| item.id);
                self.reset_document(project, None);
                self.next_revision += 1;
                self.revision = self.next_revision;
                self.recovery.adopt(draft, self.revision);
                self.select(selected);
                self.fit();
                let message = self.t(
                    "Project recovered. Save a new copy.",
                    "Proyecto recuperado. Guarda una copia nueva.",
                );
                self.report(
                    name.map_or_else(|| message.to_owned(), |name| format!("{message} · {name}")),
                    false,
                );
            }
            Ok(Outcome::Saved(path)) => {
                self.report(
                    format!("{} · {}", self.t("Saved", "Guardado"), path.display()),
                    false,
                );
                self.path = Some(path);
                self.saved_revision = self.revision;
                self.recovery.clear();
                if let Some(next) = self.after_save.take() {
                    self.execute_next(ctx, next);
                }
            }
            Ok(Outcome::Exported(path)) => {
                self.report(
                    format!("{} · {}", self.t("Exported", "Exportado"), path.display()),
                    false,
                );
            }
            Ok(Outcome::Validated(results)) => {
                self.validation = results;
                self.report(self.t("Validation complete", "Validación completa"), false);
            }
            Ok(Outcome::Diagnosed(id, report)) => {
                self.topology = Some((id, report));
                self.report(
                    self.t("Mesh analysis complete", "Diagnóstico de malla completo"),
                    false,
                );
            }
            Err(tntmesh_core::Error::PrintVolume { part, printer }) => {
                self.report(
                    format!(
                        "{part} · {} {printer}",
                        self.t(
                            "Exceeds the print volume of",
                            "Excede el volumen de impresión de"
                        )
                    ),
                    true,
                );
            }
            Err(tntmesh_core::Error::ExportSolid { part, source }) => {
                self.report(
                    format!(
                        "{part} · {} · {source}",
                        self.t(
                            "3MF requires a closed solid",
                            "El formato 3MF requiere un sólido cerrado"
                        )
                    ),
                    true,
                );
            }
            Err(error) if matches!(job, Job::Boolean) => {
                let message = boolean_message(self.lang, &error)
                    .map(str::to_owned)
                    .unwrap_or_else(|| error.to_string());
                self.report(message, true);
            }
            Err(error) if matches!(job, Job::Pattern) => {
                let message = pattern_message(self.lang, &error)
                    .map(str::to_owned)
                    .unwrap_or_else(|| error.to_string());
                self.report(message, true);
            }
            Err(error) => {
                self.after_save = None;
                self.report(
                    format!(
                        "{} · {error}",
                        self.t("Operation failed", "La operación falló")
                    ),
                    true,
                );
            }
        }
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            project: self.project.clone(),
            selected: self.selected,
            revision: self.revision,
        }
    }

    pub fn replace(&mut self, project: Project, selected: Option<u64>) {
        self.boolean.preview = None;
        if self.undo.len() == 24 {
            self.undo.remove(0);
        }
        self.undo.push(self.snapshot());
        self.redo.clear();
        self.project = project;
        self.next_revision += 1;
        self.revision = self.next_revision;
        self.validation.clear();
        self.topology = None;
        self.refresh_print_view(selected);
        self.select(selected);
    }

    fn restore(&mut self, snapshot: Snapshot) {
        self.boolean.preview = None;
        self.project = snapshot.project;
        self.revision = snapshot.revision;
        self.refresh_print_view(snapshot.selected);
        self.select(snapshot.selected);
        self.validation.clear();
        self.topology = None;
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo.pop() {
            self.redo.push(self.snapshot());
            self.restore(previous);
            self.report(self.t("Change undone", "Cambio deshecho"), false);
        }
    }

    fn redo(&mut self) {
        if let Some(next) = self.redo.pop() {
            self.undo.push(self.snapshot());
            self.restore(next);
            self.report(self.t("Change redone", "Cambio rehecho"), false);
        }
    }

    fn reset_document(&mut self, project: Project, path: Option<PathBuf>) {
        self.recovery.clear();
        self.project = project;
        self.path = path;
        self.selected = None;
        self.selected_bounds = None;
        self.undo.clear();
        self.redo.clear();
        self.validation.clear();
        self.topology = None;
        self.revision = 0;
        self.saved_revision = 0;
        self.explode = 0.0;
        self.camera = Camera::default();
        self.alternate_camera = Camera::default();
        self.printing = false;
        self.plate = 0;
        self.print_status.clear();
        self.print_assignment_draft = None;
        self.boolean = BooleanDraft::default();
        self.pattern = PatternDraft::default();
        self.set_tool(Tool::Select);
    }

    fn refresh_print_view(&mut self, selection: Option<u64>) {
        if self.printing {
            if let Some(object) = selection.and_then(|id| self.project.object(id)) {
                self.plate = object.print_placement().plate;
            } else {
                self.plate = self.plate.min(self.last_occupied_plate());
            }
            self.print_status = self.project.print_status(self.plate);
        }
    }

    pub fn last_occupied_plate(&self) -> usize {
        self.project
            .objects
            .iter()
            .filter(|object| object.visible)
            .map(|object| object.print_placement().plate)
            .max()
            .unwrap_or(0)
    }

    pub fn change_plate(&mut self, plate: usize) {
        self.plate = plate;
        self.print_status = self.project.print_status(plate);
        self.select(self.selected);
        self.fit();
    }

    pub fn display_printer(&self) -> &Printer {
        if self.printing {
            self.project.bed_printer(self.plate)
        } else {
            self.selected
                .and_then(|id| self.project.object(id))
                .map_or(&self.project.printer, |object| {
                    self.project.part_printer(object)
                })
        }
    }

    fn change_workspace(&mut self, printing: bool) {
        if self.printing == printing {
            return;
        }
        self.printing = printing;
        std::mem::swap(&mut self.camera, &mut self.alternate_camera);
        self.set_tool(Tool::Select);
        self.refresh_print_view(self.selected);
        self.select(self.selected);
        if printing {
            self.fit();
            self.compact_panels = true;
        }
    }

    pub fn select(&mut self, id: Option<u64>) {
        self.design.anchor = None;
        let id = id.filter(|&id| {
            self.project.object(id).is_some_and(|object| {
                object.visible && (!self.printing || object.print_placement().plate == self.plate)
            })
        });
        if self.selected != id {
            self.print_assignment_draft = None;
            self.boolean.preview = None;
        }
        self.selected = id;
        self.selected_bounds = self
            .selected
            .and_then(|id| self.project.object(id))
            .and_then(|object| {
                if self.printing {
                    self.print_status
                        .iter()
                        .find(|status| status.id == object.id)
                        .map(|status| status.bounds)
                } else {
                    Some(object.bounds())
                }
            });
        self.cut = None;
        self.connector_at = None;
        if let Some(bounds) = self.selected_bounds {
            self.cut_offset = bounds.center()[self.cut_axis];
        }
    }

    pub fn set_tool(&mut self, tool: Tool) {
        if tool != self.tool {
            self.boolean.preview = None;
        }
        self.tool = tool;
        self.design.anchor = None;
        self.fit_key = None;
        if tool == Tool::Calibration {
            self.lab.printer = self.project.printer.clone();
            self.lab
                .material_profile
                .clone_from(&self.project.material_profile);
            self.lab.material = self.project.material_name().to_owned();
        }
        self.cut = None;
        self.drag_start = None;
        self.connector_at = None;
    }

    pub fn fit(&mut self) {
        if self.printing {
            let half = self.display_printer().size() * 0.5;
            let bed = Bounds {
                min: (-half).with_z(0.0),
                max: half.with_z(0.0),
            };
            let bounds = self
                .print_status
                .iter()
                .map(|status| status.bounds)
                .fold(bed, Bounds::union);
            self.camera.fit(bounds);
            return;
        }
        let bounds = self
            .visible_objects()
            .map(|(object, _, shift)| {
                let bounds = object.bounds();
                Bounds {
                    min: bounds.min + shift,
                    max: bounds.max + shift,
                }
            })
            .reduce(Bounds::union);
        if let Some(bounds) = bounds {
            self.camera.fit(bounds);
        }
    }

    pub fn shift(&self, id: u64) -> DVec3 {
        if self.explode == 0.0 {
            return DVec3::ZERO;
        }
        self.project
            .joints
            .iter()
            .find_map(|joint| {
                joint
                    .pieces
                    .iter()
                    .position(|&piece| id == piece)
                    .map(|side| {
                        joint.plane.normal * self.explode * if side == 0 { 1.0 } else { -1.0 }
                    })
            })
            .unwrap_or_default()
    }

    fn import_dialog(&mut self, ctx: &egui::Context) {
        if let Some(paths) = rfd::FileDialog::new()
            .add_filter("STL", &["stl"])
            .pick_files()
        {
            self.import_paths(ctx, paths);
        }
    }

    fn import_paths(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        let mut project = self.project.clone();
        self.start(ctx, Job::Import, move |cancel| {
            let mut selected = None;
            for path in paths {
                cancel.checkpoint()?;
                let name = path
                    .file_stem()
                    .and_then(|name| name.to_str())
                    .unwrap_or("STL")
                    .to_owned();
                selected = Some(project.add(name, stl::read(&path)?, true)?);
            }
            Ok(Outcome::Edited(project, selected, true))
        });
    }

    fn open_path(&mut self, ctx: &egui::Context, path: PathBuf) {
        self.start(ctx, Job::Open, move |_| {
            Ok(Outcome::Opened(tntmesh_core::load(&path)?, path))
        });
    }

    fn save_dialog(&mut self, ctx: &egui::Context, save_as: bool) -> bool {
        let path = if save_as { None } else { self.path.clone() }.or_else(|| {
            rfd::FileDialog::new()
                .add_filter("TNTMesh", &["tntmesh"])
                .set_file_name("Project.tntmesh")
                .save_file()
        });
        let Some(path) = path else { return false };
        let project = self.project.clone();
        self.start(ctx, Job::Save, move |_| {
            tntmesh_core::save(&path, &project)?;
            Ok(Outcome::Saved(path))
        });
        true
    }

    fn request_next(&mut self, ctx: &egui::Context, next: Next) {
        if self.busy.is_some() {
            return;
        }
        if self.revision != self.saved_revision {
            self.pending = Some(next);
        } else {
            self.execute_next(ctx, next);
        }
    }

    fn execute_next(&mut self, ctx: &egui::Context, next: Next) {
        match next {
            Next::New => {
                let mut project = Project::default();
                project.printer = self.printers.preferred();
                self.reset_document(project, None);
                self.notice.0.clear();
            }
            Next::Open => {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("TNTMesh", &["tntmesh"])
                    .pick_file()
                {
                    self.open_path(ctx, path);
                }
            }
            Next::Close => {
                self.recovery.clear();
                self.close_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Next::Recover(entry) => {
                self.start(ctx, Job::Recover, move |_| {
                    let name = entry.name.clone();
                    let (draft, project) = entry.open()?;
                    Ok(Outcome::Recovered(project, draft, name))
                });
            }
        }
    }

    fn handle_input(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested())
            && !self.close_confirmed
            && (self.busy.is_some() || self.revision != self.saved_revision)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            if self.busy.is_some() {
                self.report(
                    self.t(
                        "Wait for the current operation before closing.",
                        "Espera a que termine la operación antes de cerrar.",
                    ),
                    true,
                );
            } else {
                self.recoverable = None;
                self.request_next(ctx, Next::Close);
            }
        }
        if let Some(worker) = &self.busy {
            if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
                worker.cancel();
            }
            return;
        }
        if self.pending.is_some() || self.recoverable.is_some() {
            return;
        }
        if self.printer_editor.is_some() || self.material_editor.is_some() {
            return;
        }
        let files = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|file| file.path.clone())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() {
            self.import_paths(ctx, files);
            return;
        }
        let shortcut = |key| ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, key));
        if shortcut(Key::I) {
            self.import_dialog(ctx);
        }
        if shortcut(Key::O) {
            self.request_next(ctx, Next::Open);
        }
        if shortcut(Key::N) {
            self.request_next(ctx, Next::New);
        }
        if shortcut(Key::S) {
            self.save_dialog(ctx, false);
        }
        if !ctx.wants_keyboard_input() {
            if shortcut(Key::Z) {
                self.undo();
            }
            if shortcut(Key::Y) {
                self.redo();
            }
            if ctx.input(|i| i.key_pressed(Key::F)) {
                self.fit();
            }
        }
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.set_tool(Tool::Select);
        }
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        if self.printer_editor.is_some() || self.material_editor.is_some() {
            let title = if self.printer_editor.is_some() {
                self.t("Printer manager", "Administrador de impresoras")
            } else {
                self.t("Material manager", "Administrador de materiales")
            };
            ui.horizontal_wrapped(|ui| {
                if ui
                    .button(self.t("Back to project", "Volver al proyecto"))
                    .clicked()
                {
                    self.printer_editor = None;
                    self.material_editor = None;
                }
                ui.separator();
                ui.heading(title);
            });
            return;
        }
        let ctx = ui.ctx().clone();
        ui.horizontal_wrapped(|ui| {
            let (mark, _) = ui.allocate_exact_size(Vec2::splat(26.), egui::Sense::hover());
            draw_mark(ui.painter(), mark);
            ui.label(RichText::new("TNTMesh").size(21.).strong());
            ui.separator();
            ui.menu_button(self.t("Project", "Proyecto"), |ui| {
                if ui.button(self.t("New project", "Nuevo proyecto")).clicked() {
                    self.request_next(&ctx, Next::New);
                    ui.close();
                }
                if ui
                    .button(self.t("Open project…", "Abrir proyecto…"))
                    .clicked()
                {
                    self.request_next(&ctx, Next::Open);
                    ui.close();
                }
                if ui.button(self.t("Save as…", "Guardar como…")).clicked() {
                    self.save_dialog(&ctx, true);
                    ui.close();
                }
                if ui
                    .button(self.t(
                        "Recover unsaved project…",
                        "Recuperar proyecto sin guardar…",
                    ))
                    .clicked()
                {
                    self.list_recovery(true);
                    ui.close();
                }
            });
            let primary = egui::Button::new(
                RichText::new(self.t("Import STL", "Importar STL"))
                    .color(INK)
                    .strong(),
            )
            .fill(ORANGE);
            if ui.add(primary).on_hover_text("Ctrl+I").clicked() {
                self.import_dialog(&ctx);
            }
            if ui
                .button(self.t("Save", "Guardar"))
                .on_hover_text("Ctrl+S")
                .clicked()
            {
                self.save_dialog(&ctx, false);
            }
            if ui
                .add_enabled(
                    !self.undo.is_empty(),
                    egui::Button::new(self.t("Undo", "Deshacer")),
                )
                .clicked()
            {
                self.undo();
            }
            if ui
                .add_enabled(
                    !self.redo.is_empty(),
                    egui::Button::new(self.t("Redo", "Rehacer")),
                )
                .clicked()
            {
                self.redo();
            }
            ui.separator();
            if ui.button(self.t("Printers", "Impresoras")).clicked() {
                self.open_printer_manager();
            }
            if ui.button(self.t("Materials", "Materiales")).clicked() {
                self.open_material_manager();
            }
            let before = (self.lang, self.light);
            ui.menu_button(self.t("Settings", "Ajustes"), |ui| {
                ui.selectable_value(&mut self.lang, Lang::En, "English");
                ui.selectable_value(&mut self.lang, Lang::Es, "Español (México)");
                ui.separator();
                let light_label = self.t("Light appearance", "Apariencia clara");
                ui.checkbox(&mut self.light, light_label);
                ui.separator();
                ui.weak(format!("TNTMesh {}", env!("CARGO_PKG_VERSION")));
            });
            if before.1 != self.light {
                self.set_style(&ctx);
            }
            if ctx.content_rect().width() < 1000.0 {
                ui.toggle_value(
                    &mut self.compact_panels,
                    self.lang.t("Inspector", "Inspector"),
                );
            }
        });
        ui.add_space(5.);
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(!self.printing, self.t("Assembly", "Ensamblaje"))
                .clicked()
            {
                self.change_workspace(false);
            }
            if ui
                .selectable_label(self.printing, self.t("Print layout", "Camas de impresión"))
                .clicked()
            {
                self.change_workspace(true);
            }
            ui.separator();
            if self.printing {
                self.print_toolbar(ui);
                return;
            }
            for (tool, label) in [
                (Tool::Select, self.t("Select", "Seleccionar")),
                (Tool::Transform, self.t("Transform", "Transformar")),
                (Tool::Cut, self.t("Cut", "Cortar")),
                (Tool::Connect, self.t("Connector", "Conector")),
                (Tool::Inspect, self.t("Inspect", "Inspeccionar")),
                (
                    Tool::Calibration,
                    self.t("Calibration Lab", "Laboratorio de calibración"),
                ),
                (Tool::Shapes, self.t("Shapes", "Formas")),
                (Tool::Boolean, self.t("Boolean", "Booleanos")),
                (Tool::Decoration, self.t("Text and SVG", "Texto y SVG")),
            ] {
                if ui
                    .add_enabled(
                        self.selected.is_some()
                            || matches!(
                                tool,
                                Tool::Select
                                    | Tool::Calibration
                                    | Tool::Decoration
                                    | Tool::Shapes
                                    | Tool::Boolean
                            ),
                        egui::Button::selectable(self.tool == tool, label),
                    )
                    .clicked()
                {
                    self.set_tool(tool);
                    if tool != Tool::Select {
                        self.compact_panels = true;
                    }
                }
            }
            let enabled = self.boolean.preview.is_none()
                && self.project.objects.iter().any(|item| item.visible);
            self.export_menu(ui, self.t("Export", "Exportar"), false, enabled);
        });
    }

    fn outliner(&mut self, ui: &mut egui::Ui) {
        ui.heading(self.t("Models", "Modelos"));
        ui.add_space(5.);
        if self.project.objects.is_empty() {
            ui.weak(self.t("No models yet.", "Aún no hay modelos."));
            return;
        }
        let mut selected = self.selected;
        egui::ScrollArea::vertical().show(ui, |ui| {
            for item in self.project.objects.iter().rev() {
                if self.printing && (!item.visible || item.print_placement().plate != self.plate) {
                    continue;
                }
                if item.visible {
                    if ui
                        .selectable_label(selected == Some(item.id), &item.name)
                        .clicked()
                    {
                        selected = Some(item.id);
                    }
                } else {
                    ui.label(
                        RichText::new(format!("{} · {}", item.name, self.t("Source", "Original")))
                            .weak(),
                    )
                    .on_hover_text(self.t(
                        "The original geometry is kept in this project.",
                        "El proyecto conserva la geometría original.",
                    ));
                }
            }
        });
        if selected != self.selected {
            self.select(selected);
        }
    }

    fn visible_objects(&self) -> impl Iterator<Item = (&Object, Transform, DVec3)> {
        let isolated = self
            .boolean
            .preview
            .as_ref()
            .and_then(|preview| preview.isolated);
        self.boolean
            .preview
            .as_ref()
            .map_or(&self.project, |preview| &preview.project)
            .objects
            .iter()
            .filter(|object| object.visible)
            .filter(move |object| isolated.is_none_or(|id| object.id == id))
            .filter_map(|object| {
                if self.printing {
                    (object.print_placement().plate == self.plate)
                        .then(|| (object, object.print_transform(), DVec3::ZERO))
                } else {
                    let shift = if self.tool == Tool::Boolean {
                        DVec3::ZERO
                    } else {
                        self.shift(object.id)
                    };
                    Some((object, object.transform, shift))
                }
            })
    }

    fn viewport(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if self.boolean.preview.is_some() {
                ui.strong(self.t("Boolean preview", "Vista previa booleana"));
                ui.separator();
            }
            for (name, yaw, pitch) in [
                (self.t("Isometric", "Isométrica"), -1.05, 0.52),
                (self.t("Front", "Frente"), -std::f64::consts::FRAC_PI_2, 0.0),
                (self.t("Right", "Derecha"), 0.0, 0.0),
                (
                    self.t("Top", "Superior"),
                    -std::f64::consts::FRAC_PI_2,
                    1.569,
                ),
            ] {
                if ui.small_button(name).clicked() {
                    self.camera.set_view(yaw, pitch);
                }
            }
            if ui
                .small_button(self.t("Fit view", "Ajustar vista"))
                .on_hover_text("F")
                .clicked()
            {
                self.fit();
            }
        });
        if self.project.objects.is_empty() {
            self.welcome(ui);
            return;
        }
        let size = ui.available_size().max(Vec2::splat(12.));
        let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
        let rotation = egui::PointerButton::Secondary;
        let middle = egui::PointerButton::Middle;
        let left = egui::PointerButton::Primary;
        let delta = response.drag_motion();
        if response.dragged_by(rotation) {
            self.camera.orbit(delta);
        }
        if response.dragged_by(middle) {
            self.camera.pan(rect, delta);
        }
        if response.hovered() {
            let wheel = ui.input(|input| input.smooth_scroll_delta.y);
            if wheel != 0. {
                self.camera.zoom(wheel);
            }
        }
        let painter = ui.painter_at(rect);
        painter.rect_filled(
            rect,
            7.,
            if self.light {
                Color32::from_rgb(241, 240, 241)
            } else {
                VIEW
            },
        );
        render::draw_bed(
            &painter,
            rect,
            &self.camera,
            self.display_printer().bed(),
            self.volume_visible,
            self.light,
        );
        render::paint_models(
            &painter,
            rect,
            &self.camera,
            self.visible_objects(),
            self.selected,
            |object| {
                self.boolean_tint(object.id)
                    .or_else(|| self.project.part_color(object))
            },
        );
        if self.tool == Tool::Inspect
            && self.show_mesh_issues
            && let Some((id, topology)) = &self.topology
            && self.selected == Some(*id)
            && let Some(object) = self.project.object(*id)
        {
            let transform = object.transform;
            let rotation = transform.rotation();
            let shift = self.shift(*id);
            let project_edge = self.camera.projector(rect);
            for &(edge, issue) in &topology.examples {
                let points = edge.map(|index| {
                    let point = object.mesh.vertices()[index as usize];
                    project_edge(rotation * (point * transform.scale) + transform.position + shift)
                });
                let color = match issue {
                    EdgeProblem::Boundary => Color32::from_rgb(66, 221, 251),
                    EdgeProblem::NonManifold => Color32::from_rgb(255, 100, 135),
                    EdgeProblem::InconsistentWinding => Color32::from_rgb(216, 173, 255),
                };
                painter.line_segment(points, Stroke::new(1.75_f32, color));
            }
        }
        if self.busy.is_some() {
            return;
        }
        if self.tool == Tool::Cut {
            if response.drag_started_by(left) {
                self.drag_start = ui.input(|i| i.pointer.press_origin());
            }
            if let (Some(start), Some(end)) = (self.drag_start, response.interact_pointer_pos()) {
                let end = rect.clamp(end);
                painter.line_segment([start, end], Stroke::new(2.0_f32, ORANGE));
                painter.circle_filled(start, 4., ORANGE);
                painter.circle_filled(end, 4., ORANGE);
                if response.drag_stopped_by(left) {
                    self.drag_start = None;
                    if start.distance(end) >= 8. {
                        self.cut = self.camera.line_plane(rect, start, end).ok();
                    }
                }
            }
            if response.drag_stopped_by(left) {
                self.drag_start = None;
            }
            if let (Some(plane), Some(bounds)) = (self.cut, self.selected_bounds) {
                let center = plane.project(bounds.center());
                let corner = plane.normal.any_orthonormal_vector() * bounds.size().length() * 0.42;
                let second = plane.normal.cross(corner);
                let points = [
                    center + corner + second,
                    center - corner + second,
                    center - corner - second,
                    center + corner - second,
                ];
                let mut outline = points.map(|point| self.camera.project(rect, point));
                let first_edge = outline[1] - outline[0];
                let second_edge = outline[3] - outline[0];
                let area = first_edge.x * second_edge.y - first_edge.y * second_edge.x;
                if area.abs() < 8.0 {
                    let a = self.camera.project(rect, center);
                    let direction = (outline[0] - outline[1]).normalized();
                    let alternate = (outline[0] - outline[3]).normalized();
                    let direction =
                        if outline[0].distance(outline[1]) > outline[0].distance(outline[3]) {
                            direction
                        } else {
                            alternate
                        };
                    let extent = outline
                        .iter()
                        .map(|point| (*point - a).dot(direction).abs())
                        .fold(0.0_f32, f32::max);
                    painter.line_segment(
                        [a - direction * extent, a + direction * extent],
                        Stroke::new(2.0_f32, ORANGE),
                    );
                } else {
                    if area < 0.0 {
                        outline.reverse();
                    }
                    painter.add(egui::Shape::convex_polygon(
                        outline.to_vec(),
                        Color32::from_rgba_unmultiplied(255, 156, 99, 25),
                        Stroke::new(1.0_f32, ORANGE),
                    ));
                }
            }
        }
        if self.tool == Tool::Connect {
            if let Some(id) = self.selected
                && let Some(joint) = self
                    .project
                    .joints
                    .iter()
                    .find(|joint| joint.pieces.contains(&id))
            {
                let shift = self.shift(id);
                let project_marker = self.camera.projector(rect);
                for (point, _) in joint.connectors() {
                    let center = project_marker(point + shift);
                    painter.circle_stroke(
                        center,
                        5.0,
                        Stroke::new(1.5_f32, Color32::from_rgb(133, 224, 243)),
                    );
                }
                if response.clicked_by(left)
                    && let Some(pos) = response.interact_pointer_pos()
                {
                    self.connector_at = self.camera.plane_point(rect, pos, joint.plane, shift);
                    if self.connector_at.is_none() {
                        self.report(
                            self.t(
                                "Rotate the view to face the cut surface.",
                                "Gira la vista hacia la superficie del corte.",
                            ),
                            true,
                        );
                    }
                }
                if let Some(point) = self.connector_at {
                    let center = self.camera.project(rect, point + shift);
                    painter.circle_stroke(center, 9., Stroke::new(2.0_f32, ORANGE));
                    painter.circle_filled(center, 2., ORANGE);
                }
            }
        } else if self.tool != Tool::Cut
            && self.boolean.preview.is_none()
            && response.clicked_by(left)
            && let Some(point) = response.interact_pointer_pos()
        {
            let hit = self.camera.pick(rect, point, self.visible_objects());
            self.select(hit.map(|hit| hit.id));
            if self.tool == Tool::Decoration && self.design.uses_surface() && self.explode == 0.0 {
                self.design.anchor = hit;
            }
        }
        if self.tool == Tool::Decoration
            && self.design.uses_surface()
            && let Some(hit) = self.design.anchor
        {
            let center = self.camera.project(rect, hit.point + self.shift(hit.id));
            painter.circle_stroke(center, 8., Stroke::new(2.0_f32, ORANGE));
            painter.circle_filled(center, 2., ORANGE);
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let fill = if self.light {
            Color32::from_gray(242)
        } else {
            VIEW
        };
        Frame::new()
            .fill(fill)
            .corner_radius(8.)
            .inner_margin(28.)
            .show(ui, |ui| {
                ui.set_min_height((ui.available_height() - 56.).max(170.));
                ui.set_width(ui.available_width());
                ui.with_layout(Layout::top_down(Align::Center), |ui| {
                    ui.add_space((ui.available_height() * 0.24).clamp(8., 135.));
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(62.), egui::Sense::hover());
                    draw_mark(ui.painter(), rect);
                    ui.add_space(8.);
                    ui.heading(
                        RichText::new(self.t(
                            "Prepare a model for printing",
                            "Prepara un modelo para impresión",
                        ))
                        .size(27.)
                        .strong(),
                    );
                    ui.label(
                        RichText::new(self.t(
                            "Drop an STL here, or open an existing project.",
                            "Arrastra un STL aquí o abre un proyecto existente.",
                        ))
                        .weak(),
                    );
                    ui.add_space(10.);
                    let import = egui::Button::new(
                        RichText::new(self.t("Choose STL", "Elegir STL"))
                            .color(INK)
                            .strong(),
                    )
                    .fill(ORANGE);
                    if ui.add_enabled(self.busy.is_none(), import).clicked() {
                        self.import_dialog(&ctx);
                    }
                    if ui
                        .add_enabled(
                            self.busy.is_none(),
                            egui::Button::new(self.t("Open project", "Abrir proyecto")),
                        )
                        .clicked()
                    {
                        self.request_next(&ctx, Next::Open);
                    }
                    if !self.printing
                        && self.tool != Tool::Shapes
                        && ui
                            .add_enabled(
                                self.busy.is_none(),
                                egui::Button::new(self.t("Create a shape", "Crear una forma")),
                            )
                            .clicked()
                    {
                        self.set_tool(Tool::Shapes);
                        self.compact_panels = true;
                    }
                    if ui
                        .add_enabled(
                            self.busy.is_none(),
                            egui::Button::new(
                                self.t("Try the sample figure", "Probar la figura de ejemplo"),
                            ),
                        )
                        .clicked()
                    {
                        let name = self.t("Sample figure", "Figura de ejemplo").to_owned();
                        let mut project = self.project.clone();
                        self.start(&ctx, Job::Example, move |_| {
                            let selected =
                                project.add(name, tntmesh_core::example_figure()?, true)?;
                            Ok(Outcome::Edited(project, Some(selected), true))
                        });
                    }
                });
            });
    }

    fn status(&self, ui: &mut egui::Ui) {
        ui.horizontal_wrapped(|ui| {
            if let Some(worker) = &self.busy {
                ui.spinner();
                let label = if worker.canceled() {
                    self.t("Canceling…", "Cancelando…")
                } else {
                    match worker.job {
                        Job::Import | Job::Example => self.t("Loading model…", "Cargando modelo…"),
                        Job::Open => self.t("Opening project…", "Abriendo proyecto…"),
                        Job::Recover => self.t("Recovering project…", "Recuperando proyecto…"),
                        Job::Save => self.t("Saving project…", "Guardando proyecto…"),
                        Job::Export => self.t("Writing STL…", "Escribiendo STL…"),
                        Job::Export3mf => self.t("Writing 3MF…", "Escribiendo 3MF…"),
                        Job::Cut => self.t("Splitting the solid…", "Dividiendo el sólido…"),
                        Job::Connector => {
                            self.t("Building pin and socket…", "Creando espiga y cavidad…")
                        }
                        Job::Validate => self.t("Checking solids…", "Validando sólidos…"),
                        Job::Diagnose => self.t("Analyzing mesh edges…", "Analizando aristas…"),
                        Job::Clean => self.t(
                            "Cleaning duplicate geometry…",
                            "Eliminando geometría duplicada…",
                        ),
                        Job::Arrange => {
                            self.t("Arranging print beds…", "Organizando camas de impresión…")
                        }
                        Job::FitPrinter => self.t(
                            "Finding a print orientation…",
                            "Buscando una orientación de impresión…",
                        ),
                        Job::Calibration => self.t(
                            "Building calibration samples…",
                            "Generando muestras de calibración…",
                        ),
                        Job::Decoration => self.t(
                            "Building printable outlines…",
                            "Generando contornos imprimibles…",
                        ),
                        Job::Primitive => {
                            self.t("Building a solid shape…", "Generando una forma sólida…")
                        }
                        Job::Boolean => {
                            self.t("Calculating solid regions…", "Calculando regiones sólidas…")
                        }
                        Job::Pattern => self.t("Placing copies…", "Colocando copias…"),
                    }
                };
                ui.label(label);
                if worker.can_cancel()
                    && ui
                        .small_button(self.t("Cancel", "Cancelar"))
                        .on_hover_text("Esc")
                        .clicked()
                {
                    worker.cancel();
                }
            } else if !self.notice.0.is_empty() {
                let status = RichText::new(&self.notice.0);
                ui.label(if self.notice.1 {
                    status.color(ui.visuals().error_fg_color)
                } else {
                    status
                });
            } else {
                let visible = self
                    .project
                    .objects
                    .iter()
                    .filter(|object| object.visible)
                    .count();
                ui.label(format!(
                    "{}  {}  ·  mm",
                    visible,
                    self.t("models", "modelos")
                ));
            }
            ui.separator();
            ui.weak(self.display_printer().name());
            if self.revision != self.saved_revision {
                ui.weak(self.t("Unsaved changes", "Cambios sin guardar"));
            }
        });
    }

    fn unsaved_dialog(&mut self, ctx: &egui::Context) {
        let Some(next) = self.pending.clone() else {
            return;
        };
        let modal = egui::Modal::new(egui::Id::new("unsaved")).show(ctx, |ui| {
            ui.heading(self.t("Save your changes?", "¿Guardar los cambios?"));
            ui.label(self.t(
                "This project has unsaved changes.",
                "Este proyecto tiene cambios sin guardar.",
            ));
            ui.horizontal(|ui| {
                if ui.button(self.t("Save", "Guardar")).clicked() && self.save_dialog(ctx, false) {
                    self.pending = None;
                    self.after_save = Some(next.clone());
                }
                if ui
                    .button(self.t("Discard changes", "Descartar cambios"))
                    .clicked()
                {
                    self.pending = None;
                    self.execute_next(ctx, next);
                }
                if ui.button(self.t("Cancel", "Cancelar")).clicked() {
                    self.pending = None;
                }
            });
        });
        if modal.should_close() {
            self.pending = None;
        }
    }

    fn list_recovery(&mut self, show_empty: bool) {
        match self.recovery.entries() {
            Ok(entries) if show_empty || !entries.is_empty() => self.recoverable = Some(entries),
            Ok(_) => {}
            Err(error) => self.report(
                format!(
                    "{} · {error}",
                    self.t(
                        "Could not list recovery copies",
                        "No se pudieron consultar las copias de recuperación"
                    )
                ),
                true,
            ),
        }
    }

    fn recovery_dialog(&mut self, ctx: &egui::Context) {
        let Some(entries) = &self.recoverable else {
            return;
        };
        let mut selected = None;
        let mut close = false;
        let modal = egui::Modal::new(egui::Id::new("recovery")).show(ctx, |ui| {
            ui.set_width(370.0);
            ui.heading(self.t(
                "Recover an unsaved project",
                "Recuperar un proyecto sin guardar",
            ));
            if entries.is_empty() {
                ui.label(self.t(
                    "There are no recovery copies.",
                    "No hay copias de recuperación.",
                ));
            } else {
                ui.label(self.t(
                    "Choose a copy to reopen. Use Save As to keep it.",
                    "Elige una copia para abrirla y usa Guardar como para conservarla.",
                ));
                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .max_height(240.0)
                    .show(ui, |ui| {
                        for entry in entries {
                            let name = entry.name.as_deref().unwrap_or_else(|| {
                                self.t("Untitled project", "Proyecto sin título")
                            });
                            let age = entry.modified.elapsed().unwrap_or_default();
                            let seconds = age.as_secs();
                            let time = if seconds < 60 {
                                self.t("Less than a minute ago", "Hace menos de un minuto")
                                    .to_owned()
                            } else {
                                let (count, unit) = match seconds {
                                    60..3600 => (seconds / 60, "min"),
                                    3600..86_400 => (seconds / 3600, "h"),
                                    _ => (seconds / 86_400, "d"),
                                };
                                match self.lang {
                                    Lang::En => format!("{count} {unit} ago"),
                                    Lang::Es => format!("Hace {count} {unit}"),
                                }
                            };
                            if ui
                                .add_sized(
                                    [ui.available_width(), 44.0],
                                    egui::Button::new(format!("{name}\n{time}")).wrap(),
                                )
                                .clicked()
                            {
                                selected = Some(entry.clone());
                            }
                        }
                    });
            }
            close = ui.button(self.t("Close", "Cerrar")).clicked();
        });
        if close || modal.should_close() || selected.is_some() {
            self.recoverable = None;
        }
        if let Some(entry) = selected {
            self.request_next(ctx, Next::Recover(entry));
        }
    }

    fn update_recovery(&mut self, ctx: &egui::Context) {
        let dirty = (self.revision != self.saved_revision && !self.close_confirmed)
            .then_some(self.revision);
        if let Err(error) = self
            .recovery
            .tick(ctx, &self.project, self.path.as_deref(), dirty)
        {
            self.report(
                format!(
                    "{} · {error}",
                    self.t(
                        "Could not save a recovery copy",
                        "No se pudo guardar una copia de recuperación"
                    )
                ),
                true,
            );
        }
        self.recovery_dialog(ctx);
    }
}

impl eframe::App for App {
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        storage.set_string("lang", self.t("en", "es-MX").to_owned());
        storage.set_string("light", self.light.to_string());
        eframe::set_value(storage, "calibrations-v1", &self.measurements);
        eframe::set_value(
            storage,
            "dimensional-calibrations-v1",
            &self.dimensional_measurements,
        );
        eframe::set_value(storage, "printers-v1", &self.printers);
        eframe::set_value(storage, "materials-v1", &self.materials);
    }

    fn update(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.collect(ctx);
        self.handle_input(ctx);
        let enabled = self.busy.is_none();
        let compact = ctx.content_rect().width() < 1000.0;
        egui::TopBottomPanel::top("tools")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(12.))
            .show(ctx, |ui| {
                ui.add_enabled_ui(enabled, |ui| self.toolbar(ui));
            });
        egui::TopBottomPanel::bottom("status")
            .frame(Frame::side_top_panel(&ctx.style()).inner_margin(10.))
            .show(ctx, |ui| self.status(ui));
        if self.printer_editor.is_some() || self.material_editor.is_some() {
            egui::CentralPanel::default()
                .frame(Frame::central_panel(&ctx.style()).inner_margin(18.0))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(enabled, |ui| {
                        if self.printer_editor.is_some() {
                            self.printer_manager(ui);
                        } else {
                            self.material_manager(ui);
                        }
                    });
                });
            if self.printers_changed
                && let Some(storage) = frame.storage_mut()
            {
                eframe::set_value(storage, "printers-v1", &self.printers);
                storage.flush();
                self.printers_changed = false;
            }
            if self.materials_changed
                && let Some(storage) = frame.storage_mut()
            {
                eframe::set_value(storage, "materials-v1", &self.materials);
                storage.flush();
                self.materials_changed = false;
            }
            self.unsaved_dialog(ctx);
            self.update_recovery(ctx);
            return;
        }
        if self.tool == Tool::Calibration {
            egui::CentralPanel::default()
                .frame(Frame::central_panel(&ctx.style()).inner_margin(24.0))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().show(ui, |ui| {
                        ui.add_enabled_ui(enabled, |ui| self.calibration_lab(ui))
                    });
                });
            if self.measurements_changed
                && let Some(storage) = frame.storage_mut()
            {
                eframe::set_value(storage, "calibrations-v1", &self.measurements);
                eframe::set_value(
                    storage,
                    "dimensional-calibrations-v1",
                    &self.dimensional_measurements,
                );
                storage.flush();
                self.measurements_changed = false;
            }
            self.unsaved_dialog(ctx);
            self.update_recovery(ctx);
            return;
        }
        if !compact {
            egui::SidePanel::left("models")
                .exact_width(182.)
                .frame(Frame::side_top_panel(&ctx.style()).inner_margin(12.))
                .show(ctx, |ui| {
                    ui.add_enabled_ui(enabled, |ui| self.outliner(ui));
                });
        }
        if !compact || self.compact_panels {
            egui::SidePanel::right("inspector")
                .exact_width(278.)
                .frame(Frame::side_top_panel(&ctx.style()).inner_margin(12.))
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical()
                        .show(ui, |ui| ui.add_enabled_ui(enabled, |ui| self.inspector(ui)));
                });
        }
        egui::CentralPanel::default()
            .frame(Frame::central_panel(&ctx.style()).inner_margin(12.))
            .show(ctx, |ui| {
                if compact && !self.project.objects.is_empty() {
                    ui.menu_button(self.t("Models", "Modelos"), |ui| {
                        ui.set_min_width(160.);
                        ui.add_enabled_ui(enabled, |ui| self.outliner(ui));
                    });
                }
                self.viewport(ui);
            });
        self.unsaved_dialog(ctx);
        self.update_recovery(ctx);
    }
}

fn draw_mark(painter: &egui::Painter, rect: Rect) {
    use egui::Shape;
    let point = |x: f32, y: f32| rect.left_top() + Vec2::new(rect.width() * x, rect.height() * y);
    let triangles = [
        (
            [
                point(0.50, 0.04),
                point(0.93, 0.27),
                point(0.50, 0.51),
                point(0.07, 0.27),
            ],
            ORANGE,
        ),
        (
            [
                point(0.07, 0.33),
                point(0.47, 0.55),
                point(0.47, 0.96),
                point(0.07, 0.74),
            ],
            Color32::from_rgb(213, 112, 66),
        ),
        (
            [
                point(0.53, 0.55),
                point(0.93, 0.33),
                point(0.93, 0.74),
                point(0.53, 0.96),
            ],
            Color32::from_rgb(160, 70, 44),
        ),
    ];
    for (face, color) in triangles {
        painter.add(Shape::convex_polygon(face.to_vec(), color, Stroke::NONE));
    }
}

pub fn icon() -> egui::IconData {
    let size = 64;
    let mut rgba = Vec::with_capacity(size * size * 4);
    for y in 0..size {
        for x in 0..size {
            let (x, y) = (
                (x as f32 + 0.5) / size as f32,
                (y as f32 + 0.5) / size as f32,
            );
            let side = (x - 0.5).abs();
            let top = 0.10 + side * 0.53;
            let ridge = 0.51 - side * 0.53;
            let color = if side > 0.38 || y < top || y > 0.91 - side * 0.53 {
                [25, 23, 27, 255]
            } else if y < ridge - 0.018 {
                ORANGE.to_array()
            } else if y < ridge + 0.012 || side < 0.021 {
                [25, 23, 27, 255]
            } else if x < 0.5 {
                [213, 112, 66, 255]
            } else {
                [160, 70, 44, 255]
            };
            rgba.extend(color);
        }
    }
    egui::IconData {
        rgba,
        width: size as u32,
        height: size as u32,
    }
}
