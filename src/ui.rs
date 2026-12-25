use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke, Visuals};

use crate::backend;
use crate::models::{AppEntry, AppSource, UninstallMode};

const PAGE_SIZE: usize = 25;
const BG: Color32 = Color32::from_rgb(0x0E, 0x11, 0x24);
const BORDER: Color32 = Color32::from_rgb(0x28, 0x30, 0x52);
const TITLE: Color32 = Color32::from_rgb(0x4C, 0x9A, 0xFF);
const SOURCE: Color32 = Color32::from_rgb(0x5E, 0xEA, 0xD4);
const CARD: Color32 = Color32::from_rgb(0x17, 0x1E, 0x45);
const WELL: Color32 = Color32::from_rgb(0x0A, 0x0F, 0x26);
const SELECTED: Color32 = Color32::from_rgb(0x1E, 0x3A, 0x8A);
const ACCENT: Color32 = Color32::from_rgb(0x2F, 0x6B, 0xFF);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0xF1, 0xF4, 0xFF);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0xC3, 0xCA, 0xE8);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x8E, 0x98, 0xC4);
const DANGER: Color32 = Color32::from_rgb(0xFF, 0x6B, 0x81);

pub fn apply_theme(ctx: &egui::Context) {
    let mut v = Visuals::dark();
    v.panel_fill = BG;
    v.window_fill = CARD;
    v.extreme_bg_color = WELL;
    v.override_text_color = Some(TEXT_PRIMARY);
    v.selection.bg_fill = SELECTED;
    v.selection.stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.window_stroke = Stroke::new(1.0_f32, BORDER);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
    ctx.set_visuals(v);

    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.interact_size.y = 32.0;
    #[cfg(debug_assertions)]
    {
        style.debug.warn_if_rect_changes_id = false;
    }
    ctx.set_global_style(style);
}

fn flat(fill: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .corner_radius(CornerRadius::same(8))
        .stroke(Stroke::new(1.0_f32, BORDER))
}

fn show_neu_card<R>(
    ui: &mut egui::Ui,
    _radius: u8,
    padding: i8,
    _selected: bool,
    _shadow_offset: i8,
    _shadow_blur: u8,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    egui::Frame::new()
        .inner_margin(Margin::same(padding))
        .show(ui, add_contents)
}

const COL_W: f32 = 72.0; // width of Size and Date columns

fn styled_button(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    enabled: bool,
    danger: bool,
    left: bool,
) -> egui::Response {
    let color = if !enabled {
        TEXT_MUTED
    } else if danger {
        DANGER
    } else {
        TEXT_PRIMARY
    };
    let text = egui::RichText::new(label).size(13.0).color(color);
    let button = if left {
        egui::Button::new((text, egui::Atom::grow())) // grow fills the right side
    } else {
        egui::Button::new(text)
    };
    let button = button
        .fill(Color32::TRANSPARENT)
        .stroke(Stroke::NONE)
        .min_size(egui::vec2(56.0, 32.0));
    let resp = ui.add_enabled(enabled, button);
    if active || resp.has_focus() {
        ui.painter().hline(
            resp.rect.x_range(),
            resp.rect.bottom(),
            Stroke::new(2.0_f32, ACCENT),
        );
    }
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn neu_button(ui: &mut egui::Ui, label: &str, active: bool, enabled: bool, danger: bool) -> egui::Response {
    styled_button(ui, label, active, enabled, danger, false)
}

fn side_button(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    styled_button(ui, label, active, true, false, true)
}

fn soft_search(ui: &mut egui::Ui, text: &mut String) -> egui::Response {
    ui.add_sized(
        [ui.available_width(), 32.0],
        egui::TextEdit::singleline(text)
            .vertical_align(egui::Align::Center)
            .frame(egui::Frame::NONE)
            .hint_text("Search applications"),
    )
}

fn neu_well() -> egui::Frame {
    flat(WELL).inner_margin(Margin::symmetric(10, 6))
}

fn bar_frame(_bottom: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(BG)
        .inner_margin(Margin::symmetric(16, 12))
}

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
    DateDesc,
}

#[derive(Clone)]
struct PendingUninstall {
    names: Vec<String>,
    user_cmd: String,
    root_cmd: String,
    apt_preview: Option<String>,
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
    active_date: String,
    active_publisher: String,
    active_perms: Vec<String>,
    mode: UninstallMode,
    status: String,
    confirm: Option<PendingUninstall>,
    pkexec_rx: Option<Receiver<Result<String, String>>>,
    update_rx: Option<Receiver<String>>,
    update_msg: String,
    load_rx: Option<Receiver<Vec<AppEntry>>>,
}

fn spawn_load() -> Receiver<Vec<AppEntry>> {
    let (tx, rx) = mpsc::channel();
    for load in [backend::load_apt, backend::load_flatpak, backend::load_opt] {
        let tx = tx.clone();
        thread::spawn(move || {
            let mut apps = load();
            for app in &mut apps {
                app.modified = backend::modified_secs(app);
                app.date_text = backend::date_text(app.modified);
            }
            let _ = tx.send(apps);
        });
    }
    rx
}

impl Default for SwlistApp {
    fn default() -> Self {
        Self {
            apps: Vec::new(),
            load_rx: Some(spawn_load()),
            search: String::new(),
            filter: None,
            kind_filter: KindFilter::Main,
            sort_by: SortBy::Name,
            page: 0,
            active_idx: None,
            active_leftovers: Vec::new(),
            active_date: String::new(),
            active_publisher: String::new(),
            active_perms: Vec::new(),
            mode: UninstallMode::Remove,
            status: String::new(),
            confirm: None,
            pkexec_rx: None,
            update_rx: None,
            update_msg: String::new(),
        }
    }
}

impl SwlistApp {
    fn refresh(&mut self) {
        self.apps.clear();
        self.update_msg.clear();
        self.load_rx = Some(spawn_load());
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

    fn render_top_bar(&mut self, ui: &mut egui::Ui, busy: bool, checking_update: bool) {
        egui::Panel::top("top_bar")
            .frame(bar_frame(false))
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            egui::RichText::new("swlist")
                                .size(20.0)
                                .color(TEXT_PRIMARY)
                                .strong(),
                        );
                        ui.label(
                            egui::RichText::new(
                                if self.load_rx.is_some() {
                                    "Loading...".to_owned()
                                } else {
                                    format!("{} installed apps", self.apps.len())
                                }
                            )
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                        let update = neu_button(ui, "Update", checking_update, !checking_update, false);
                        // painted, not laid out, so the header never grows
                        if let Some(line) = self.update_msg.lines().next() {
                            ui.painter().text(
                                update.rect.right_bottom() + egui::vec2(0.0, 2.0),
                                egui::Align2::RIGHT_TOP,
                                line,
                                egui::FontId::proportional(11.0),
                                TEXT_MUTED,
                            );
                        }
                        if !self.update_msg.is_empty() {
                            update.clone().on_hover_text(self.update_msg.as_str());
                        }
                        if update.clicked() {
                            let (tx, rx) = mpsc::channel();
                            thread::spawn(move || {
                                let _ = tx.send(backend::check_update());
                            });
                            self.update_rx = Some(rx);
                            self.update_msg = "Checking GitHub releases...".into();
                        }
                        if neu_button(ui, "Refresh", false, !busy, false).clicked() {
                            self.refresh();
                        }
                    });
                });
            });
    }

    fn render_sidebar(&mut self, ui: &mut egui::Ui) {
        let count_src = |src: Option<AppSource>| {
            self.apps
                .iter()
                .filter(|a| src.is_none_or(|s| a.source == s))
                .count()
        };
        let count_kind = |kind: KindFilter| {
            self.apps
                .iter()
                .filter(|a| match kind {
                    KindFilter::Main => a.is_main,
                    KindFilter::Deps => !a.is_main,
                    KindFilter::All => true,
                })
                .count()
        };

        egui::Panel::left("sidebar")
            .exact_size((ui.available_width() * 0.16).clamp(160.0, 200.0))
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(12, 12)),
            )
            .show_inside(ui, |ui| {
                egui::ScrollArea::vertical().id_salt("side_scroll").show(ui, |ui| {
                ui.label(
                    egui::RichText::new("Sources")
                        .size(12.0)
                        .color(TEXT_MUTED)
                        .strong(),
                );
                ui.add_space(4.0);
                for (val, label) in [
                    (None, "All Apps"),
                    (Some(AppSource::Apt), "APT"),
                    (Some(AppSource::Flatpak), "Flatpak"),
                    (Some(AppSource::Opt), "/opt"),
                ] {
                    let selected = self.filter == val;
                    ui.horizontal(|ui| {
                        if side_button(ui, label, selected).clicked() && !selected {
                            self.filter = val;
                            self.page = 0;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(count_src(val).to_string())
                                    .monospace()
                                    .size(11.0)
                                    .color(if selected { ACCENT } else { TEXT_MUTED }),
                            );
                        });
                    });
                }

                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new("Type")
                        .size(12.0)
                        .color(TEXT_MUTED)
                        .strong(),
                );
                ui.add_space(4.0);
                for (val, label) in [
                    (KindFilter::Main, "Main apps"),
                    (KindFilter::Deps, "Deps / other"),
                    (KindFilter::All, "All types"),
                ] {
                    let selected = self.kind_filter == val;
                    ui.horizontal(|ui| {
                        if side_button(ui, label, selected).clicked() && !selected {
                            self.kind_filter = val;
                            self.page = 0;
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.label(
                                egui::RichText::new(count_kind(val).to_string())
                                    .monospace()
                                    .size(11.0)
                                    .color(if selected { ACCENT } else { TEXT_MUTED }),
                            );
                        });
                    });
                }
                });
            });
    }

    fn render_actions(&mut self, ui: &mut egui::Ui, busy: bool, cmd: &str) {
        let has_cmd = !cmd.is_empty();
                ui.horizontal(|ui| {
                    if neu_button(
                        ui,
                        "Remove",
                        self.mode == UninstallMode::Remove,
                        !busy,
                        false,
                    )
                    .clicked()
                    {
                        self.mode = UninstallMode::Remove;
                    }
                    if neu_button(ui, "Purge", self.mode == UninstallMode::Purge, !busy, true)
                        .clicked()
                    {
                        self.mode = UninstallMode::Purge;
                    }
                });

                neu_well().show(ui, |ui| {
                    let mut preview = cmd;
                    ui.add(
                        egui::TextEdit::singleline(&mut preview)
                            .desired_width(f32::INFINITY)
                            .frame(egui::Frame::NONE)
                            .font(egui::TextStyle::Monospace)
                            .hint_text("Nothing to run"),
                    );
                });

                ui.horizontal_wrapped(|ui| {
                    if neu_button(ui, "Copy", false, has_cmd, false).clicked() {
                        ui.ctx().copy_text(cmd.to_owned());
                        self.status = "Copied command".into();
                    }
                    let is_purge = self.mode == UninstallMode::Purge;
                    if neu_button(ui, "Run (pkexec)", busy, has_cmd && !busy, is_purge).clicked() {
                        let selected: Vec<&AppEntry> =
                            self.apps.iter().filter(|a| a.selected).collect();
                        let (user_cmd, root_cmd) =
                            backend::build_uninstall_parts(&selected, self.mode);
                        self.confirm = Some(PendingUninstall {
                            names: selected
                                .iter()
                                .filter(|a| a.source != AppSource::Opt || self.mode == UninstallMode::Purge)
                                .map(|a| format!("{} ({})", a.name, a.source.label()))
                                .collect(),
                            user_cmd,
                            root_cmd,
                            apt_preview: backend::preview_apt(&selected, self.mode),
                        });
                    }
                    if neu_button(ui, "Terminal", false, has_cmd && !busy, false).clicked() {
                        match backend::run_in_terminal(cmd) {
                            Ok(()) => {
                                self.status = "Terminal opened. Refresh when done.".into();
                            }
                            Err(err) => self.status = err,
                        }
                    }
                    if neu_button(ui, "Open Folder", false, true, false).clicked() {
                        if let Some(app) = self.active_idx.and_then(|i| self.apps.get(i)) {
                            if let Err(err) = backend::open_folder(app) {
                                self.status = err;
                            }
                        }
                    }
                });

                if !self.status.is_empty() {
                    egui::ScrollArea::vertical()
                        .id_salt("status_log")
                        .max_height(64.0)
                        .show(ui, |ui| {
                            ui.label(
                                egui::RichText::new(&self.status)
                                    .monospace()
                                    .size(11.0)
                                    .color(TEXT_SECONDARY),
                            );
                        });
                }
    }

    fn render_detail_pane(&mut self, ui: &mut egui::Ui, busy: bool, cmd: &str) {
        let mut copy_cleanup = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(16)))
            .show_inside(ui, |ui| {
                let Some(idx) = self.active_idx else {
                    if !self.status.is_empty() {
                        ui.label(egui::RichText::new(&self.status).size(11.0).color(TEXT_SECONDARY));
                    }
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new("Select an app to inspect details")
                                .size(13.0)
                                .color(TEXT_MUTED),
                        );
                    });
                    return;
                };
                // copy, so the action buttons can borrow self
                let Some(app) = self.apps.get(idx).cloned() else {
                    self.active_idx = None;
                    return;
                };

                egui::ScrollArea::vertical()
                    .id_salt("detail_scroll")
                    .show(ui, |ui| {
                        show_neu_card(ui, 50, 0, false, 14, 32, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.label(
                                    egui::RichText::new(&app.name)
                                    .size(22.0)
                                    .color(TITLE),
                                );
                            });
                            ui.label(
                                egui::RichText::new(&app.id)
                                    .monospace()
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(12.0);
                            egui::Grid::new("detail_meta")
                                .num_columns(2)
                                .spacing([16.0, 6.0])
                                .show(ui, |ui| {
                                    ui.label(egui::RichText::new("Source").color(TEXT_MUTED));
                                    ui.label(
                                        egui::RichText::new(app.source.label())
                                            .size(15.0)
                                            .color(SOURCE),
                                    );
                                    ui.end_row();
                                    ui.label(egui::RichText::new("Version").color(TEXT_MUTED));
                                    ui.label(
                                        egui::RichText::new(&app.version)
                                            .monospace()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.end_row();
                                    ui.label(egui::RichText::new("Size").color(TEXT_MUTED));
                                    ui.label(
                                        egui::RichText::new(&app.size)
                                            .monospace()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.end_row();
                                    ui.label(egui::RichText::new("Updated").color(TEXT_MUTED));
                                    ui.label(
                                        egui::RichText::new(&self.active_date)
                                            .monospace()
                                            .color(TEXT_PRIMARY),
                                    );
                                    ui.end_row();
                                    ui.label(egui::RichText::new("Publisher").color(TEXT_MUTED));
                                    ui.label(egui::RichText::new(&self.active_publisher).color(TEXT_PRIMARY));
                                    ui.end_row();
                                });

                            ui.add_space(12.0);
                            self.render_actions(ui, busy, cmd);

                            if !app.desc.is_empty() {
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("Description")
                                        .size(13.0)
                                        .color(TITLE)
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(&app.desc)
                                        .size(13.0)
                                        .color(TEXT_PRIMARY),
                                );
                            }

                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("Permissions")
                                    .size(13.0)
                                    .color(TITLE)
                                    .strong(),
                            );
                            for line in &self.active_perms {
                                ui.label(
                                    egui::RichText::new(line)
                                        .size(12.0)
                                        .color(TEXT_SECONDARY),
                                );
                            }
                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("Dependencies")
                                    .size(13.0)
                                    .color(TITLE)
                                    .strong(),
                            );
                            if app.deps.is_empty() {
                                ui.label(
                                    egui::RichText::new("No tracked dependencies")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                for dep in &app.deps {
                                    ui.label(
                                        egui::RichText::new(dep)
                                            .monospace()
                                            .size(12.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                }
                            }

                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("User data ($HOME)")
                                    .size(13.0)
                                    .color(TITLE)
                                    .strong(),
                            );
                            if self.active_leftovers.is_empty() {
                                ui.label(
                                    egui::RichText::new("No matching folders found")
                                        .size(12.0)
                                        .color(TEXT_MUTED),
                                );
                            } else {
                                for path in &self.active_leftovers {
                                    ui.label(
                                        egui::RichText::new(path)
                                            .monospace()
                                            .size(11.0)
                                            .color(TEXT_SECONDARY),
                                    );
                                }
                                ui.add_space(4.0);
                                if neu_button(ui, "Copy cleanup command", false, true, false)
                                    .clicked()
                                {
                                    copy_cleanup = true;
                                }
                            }
                        });
                    });
            });

        if copy_cleanup {
            let cmd = backend::build_leftover_cmd(&self.active_leftovers);
            ui.ctx().copy_text(cmd);
            self.status = "Copied $HOME cleanup command".into();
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
                    self.refresh();
                }
                Err(TryRecvError::Disconnected) => {
                    self.status = "Error: uninstall thread stopped unexpectedly.".into();
                    self.pkexec_rx = None;
                    self.refresh();
                }
                Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }
        if let Some(rx) = &self.update_rx {
            match rx.try_recv() {
                Ok(msg) => {
                    self.update_msg = msg;
                    self.update_rx = None;
                }
                Err(TryRecvError::Disconnected) => {
                    self.update_msg = "Error: update check stopped unexpectedly.".into();
                    self.update_rx = None;
                }
                Err(TryRecvError::Empty) => ui.ctx().request_repaint_after(std::time::Duration::from_millis(100)),
            }
        }

        if let Some(rx) = &self.load_rx {
            match rx.try_recv() {
            Ok(batch) => {
            // remember the viewed app, sorting moves it
            let active = self
                .active_idx
                .and_then(|i| self.apps.get(i))
                .map(|a| (a.source, a.id.clone()));
                self.apps.extend(batch);
                self.apps.sort_by_cached_key(|a| a.name.to_lowercase());
                self.active_idx = active.and_then(|(source, id)| {
                    self.apps.iter().position(|a| a.source == source && a.id == id)
                });
                ui.ctx().request_repaint();
            }
                Err(TryRecvError::Empty) => ui
                    .ctx()
                    .request_repaint_after(std::time::Duration::from_millis(100)),
                Err(TryRecvError::Disconnected) => self.load_rx = None,
            }
        }

        let busy = self.pkexec_rx.is_some();
        if busy && ui.input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "Uninstall still running. Wait until it finishes.".into();
        }
        let checking_update = self.update_rx.is_some();
        let cmd = self.selected_cmd();

        self.render_top_bar(ui, busy, checking_update);
        self.render_sidebar(ui);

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

        if self.sort_by == SortBy::SizeDesc {
            filtered.sort_by(|&a, &b| {
                backend::parse_size_kb(&self.apps[b].size)
                    .cmp(&backend::parse_size_kb(&self.apps[a].size))
            });
        }
        if self.sort_by == SortBy::DateDesc {
            filtered.sort_by_key(|&i| std::cmp::Reverse(self.apps[i].modified));
        }
        let total_pages = filtered.len().max(1).div_ceil(PAGE_SIZE);
        self.page = self.page.min(total_pages - 1);
        let start = self.page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(filtered.len());

        let mut clicked_idx = None;
        egui::Panel::left("app_list_pane")
            .exact_size((ui.available_width() * 0.42).clamp(260.0, 460.0))
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(12, 12)),
            )
            .show_inside(ui, |ui| {
                if soft_search(ui, &mut self.search).changed() {
                    self.page = 0;
                    ui.ctx().request_repaint();
                }
                                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let by_name = self.sort_by == SortBy::Name;
                        let by_size = self.sort_by == SortBy::SizeDesc;
                        let by_date = self.sort_by == SortBy::DateDesc;
                        let cell = egui::vec2(COL_W, 32.0);
                        let center = egui::Layout::top_down(egui::Align::Center);

                        ui.add_space(16.0); // same right gap as cards
                        let date = ui.allocate_ui_with_layout(cell, center, |ui| {
                            neu_button(ui, "Date", by_date, true, false)
                        });
                        if date.inner.clicked() && !by_date {
                            self.sort_by = SortBy::DateDesc;
                            self.page = 0;
                        }
                        let size = ui.allocate_ui_with_layout(cell, center, |ui| {
                            neu_button(ui, "Size", by_size, true, false)
                        });
                        if size.inner.clicked() && !by_size {
                            self.sort_by = SortBy::SizeDesc;
                            self.page = 0;
                        }
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if neu_button(ui, "Name", by_name, true, false).clicked() && !by_name {
                                self.sort_by = SortBy::Name;
                                self.page = 0;
                            }
                        });
                    });
                });

                ui.add_space(4.0);
                egui::Panel::bottom("pager")
                    .frame(egui::Frame::new().inner_margin(Margin::symmetric(0, 6)))
                    .show_inside(ui, |ui| {
                        ui.horizontal(|ui| {
                            // 56 + 96 + 56 plus two gaps
                            ui.add_space(((ui.available_width() - 224.0) / 2.0).max(0.0));
                            if neu_button(ui, "<", false, self.page > 0, false).clicked() {
                                self.page -= 1;
                            }
                            ui.add_sized(
                                [96.0, 32.0],
                                egui::Label::new(format!("{}/{} ({})", self.page + 1, total_pages, filtered.len())),
                            );
                            if neu_button(ui, ">", false, self.page + 1 < total_pages, false).clicked() {
                                self.page += 1;
                            }
                        });
                    });
                egui::ScrollArea::vertical()
                    .id_salt("apps_scroll")
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .show(ui, |ui| {
                                for &i in &filtered[start..end] {
                                    let app = &mut self.apps[i];
                                    let builder = egui::UiBuilder::new()
                                        .id_salt(i)
                                        .sense(egui::Sense::click());
                                    let card = ui.scope_builder(builder, |ui| {
                                        ui.style_mut().interaction.selectable_labels = false;
                                        show_neu_card(ui, 28, 6, false, 6, 20, |ui| {
                                            ui.spacing_mut().item_spacing.y = 2.0;
                                            ui.spacing_mut().interact_size.y = 16.0;
                                            ui.set_min_width(ui.available_width());
                                            ui.horizontal(|ui| {
                                                // size first, name takes what is left
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(egui::Align::Center),
                                                    |ui| {
                                                        ui.add_space(10.0); // clear of scroll bar
                                                        ui.add_sized(
                                                            [COL_W, 16.0],
                                                            egui::Label::new(
                                                                egui::RichText::new(&app.date_text)
                                                                    .monospace()
                                                                    .size(12.0)
                                                                    .color(TEXT_MUTED),
                                                            ),
                                                        );
                                                        ui.add_sized(
                                                            [COL_W, 16.0],
                                                            egui::Label::new(
                                                                egui::RichText::new(&app.size)
                                                                    .monospace()
                                                                    .size(12.0)
                                                                    .color(TEXT_PRIMARY),
                                                            ),
                                                        );
                                                        ui.with_layout(
                                                            egui::Layout::left_to_right(egui::Align::Center),
                                                            |ui| {
                                                                ui.add(
                                                                    egui::Label::new(
                                                                        egui::RichText::new(&app.name)
                                                                            .size(17.0)
                                                                            .color(TITLE),
                                                                    )
                                                                    .truncate(),
                                                                );
                                                            },
                                                        );
                                                    },
                                                );
                                            });
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    egui::RichText::new(app.source.label())
                                                        .size(14.0)
                                                        .color(SOURCE),
                                                );
                                                ui.label(
                                                    egui::RichText::new(&app.version)
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(TEXT_PRIMARY),
                                                );
                                            });
                                            if !app.desc.is_empty() {
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&app.desc)
                                                                .size(12.0)
                                                                .color(TEXT_PRIMARY),
                                                        )
                                                        .truncate(),
                                                    );
                                                });
                                            }
                                        });
                                    });
                                    if card
                                        .response
                                        .on_hover_cursor(egui::CursorIcon::PointingHand)
                                        .clicked()
                                    {
                                        clicked_idx = Some(i);
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                    });
            });

        if let Some(i) = clicked_idx.filter(|&i| self.active_idx != Some(i)) {
            self.active_idx = Some(i);
            for (n, a) in self.apps.iter_mut().enumerate() {
                a.selected = n == i;
            }
            if let Some(app) = self.apps.get_mut(i) {
                if app.deps.is_empty() && app.source != AppSource::Opt {
                    app.deps = backend::fetch_deps(app);
                }
                self.active_leftovers = backend::find_leftovers(app);
                self.active_date = backend::install_date(app);
                self.active_publisher = backend::publisher(app);
                self.active_perms = backend::permissions(app);
            }
        }
        self.render_detail_pane(ui, busy, &cmd);

        if let Some(pending) = self.confirm.clone() {
            let mut start = false;
            let mut cancel = false;
            egui::Window::new("Confirm uninstall")
                .collapsible(false)
                .resizable(false)
                .show(ui.ctx(), |ui| {
                    ui.label(format!("{} app(s) selected:", pending.names.len()));
                    egui::ScrollArea::vertical()
                        .id_salt("confirm_names")
                        .max_height(120.0)
                        .show(ui, |ui| {
                            for name in &pending.names {
                                ui.label(egui::RichText::new(name).monospace().size(11.0));
                            }
                        });
                    let removed = pending.apt_preview.as_deref().map(backend::apt_removals);
                    let critical: Vec<&String> = removed
                        .iter()
                        .flatten()
                        .filter(|p| backend::is_critical(p))
                        .collect();
                    let blocked = removed.as_ref().is_some_and(|r| r.is_empty()) || !critical.is_empty();
                    if let Some(r) = &removed {
                        ui.label(format!("APT will remove {} package(s)", r.len()));
                    }
                    if !critical.is_empty() {
                        ui.colored_label(DANGER, format!("Blocked, system packages: {critical:?}"));
                    } else if blocked {
                        ui.colored_label(DANGER, "Blocked: APT dry-run failed.");
                    }
                    if let Some(preview) = &pending.apt_preview {
                        ui.add_space(6.0);
                        ui.label("APT dry-run (apt -s):");
                        egui::ScrollArea::vertical()
                            .id_salt("confirm_apt_preview")
                            .max_height(200.0)
                            .show(ui, |ui| {
                                ui.label(egui::RichText::new(preview).monospace().size(11.0));
                            });
                    }
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if neu_button(ui, "Confirm", false, !blocked, true).clicked() {
                            start = true;
                        }
                        if neu_button(ui, "Cancel", false, true, false).clicked() {
                            cancel = true;
                        }
                    });
                });
            if start {
                let (tx, rx) = mpsc::channel();
                thread::spawn(move || {
                    let _ = tx.send(backend::run_uninstall(&pending.user_cmd, &pending.root_cmd));
                });
                self.pkexec_rx = Some(rx);
                self.confirm = None;
                self.status = "Uninstalling...".into();
            } else if cancel {
                self.confirm = None;
            }
        }
    }
}
