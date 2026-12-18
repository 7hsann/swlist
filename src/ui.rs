use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui;

use crate::backend;
use crate::models::{AppEntry, AppSource, UninstallMode};

const PAGE_SIZE: usize = 25;

#[derive(Clone, Copy, PartialEq, Eq)]
enum KindFilter {
    Main,
    Deps,
    All,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortBy {
    Name,
    SizeDesc,
}

pub struct SwlistApp {
    apps: Vec<AppEntry>,
    search: String,
    filter: Option<AppSource>,
    kind_filter: KindFilter,
    sort_by: SortBy,
    page: usize,
    active_idx: Option<usize>,
    active_leftovers: Vec<String>,
    mode: UninstallMode,
    status: String,
    pkexec_rx: Option<Receiver<Result<String, String>>>,
    update_rx: Option<Receiver<String>>,
}

impl Default for SwlistApp {
    fn default() -> Self {
        Self {
            apps: backend::load_apps(),
            search: String::new(),
            filter: None,
            kind_filter: KindFilter::Main,
            sort_by: SortBy::Name,
            page: 0,
            active_idx: None,
            active_leftovers: Vec::new(),
            mode: UninstallMode::Remove,
            status: String::new(),
            pkexec_rx: None,
            update_rx: None,
        }
    }
}

impl SwlistApp {
    fn refresh(&mut self) {
        self.apps = backend::load_apps();
        self.active_idx = None;
        self.active_leftovers.clear();
        self.page = 0;
    }

    fn selected_cmd(&self) -> String {
        let selected: Vec<&AppEntry> = self.apps.iter().filter(|a| a.selected).collect();
        if selected.is_empty() {
            String::new()
        } else {
            backend::build_uninstall_cmd(&selected, self.mode)
        }
    }
}

impl eframe::App for SwlistApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.pkexec_rx {
            match rx.try_recv() {
                Ok(Ok(out)) => {
                    self.status = format!("Done.\n{out}");
                    self.pkexec_rx = None;
                    self.refresh();
                }
                Ok(Err(err)) => {
                    self.status = format!("Error:\n{err}");
                    self.pkexec_rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = "Error: uninstall thread stopped unexpectedly.".into();
                    self.pkexec_rx = None;
                }
                Err(TryRecvError::Empty) => ui.ctx().request_repaint(),
            }
        }
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(msg) => {
                    self.status = msg;
                    self.update_rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = "Error: update check stopped unexpectedly.".into();
                    self.update_rx = None;
                }
                Err(TryRecvError::Empty) => ui.ctx().request_repaint(),
            }
        }
        let busy = self.pkexec_rx.is_some();
        let checking_update = self.update_rx.is_some();
        let cmd = self.selected_cmd();

        egui::Panel::top("top_bar").show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("swlist");
                ui.label(format!("({} apps)", self.apps.len()));
                ui.separator();
                ui.label("Search:");
                if ui.text_edit_singleline(&mut self.search).changed() {
                    self.page = 0;
                }
                if ui
                    .add_enabled(!busy, egui::Button::new("Refresh"))
                    .clicked()
                {
                    self.refresh();
                    self.status = "List refreshed.".into();
                }
                if ui
                    .add_enabled(!checking_update, egui::Button::new("Check update"))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    thread::spawn(move || {
                        let _ = tx.send(backend::check_update());
                    });
                    self.update_rx = Some(rx);
                    self.status = "Checking GitHub releases...".into();
                }
            });
            ui.horizontal(|ui| {
                for (val, label) in [
                    (None, "All"),
                    (Some(AppSource::Apt), "APT"),
                    (Some(AppSource::Flatpak), "Flatpak"),
                    (Some(AppSource::Opt), "/opt"),
                ] {
                    if ui.selectable_value(&mut self.filter, val, label).changed() {
                        self.page = 0;
                    }
                }
                ui.separator();
                for (val, label) in [
                    (KindFilter::Main, "Main Apps"),
                    (KindFilter::Deps, "Deps / Other"),
                    (KindFilter::All, "All Types"),
                ] {
                    if ui
                        .selectable_value(&mut self.kind_filter, val, label)
                        .changed()
                    {
                        self.page = 0;
                    }
                }
            });
        });

        egui::Panel::bottom("action_bar").show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                ui.add_enabled_ui(!busy, |ui| {
                    ui.radio_value(&mut self.mode, UninstallMode::Remove, "Remove");
                    ui.radio_value(&mut self.mode, UninstallMode::Purge, "Purge (clean)");
                });
                ui.separator();
                let has_cmd = !cmd.is_empty();
                if ui
                    .add_enabled(has_cmd, egui::Button::new("Clear all"))
                    .clicked()
                {
                    for app in &mut self.apps {
                        app.selected = false;
                    }
                    self.status = "Cleared selection.".into();
                }
                if ui.add_enabled(has_cmd, egui::Button::new("Copy")).clicked() {
                    ui.ctx().copy_text(cmd.clone());
                    self.status = "Copied command to clipboard.".into();
                }
                if ui
                    .add_enabled(has_cmd && !busy, egui::Button::new("Run (pkexec)"))
                    .clicked()
                {
                    let (tx, rx) = mpsc::channel();
                    let job_cmd = cmd.clone();
                    thread::spawn(move || {
                        let _ = tx.send(backend::run_pkexec(&job_cmd));
                    });
                    self.pkexec_rx = Some(rx);
                    self.status = "Running uninstall via pkexec...".into();
                }
                if ui
                    .add_enabled(has_cmd && !busy, egui::Button::new("Run in Terminal"))
                    .clicked()
                {
                    match backend::run_in_terminal(&cmd) {
                        Ok(()) => {
                            self.status =
                                "Launched gnome-terminal. Click Refresh after done.".into();
                        }
                        Err(err) => self.status = err,
                    }
                }
            });
            let mut preview = cmd;
            ui.add(
                egui::TextEdit::singleline(&mut preview)
                    .desired_width(f32::INFINITY)
                    .hint_text("Select apps to generate uninstall command")
                    .interactive(true),
            );
            if !self.status.is_empty() {
                egui::ScrollArea::vertical()
                    .id_salt("status_log")
                    .max_height(80.0)
                    .show(ui, |ui| {
                        ui.monospace(&self.status);
                    });
            }
        });

        if let Some(idx) = self.active_idx
            && let Some(app) = self.apps.get(idx)
        {
            egui::Panel::right("deps_panel")
                .default_size(280.0)
                .show_inside(ui, |ui| {
                    ui.heading(&app.name);
                    ui.label(format!("ID: {}", app.id));
                    ui.label(format!("Source: {}", app.source.label()));
                    ui.label(format!("Version: {}", app.version));
                    ui.label(format!("Size: {}", app.size));
                    if !app.desc.is_empty() {
                        ui.label(&app.desc);
                    }
                    ui.separator();
                    ui.strong("Dependencies");
                    if app.deps.is_empty() {
                        ui.label("No tracked dependencies.");
                    } else {
                        egui::ScrollArea::vertical()
                            .id_salt("deps_scroll")
                            .max_height(220.0)
                            .show(ui, |ui| {
                                for dep in &app.deps {
                                    ui.label(dep);
                                }
                            });
                    }
                    ui.separator();
                    ui.strong("User Data ($HOME)");
                    if self.active_leftovers.is_empty() {
                        ui.label("No exact matching folders found.");
                    } else {
                        for path in &self.active_leftovers {
                            ui.monospace(path);
                        }
                        if ui.button("Copy cleanup cmd").clicked() {
                            let cmd = backend::build_leftover_cmd(&self.active_leftovers);
                            ui.ctx().copy_text(cmd);
                            self.status = "Copied $HOME cleanup command.".into();
                        }
                    }
                });
        }

        let query = self.search.to_lowercase();
        let mut filtered: Vec<usize> = self
            .apps
            .iter()
            .enumerate()
            .filter(|(_, app)| {
                let kind_ok = match self.kind_filter {
                    KindFilter::Main => app.is_main,
                    KindFilter::Deps => !app.is_main,
                    KindFilter::All => true,
                };
                kind_ok
                    && self.filter.is_none_or(|f| app.source == f)
                    && (query.is_empty()
                        || app.name.to_lowercase().contains(&query)
                        || app.id.to_lowercase().contains(&query)
                        || app.desc.to_lowercase().contains(&query))
            })
            .map(|(i, _)| i)
            .collect();
        match self.sort_by {
            SortBy::Name => {} // apps already sorted by name on load
            SortBy::SizeDesc => {
                filtered.sort_by(|&a, &b| {
                    backend::parse_size_kb(&self.apps[b].size)
                        .cmp(&backend::parse_size_kb(&self.apps[a].size))
                });
            }
        }
        let total_pages = filtered.len().max(1).div_ceil(PAGE_SIZE);
        self.page = self.page.min(total_pages - 1);
        let start = self.page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(filtered.len());

        let mut clicked_idx = None;
        egui::CentralPanel::default().show_inside(ui, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.page > 0, egui::Button::new("Prev"))
                    .clicked()
                {
                    self.page -= 1;
                }
                ui.label(format!(
                    "Page {} / {} ({} matching)",
                    self.page + 1,
                    total_pages,
                    filtered.len()
                ));
                if ui
                    .add_enabled(self.page + 1 < total_pages, egui::Button::new("Next"))
                    .clicked()
                {
                    self.page += 1;
                }
                ui.separator();
                ui.label("Sort:");
                if ui
                    .selectable_value(&mut self.sort_by, SortBy::Name, "Name")
                    .changed()
                {
                    self.page = 0;
                }
                if ui
                    .selectable_value(&mut self.sort_by, SortBy::SizeDesc, "Size")
                    .changed()
                {
                    self.page = 0;
                }
            });

            egui::ScrollArea::vertical()
                .id_salt("apps_scroll")
                .show(ui, |ui| {
                    egui::Grid::new("apps_grid")
                        .striped(true)
                        .min_col_width(50.0)
                        .show(ui, |ui| {
                            ui.strong("");
                            ui.strong("App");
                            ui.strong("Source");
                            ui.strong("Version");
                            ui.strong("Size");
                            ui.strong("Description");
                            ui.end_row();
                            for &i in &filtered[start..end] {
                                let app = &mut self.apps[i];
                                ui.checkbox(&mut app.selected, "");
                                if ui
                                    .selectable_label(self.active_idx == Some(i), &app.name)
                                    .clicked()
                                {
                                    clicked_idx = Some(i);
                                }
                                ui.label(app.source.label());
                                ui.label(&app.version);
                                ui.label(&app.size);
                                ui.label(&app.desc);
                                ui.end_row();
                            }
                        });
                });
        });

        if let Some(i) = clicked_idx {
            self.active_idx = Some(i);
            if let Some(app) = self.apps.get_mut(i) {
                if app.deps.is_empty() && app.source != AppSource::Opt {
                    app.deps = backend::fetch_deps(app);
                }
                self.active_leftovers = backend::find_leftovers(app);
            }
        }
    }
}

