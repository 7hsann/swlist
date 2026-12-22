use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

use eframe::egui::{self, Color32, CornerRadius, Margin, Shadow, Stroke, Visuals};

use crate::backend;
use crate::models::{AppEntry, AppSource, UninstallMode};

const PAGE_SIZE: usize = 25;

// Light Neumorphism palette matching Uiverse.io card (#e0e0e0 / #bebebe / #ffffff)
const BG: Color32 = Color32::from_rgb(0xE0, 0xE0, 0xE0);
const WELL: Color32 = Color32::from_rgb(0xD2, 0xD2, 0xD2);
const SHADE: Color32 = Color32::from_rgb(0xBE, 0xBE, 0xBE);
const HIGHLIGHT: Color32 = Color32::from_rgb(0xFF, 0xFF, 0xFF);
const HAIRLINE: Color32 = Color32::from_rgb(0xCC, 0xCC, 0xCC);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(0x1E, 0x24, 0x2E);
const TEXT_SECONDARY: Color32 = Color32::from_rgb(0x4B, 0x55, 0x63);
const TEXT_MUTED: Color32 = Color32::from_rgb(0x6E, 0x6E, 0x6E);
const ACCENT: Color32 = Color32::from_rgb(0x25, 0x63, 0xEB);
const ACCENT_BG: Color32 = Color32::from_rgb(0xD8, 0xE4, 0xFC);
const DANGER: Color32 = Color32::from_rgb(0xB9, 0x1C, 0x1C);

pub fn apply_theme(ctx: &egui::Context) {
    let mut v = Visuals::light();
    v.panel_fill = BG;
    v.window_fill = BG;
    v.extreme_bg_color = WELL;
    v.faint_bg_color = Color32::from_rgb(0xDF, 0xE4, 0xEC);
    v.override_text_color = Some(TEXT_PRIMARY);
    v.selection.bg_fill = ACCENT_BG;
    v.selection.stroke = Stroke::new(1.0_f32, ACCENT);
    v.window_corner_radius = CornerRadius::same(16);
    v.window_stroke = Stroke::new(1.0_f32, HIGHLIGHT);

    let r = CornerRadius::same(10);
    v.widgets.noninteractive.bg_fill = BG;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    v.widgets.noninteractive.corner_radius = r;

    v.widgets.inactive.bg_fill = BG;
    v.widgets.inactive.weak_bg_fill = BG;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, HIGHLIGHT);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = r;

    v.widgets.hovered.bg_fill = Color32::from_rgb(0xEC, 0xF0, 0xF5);
    v.widgets.hovered.weak_bg_fill = Color32::from_rgb(0xEC, 0xF0, 0xF5);
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    v.widgets.hovered.corner_radius = r;

    v.widgets.active.bg_fill = WELL;
    v.widgets.active.weak_bg_fill = WELL;
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, ACCENT);
    v.widgets.active.corner_radius = r;

    ctx.set_visuals(v);
    let mut style = (*ctx.global_style()).clone();
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(10.0, 6.0);
    style.spacing.interact_size.y = 32.0;
    ctx.set_global_style(style);
}

fn show_neu_card<R>(
    ui: &mut egui::Ui,
    radius: u8,
    padding: i8,
    selected: bool,
    shadow_offset: i8,
    shadow_blur: u8,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> egui::InnerResponse<R> {
    let dark_idx = ui.painter().add(egui::Shape::Noop);
    let light_idx = ui.painter().add(egui::Shape::Noop);
    let face_idx = ui.painter().add(egui::Shape::Noop);
    let cr = CornerRadius::same(radius);
    let inner = egui::Frame::new()
        .corner_radius(cr)
        .inner_margin(Margin::same(padding))
        .show(ui, add_contents);

    let rect = inner.response.rect;
    for (idx, o, color) in [
        (dark_idx, shadow_offset, SHADE),
        (light_idx, -shadow_offset, HIGHLIGHT),
    ] {
        let shadow = Shadow {
            offset: [o, o],
            blur: shadow_blur,
            spread: 0,
            color,
        };
        ui.painter().set(idx, shadow.as_shape(rect, cr));
    }
    let id = inner.response.id.with("pressed");
    let t = ui.ctx().animate_bool_with_time(id, selected, 0.5);
    ui.painter()
        .set(face_idx, inset_shape(rect, cr, BG, 5.0, 16.0, t));
    inner
}

const SOFT_BG: Color32 = Color32::from_rgb(0xE8, 0xE8, 0xE8);
const SOFT_SHADE: Color32 = Color32::from_rgb(0xC5, 0xC5, 0xC5);

fn soft_shadow(
    ui: &egui::Ui,
    rect: egui::Rect,
    cr: CornerRadius,
    offset: i8,
    blur: u8,
    strength: f32,
) {
    for (o, color) in [(offset, SOFT_SHADE), (-offset, HIGHLIGHT)] {
        let color = color.gamma_multiply(strength);
        let shadow = Shadow {
            offset: [o, o],
            blur,
            spread: 0,
            color,
        };
        ui.painter().add(shadow.as_shape(rect, cr));
    }
}

// egui has no CSS `inset` shadow: build the face as a mesh, shaded per vertex.
fn inset_shape(
    rect: egui::Rect,
    cr: CornerRadius,
    base: Color32,
    offset: f32,
    blur: f32,
    strength: f32,
) -> egui::Shape {
    use std::f32::consts::FRAC_PI_2;
    const RINGS: u32 = 8;
    const STEPS: u32 = 8;

    let radius = f32::from(cr.nw);
    let shade = |p: egui::Pos2| {
        // Distance outside the rounded rect after moving it by `shift`.
        let cover = |shift: f32| {
            let q = (p - rect.center() - egui::Vec2::splat(shift)).abs() - rect.size() / 2.0
                + egui::Vec2::splat(radius);
            let dist = q.max(egui::Vec2::ZERO).length() + q.x.max(q.y).min(0.0) - radius;
            (0.5 + dist / blur).clamp(0.0, 1.0) * strength
        };
        base.lerp_to_gamma(HIGHLIGHT, cover(-offset))
            .lerp_to_gamma(SOFT_SHADE, cover(offset))
    };

    let depth = (offset + blur / 2.0).min(rect.height() / 2.0);
    let mut mesh = egui::Mesh::default();
    let mut n = 0;
    for ring in 0..=RINGS {
        let d = depth * ring as f32 / RINGS as f32;
        let r = (radius - d).max(0.0);
        let core = rect.shrink(d + r);
        let corners = [
            core.right_bottom(),
            core.left_bottom(),
            core.left_top(),
            core.right_top(),
        ];
        let mut points = Vec::new();
        for (i, &c) in corners.iter().enumerate() {
            let at = |s: u32| {
                let a = FRAC_PI_2 * (i as f32 + s as f32 / STEPS as f32);
                c + r * egui::vec2(a.cos(), a.sin())
            };
            points.extend((0..=STEPS).map(at));
            let end = at(STEPS);
            let next = corners[(i + 1) % 4] + (end - c);
            points.extend((1..STEPS).map(|s| end.lerp(next, s as f32 / STEPS as f32)));
        }
        n = points.len() as u32;
        for p in points {
            mesh.colored_vertex(p, shade(p));
        }
        if ring > 0 {
            for i in 0..n {
                let j = (i + 1) % n;
                let (out, inn) = ((ring - 1) * n, ring * n);
                mesh.add_triangle(out + i, out + j, inn + i);
                mesh.add_triangle(out + j, inn + j, inn + i);
            }
        }
    }
    mesh.colored_vertex(rect.center(), shade(rect.center()));
    for i in 0..n {
        mesh.add_triangle(RINGS * n + i, RINGS * n + (i + 1) % n, (RINGS + 1) * n);
    }

    // The thin outline smooths the mesh edge.
    egui::Shape::Vec(vec![
        egui::Shape::mesh(mesh),
        egui::Shape::rect_stroke(
            rect,
            cr,
            Stroke::new(1.0_f32, base),
            egui::StrokeKind::Middle,
        ),
    ])
}

fn neu_button(
    ui: &mut egui::Ui,
    label: &str,
    active: bool,
    enabled: bool,
    danger: bool,
) -> egui::Response {
    let font = egui::FontId::proportional(13.0);
    let text_width = ui
        .painter()
        .layout_no_wrap(label.to_owned(), font.clone(), TEXT_PRIMARY)
        .size()
        .x;
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let size = egui::vec2((text_width + 32.0).max(56.0), 32.0);
    let (rect, resp) = ui.allocate_exact_size(size, sense);

    let pressed = enabled && resp.is_pointer_button_down_on();
    let t = ui
        .ctx()
        .animate_bool_with_time(resp.id, pressed || active, 0.3);
    let cr = CornerRadius::same(8);

    let raised = (1.0 - t) * if enabled { 1.0 } else { 0.4 };
    soft_shadow(ui, rect, cr, 4, 10, raised);
    ui.painter()
        .add(inset_shape(rect, cr, SOFT_BG, 4.0, 12.0, t));

    let text_color = if !enabled {
        TEXT_MUTED
    } else if danger {
        DANGER
    } else if pressed {
        Color32::from_rgb(0x66, 0x66, 0x66)
    } else if active {
        ACCENT
    } else {
        Color32::from_rgb(0x09, 0x09, 0x09)
    };
    ui.painter().text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        label,
        font,
        text_color,
    );

    if enabled && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

fn soft_search(ui: &mut egui::Ui, text: &mut String) -> egui::Response {
    let id = egui::Id::new("search_input");
    let (rect, area) = ui.allocate_exact_size(egui::vec2(240.0, 40.0), egui::Sense::click());
    if area.clicked() {
        ui.memory_mut(|m| m.request_focus(id));
    }

    let focused = ui.memory(|m| m.has_focus(id));
    let t = ui
        .ctx()
        .animate_bool_with_time(id.with("focus"), focused, 0.5);
    let cr = CornerRadius::same(10);
    soft_shadow(ui, rect, cr, 5, 17, 1.0 - t);
    ui.painter()
        .add(inset_shape(rect, cr, SOFT_BG, 5.0, 17.0, t));

    ui.put(
        rect.shrink(10.0),
        egui::TextEdit::singleline(text)
            .id(id)
            .frame(egui::Frame::NONE)
            .font(egui::TextStyle::Monospace)
            .desired_width(f32::INFINITY)
            .vertical_align(egui::Align::Center)
            .hint_text("Search applications"),
    )
}

fn soft_radio(ui: &mut egui::Ui, checked: &mut bool) {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(24.0, 24.0), egui::Sense::click());
    if resp.clicked() {
        *checked = !*checked;
    }
    let t = ui.ctx().animate_bool_with_time(resp.id, *checked, 0.5);
    let cr = CornerRadius::same(12);

    for (o, color) in [
        (-5, Color32::from_rgba_unmultiplied(255, 255, 255, 128)),
        (5, Color32::from_rgba_unmultiplied(0, 0, 70, 31)),
    ] {
        let shadow = Shadow {
            offset: [o, o],
            blur: 7,
            spread: 0,
            color,
        };
        ui.painter().add(shadow.as_shape(rect, cr));
    }
    ui.painter()
        .rect_filled(rect, cr, Color32::from_rgb(0xEC, 0xEC, 0xEC));
    ui.painter().add(inset_shape(
        rect.shrink(4.0),
        CornerRadius::same(8),
        SOFT_BG,
        3.0,
        7.0,
        t,
    ));

    let grey = Color32::from_rgb(0x7A, 0x7A, 0x7A);
    let green = Color32::from_rgb(0x15, 0xE3, 0x8A);
    let c = rect.center();
    ui.painter().add(egui::Shape::line(
        vec![
            c + egui::vec2(-3.5, 0.0),
            c + egui::vec2(-1.0, 2.5),
            c + egui::vec2(4.0, -3.0),
        ],
        Stroke::new(2.0_f32, grey.lerp_to_gamma(green, t)),
    ));

    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

fn neu_well() -> egui::Frame {
    egui::Frame::new()
        .fill(WELL)
        .corner_radius(CornerRadius::same(10))
        .inner_margin(Margin::symmetric(10, 6))
        .stroke(Stroke::new(1.0_f32, HAIRLINE))
}

fn bar_frame(bottom: bool) -> egui::Frame {
    egui::Frame::new()
        .fill(BG)
        .inner_margin(Margin::symmetric(16, 12))
        .stroke(Stroke::new(
            1.0_f32,
            if bottom { HIGHLIGHT } else { HAIRLINE },
        ))
}

fn source_dot(source: AppSource) -> Color32 {
    match source {
        AppSource::Apt => Color32::from_rgb(0x25, 0x63, 0xEB),
        AppSource::Flatpak => Color32::from_rgb(0x0D, 0x94, 0x88),
        AppSource::Opt => Color32::from_rgb(0xB4, 0x53, 0x09),
    }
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
    fade: f32,
    active_leftovers: Vec<String>,
    mode: UninstallMode,
    status: String,
    confirm: Option<PendingUninstall>,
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
            fade: 1.0,
            active_leftovers: Vec::new(),
            mode: UninstallMode::Remove,
            status: String::new(),
            confirm: None,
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
                            egui::RichText::new(format!("{} installed apps", self.apps.len()))
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if neu_button(ui, "Update", checking_update, !checking_update, false)
                            .clicked()
                        {
                            let (tx, rx) = mpsc::channel();
                            thread::spawn(move || {
                                let _ = tx.send(backend::check_update());
                            });
                            self.update_rx = Some(rx);
                            self.status = "Checking GitHub releases...".into();
                        }
                        if neu_button(ui, "Refresh", false, !busy, false).clicked() {
                            self.refresh();
                            self.status = "List refreshed".into();
                        }
                        if soft_search(ui, &mut self.search).changed() {
                            self.page = 0;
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
            .exact_size(196.0)
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(12, 12)),
            )
            .show_inside(ui, |ui| {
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
                        if neu_button(ui, label, selected, true, false).clicked() && !selected {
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
                        if neu_button(ui, label, selected, true, false).clicked() && !selected {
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
    }

    fn render_bottom_bar(&mut self, ui: &mut egui::Ui, busy: bool, cmd: &str) {
        let has_cmd = !cmd.is_empty();
        egui::Panel::bottom("action_bar")
            .frame(bar_frame(true))
            .show_inside(ui, |ui| {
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
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let selected_count = self.apps.iter().filter(|a| a.selected).count();
                        let clear_label = if selected_count > 0 {
                            format!("Clear ({selected_count})")
                        } else {
                            "Clear".into()
                        };
                        if neu_button(ui, &clear_label, false, has_cmd && !busy, false).clicked() {
                            for app in &mut self.apps {
                                app.selected = false;
                            }
                            self.status = "Selection cleared".into();
                        }
                    });
                });

                neu_well().show(ui, |ui| {
                    let mut preview = cmd;
                    ui.add(
                        egui::TextEdit::singleline(&mut preview)
                            .desired_width(f32::INFINITY)
                            .frame(egui::Frame::NONE)
                            .font(egui::TextStyle::Monospace)
                            .hint_text("Select apps to build command"),
                    );
                });

                ui.horizontal(|ui| {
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
            });
    }

    fn render_detail_pane(&mut self, ui: &mut egui::Ui) {
        let mut copy_cleanup = false;

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(Margin::same(24)))
            .show_inside(ui, |ui| {
                let Some(idx) = self.active_idx else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            egui::RichText::new("Select an app to inspect details")
                                .size(13.0)
                                .color(TEXT_MUTED),
                        );
                    });
                    return;
                };
                let Some(app) = self.apps.get_mut(idx) else {
                    self.active_idx = None;
                    return;
                };

                // Capped step: a slow frame must not skip the whole animation.
                let dt = ui.input(|i| i.stable_dt).min(1.0 / 30.0);
                self.fade = (self.fade + dt / 0.35).min(1.0);
                if self.fade < 1.0 {
                    ui.ctx().request_repaint();
                }
                let t = egui::emath::easing::cubic_out(self.fade);
                ui.multiply_opacity(t);
                ui.add_space((1.0 - t) * 24.0);
                egui::ScrollArea::vertical()
                    .id_salt("detail_scroll")
                    .show(ui, |ui| {
                        // Uses Uiverse.io card radius (50px) and dual shadow (#bebebe / #ffffff)
                        show_neu_card(ui, 50, 28, false, 14, 32, |ui| {
                            ui.set_min_width(ui.available_width());
                            ui.horizontal(|ui| {
                                soft_radio(ui, &mut app.selected);
                                ui.label(
                                    egui::RichText::new(&app.name)
                                        .size(22.0)
                                        .color(TEXT_PRIMARY)
                                        .strong(),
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
                                            .color(source_dot(app.source)),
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
                                });

                            if !app.desc.is_empty() {
                                ui.add_space(12.0);
                                ui.separator();
                                ui.add_space(8.0);
                                ui.label(
                                    egui::RichText::new("Description")
                                        .size(13.0)
                                        .color(TEXT_PRIMARY)
                                        .strong(),
                                );
                                ui.label(
                                    egui::RichText::new(&app.desc)
                                        .size(13.0)
                                        .color(TEXT_SECONDARY),
                                );
                            }

                            ui.add_space(12.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                egui::RichText::new("Dependencies")
                                    .size(13.0)
                                    .color(TEXT_PRIMARY)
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
                                    .color(TEXT_PRIMARY)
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
        if busy && ui.input(|i| i.viewport().close_requested()) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.status = "Uninstall still running. Wait until it finishes.".into();
        }
        let checking_update = self.update_rx.is_some();
        let cmd = self.selected_cmd();

        self.render_top_bar(ui, busy, checking_update);
        self.render_bottom_bar(ui, busy, &cmd);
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

        let total_pages = filtered.len().max(1).div_ceil(PAGE_SIZE);
        self.page = self.page.min(total_pages - 1);
        let start = self.page * PAGE_SIZE;
        let end = (start + PAGE_SIZE).min(filtered.len());

        let mut clicked_idx = None;
        egui::Panel::left("app_list_pane")
            .exact_size(390.0)
            .frame(
                egui::Frame::new()
                    .fill(BG)
                    .inner_margin(Margin::symmetric(12, 12)),
            )
            .show_inside(ui, |ui| {
                ui.horizontal(|ui| {
                    if neu_button(ui, "<", false, self.page > 0, false).clicked() {
                        self.page -= 1;
                    }
                    ui.label(
                        egui::RichText::new(format!(
                            "{}/{} ({})",
                            self.page + 1,
                            total_pages,
                            filtered.len()
                        ))
                        .monospace()
                        .size(12.0)
                        .color(TEXT_MUTED),
                    );
                    if neu_button(ui, ">", false, self.page + 1 < total_pages, false).clicked() {
                        self.page += 1;
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let by_size = self.sort_by == SortBy::SizeDesc;
                        if neu_button(ui, "Size", by_size, true, false).clicked() && !by_size {
                            self.sort_by = SortBy::SizeDesc;
                            self.page = 0;
                        }
                        if neu_button(ui, "Name", !by_size, true, false).clicked() && by_size {
                            self.sort_by = SortBy::Name;
                            self.page = 0;
                        }
                    });
                });

                ui.add_space(4.0);
                egui::ScrollArea::vertical()
                    .id_salt("apps_scroll")
                    .show(ui, |ui| {
                        egui::Frame::new()
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                for &i in &filtered[start..end] {
                                    let app = &mut self.apps[i];
                                    let builder = egui::UiBuilder::new()
                                        .id_salt(i)
                                        .sense(egui::Sense::click());
                                    let card = ui.scope_builder(builder, |ui| {
                                        ui.style_mut().interaction.selectable_labels = false;
                                        show_neu_card(ui, 28, 16, app.selected, 6, 20, |ui| {
                                            ui.horizontal(|ui| {
                                                soft_radio(ui, &mut app.selected);
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(&app.name)
                                                            .size(14.0)
                                                            .color(TEXT_PRIMARY),
                                                    )
                                                    .truncate(),
                                                );
                                                ui.with_layout(
                                                    egui::Layout::right_to_left(
                                                        egui::Align::Center,
                                                    ),
                                                    |ui| {
                                                        ui.label(
                                                            egui::RichText::new(&app.size)
                                                                .monospace()
                                                                .size(12.0)
                                                                .color(TEXT_SECONDARY),
                                                        );
                                                    },
                                                );
                                            });
                                            ui.horizontal(|ui| {
                                                ui.add_space(28.0);
                                                ui.label(
                                                    egui::RichText::new(app.source.label())
                                                        .size(11.0)
                                                        .color(source_dot(app.source)),
                                                );
                                                ui.label(
                                                    egui::RichText::new(&app.version)
                                                        .monospace()
                                                        .size(11.0)
                                                        .color(TEXT_MUTED),
                                                );
                                            });
                                            if !app.desc.is_empty() {
                                                ui.horizontal(|ui| {
                                                    ui.add_space(28.0);
                                                    ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(&app.desc)
                                                                .size(12.0)
                                                                .color(TEXT_SECONDARY),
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
                                    ui.add_space(16.0);
                                }
                            });
                    });
            });

        if let Some(i) = clicked_idx.filter(|&i| self.active_idx != Some(i)) {
            self.fade = 0.0;
            self.active_idx = Some(i);
            if let Some(app) = self.apps.get_mut(i) {
                if app.deps.is_empty() && app.source != AppSource::Opt {
                    app.deps = backend::fetch_deps(app);
                }
                self.active_leftovers = backend::find_leftovers(app);
            }
        }
        self.render_detail_pane(ui);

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
                        if neu_button(ui, "Confirm", false, true, true).clicked() {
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
