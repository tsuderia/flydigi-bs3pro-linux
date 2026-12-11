//! egui desktop interface.

use crate::config::Config;
use crate::i18n::{Lang, Tr};
use crate::protocol::{Gear, LightMode, LightSpeed, Rgb, WorkMode, RPM_MAX, RPM_MIN};
use crate::thermal::{
    default_curve, interpolate_curve, validate_curve, CurvePoint, TempSource, CURVE_MAX_POINTS,
    CURVE_MIN_POINTS, CURVE_TEMP_RANGE,
};
use crate::worker::{self, Command, Conn, Handle, Outcome, Shared, HISTORY_SECS};
use eframe::egui::{
    self, Align2, Color32, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Vec2,
};
use std::time::{Duration, Instant};

const ACCENT: Color32 = Color32::from_rgb(0x4f, 0x8c, 0xff);
const RPM_COLOR: Color32 = Color32::from_rgb(0x4c, 0xc9, 0xf0);
const TEMP_COLOR: Color32 = Color32::from_rgb(0xff, 0x9f, 0x1c);
const OK_COLOR: Color32 = Color32::from_rgb(0x2e, 0xcf, 0x73);
const ERR_COLOR: Color32 = Color32::from_rgb(0xff, 0x4d, 0x6d);
const WARN_COLOR: Color32 = Color32::from_rgb(0xff, 0xd1, 0x66);

const PALETTES: [[&str; 6]; 5] = [
    ["#ff3158", "#ff9f1c", "#ffe66d", "#2ecf73", "#28a7ff", "#9b5de5"],
    ["#d9f6ff", "#9be7ff", "#4cc9f0", "#4895ef", "#4361ee", "#3f37c9"],
    ["#ff4d6d", "#ff758f", "#ff8fa3", "#ffb3c1", "#fcbf49", "#f77f00"],
    ["#d8f3dc", "#95d5b2", "#52b788", "#2d6a4f", "#1b4332", "#74c69d"],
    ["#ff5dba", "#f15bb5", "#d65db1", "#9b5de5", "#7b2cbf", "#c77dff"],
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tab {
    Overview,
    Fan,
    Light,
    Settings,
}

pub fn run(cfg: Config) -> eframe::Result<()> {
    let tr = cfg.lang().tr();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(tr.app_title)
            .with_app_id("bs3pro")
            .with_inner_size([1000.0, 720.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };
    eframe::run_native("bs3pro", options, Box::new(|cc| Ok(Box::new(App::new(cc, cfg)))))
}

struct Toast {
    text: String,
    ok: bool,
    at: Instant,
}

struct App {
    cfg: Config,
    worker: Handle,
    tab: Tab,
    rpm_input: u16,
    curve_edit: Vec<CurvePoint>,
    address_edit: String,
    toast: Option<Toast>,
    seen_outcome: u64,
    lang_applied: Option<Lang>,
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>, cfg: Config) -> Self {
        let ctx = cc.egui_ctx.clone();
        let worker = worker::spawn(cfg.address.clone(), cfg.auto.clone(), cfg.poll_interval, move || {
            ctx.request_repaint()
        });
        cc.egui_ctx.style_mut(|s| {
            s.spacing.item_spacing = Vec2::new(8.0, 8.0);
            s.spacing.button_padding = Vec2::new(10.0, 5.0);
        });
        Self {
            rpm_input: 2400,
            curve_edit: cfg.auto.curve.clone(),
            address_edit: cfg.address.clone(),
            cfg,
            worker,
            tab: match std::env::var("BS3PRO_TAB").as_deref() {
                Ok("fan") => Tab::Fan,
                Ok("light") => Tab::Light,
                Ok("settings") => Tab::Settings,
                _ => Tab::Overview,
            },
            toast: None,
            seen_outcome: 0,
            lang_applied: None,
        }
    }

    fn tr(&self) -> &'static Tr {
        self.cfg.lang().tr()
    }

    fn save(&mut self) {
        if let Err(e) = self.cfg.save() {
            self.toast(format!("{}: {e}", self.tr().failed), false);
        }
    }

    fn toast(&mut self, text: impl Into<String>, ok: bool) {
        self.toast = Some(Toast { text: text.into(), ok, at: Instant::now() });
    }

    fn manual_fan(&mut self, cmd: Command) {
        if self.cfg.auto.enabled {
            self.cfg.auto.enabled = false;
            self.save();
        }
        self.worker.send(cmd);
    }

    fn push_auto(&mut self) {
        self.worker.send(Command::SetAuto(self.cfg.auto.clone()));
        self.save();
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let tr = self.tr();
        if self.lang_applied != Some(self.cfg.lang()) {
            self.lang_applied = Some(self.cfg.lang());
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(tr.app_title.into()));
        }

        let snap = self.worker.snapshot();
        if let Some((seq, outcome)) = &snap.last_outcome {
            if *seq != self.seen_outcome {
                self.seen_outcome = *seq;
                match outcome {
                    Outcome::Ok => self.toast(tr.done, true),
                    Outcome::Err(e) => self.toast(format!("{}: {}", tr.failed, e.message(tr)), false),
                }
            }
        }
        if self.toast.as_ref().is_some_and(|t| t.at.elapsed() > Duration::from_secs(5)) {
            self.toast = None;
        }

        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("FlyDigi BS3 Pro").size(18.0).strong());
                ui.separator();
                conn_chip(ui, tr, &snap);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr.reconnect).clicked() {
                        self.worker.send(Command::Reconnect);
                    }
                    if snap.busy {
                        ui.spinner();
                        ui.label(tr.busy);
                    }
                });
            });
            ui.add_space(2.0);
        });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(t) = &self.toast {
                    let c = if t.ok { OK_COLOR } else { ERR_COLOR };
                    ui.colored_label(c, &t.text);
                } else {
                    let mut parts = Vec::new();
                    if let Some(r) = &snap.temps.cpu {
                        parts.push(format!("{} {:.0} °C", tr.cpu, r.celsius));
                    }
                    if let Some(r) = &snap.temps.gpu {
                        parts.push(format!("{} {:.0} °C", tr.gpu, r.celsius));
                    }
                    if self.cfg.auto.enabled {
                        parts.push(tr.mode_auto_curve.to_string());
                    }
                    ui.weak(parts.join("  ·  "));
                }
            });
        });

        egui::SidePanel::left("nav").resizable(false).exact_width(160.0).show(ctx, |ui| {
            ui.add_space(8.0);
            for (tab, label) in [
                (Tab::Overview, tr.tab_overview),
                (Tab::Fan, tr.tab_fan),
                (Tab::Light, tr.tab_light),
                (Tab::Settings, tr.tab_settings),
            ] {
                let text = RichText::new(label).size(15.0);
                let r = ui.add_sized([ui.available_width(), 34.0], egui::SelectableLabel::new(self.tab == tab, text));
                if r.clicked() {
                    self.tab = tab;
                }
            }
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| match self.tab {
                Tab::Overview => self.overview(ui, &snap),
                Tab::Fan => self.fan(ui, &snap),
                Tab::Light => self.light(ui),
                Tab::Settings => self.settings(ui),
            });
        });

        ctx.request_repaint_after(Duration::from_secs(1));
    }
}

fn conn_chip(ui: &mut egui::Ui, tr: &Tr, snap: &Shared) {
    let (color, text, hover) = match &snap.conn {
        Conn::Searching => (WARN_COLOR, tr.conn_searching.to_string(), None),
        Conn::Connected(a) => (OK_COLOR, format!("{} · {a}", tr.conn_connected), None),
        Conn::Failed(e) => (ERR_COLOR, tr.conn_disconnected.to_string(), Some(e.message(tr))),
    };
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
    ui.painter().circle_filled(rect.center(), 5.0, color);
    let r = ui.label(text);
    if let Some(h) = hover {
        r.on_hover_text(&h);
        ui.colored_label(ERR_COLOR, shorten(&h, 90));
    }
}

fn shorten(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n).collect::<String>() + "…"
    }
}

fn card<R>(ui: &mut egui::Ui, title: &str, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    egui::Frame::group(ui.style())
        .inner_margin(12.0)
        .corner_radius(8.0)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            if !title.is_empty() {
                ui.label(RichText::new(title).size(15.0).strong());
                ui.add_space(4.0);
            }
            add(ui)
        })
        .inner
}

struct StatItem {
    label: String,
    value: String,
    color: Color32,
    sub: String,
}

/// Stat cards laid out in an even grid that fits the available width.
fn stat_grid(ui: &mut egui::Ui, items: Vec<StatItem>) {
    let gap = ui.spacing().item_spacing.x;
    let avail = ui.available_width();
    let cols = (((avail + gap) / (190.0 + gap)).floor() as usize).clamp(1, items.len().max(1));
    let w = (avail - gap * (cols - 1) as f32) / cols as f32;
    for row in items.chunks(cols) {
        ui.with_layout(egui::Layout::left_to_right(egui::Align::Min), |ui| {
            for it in row {
                ui.allocate_ui_with_layout(Vec2::new(w, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                    egui::Frame::group(ui.style()).inner_margin(10.0).corner_radius(8.0).show(ui, |ui| {
                        ui.set_width(w - 22.0);
                        ui.add(egui::Label::new(RichText::new(&it.label).weak()).truncate());
                        let size = if it.value.chars().count() > 11 { 18.0 } else { 24.0 };
                        ui.add(egui::Label::new(RichText::new(&it.value).size(size).strong().color(it.color)).truncate())
                            .on_hover_text(&it.value);
                        ui.add(egui::Label::new(RichText::new(&it.sub).weak()).truncate())
                            .on_hover_text(&it.sub);
                    });
                });
            }
        });
    }
}

impl App {
    // ───────────────────────────── overview ─────────────────────────────
    fn overview(&mut self, ui: &mut egui::Ui, snap: &Shared) {
        let tr = self.tr();
        let dash = "—".to_string();
        let st = snap.status.as_ref();
        let mode = if self.cfg.auto.enabled {
            tr.mode_auto_curve.to_string()
        } else {
            st.map(|s| match s.mode {
                WorkMode::Fixed => tr.gear(s.selected).to_string(),
                WorkMode::Realtime => tr.mode_realtime.to_string(),
            })
            .unwrap_or(dash.clone())
        };
        let mut items = vec![
            StatItem {
                label: tr.current_rpm.into(),
                value: st.map(|s| format!("{} {}", s.current_rpm, tr.rpm)).unwrap_or(dash.clone()),
                color: RPM_COLOR,
                sub: st.map(|s| format!("{}: {} {}", tr.target_rpm, s.target_rpm, tr.rpm)).unwrap_or_default(),
            },
            StatItem {
                label: tr.mode.into(),
                value: mode,
                color: ACCENT,
                sub: st.map(|s| format!("{}: {}", tr.max_gear, tr.gear(s.maximum))).unwrap_or_default(),
            },
        ];
        for (label, reading) in [(tr.cpu, &snap.temps.cpu), (tr.gpu, &snap.temps.gpu)] {
            items.push(match reading {
                Some(r) => StatItem {
                    label: label.into(),
                    value: format!("{:.0} °C", r.celsius),
                    color: temp_color(r.celsius),
                    sub: r.sensor.clone(),
                },
                None => StatItem {
                    label: label.into(),
                    value: dash.clone(),
                    color: ui.visuals().weak_text_color(),
                    sub: tr.no_sensor.into(),
                },
            });
        }
        stat_grid(ui, items);

        ui.add_space(6.0);
        card(ui, tr.history, |ui| {
            ui.horizontal(|ui| {
                ui.colored_label(RPM_COLOR, format!("— {}", tr.rpm));
                ui.colored_label(TEMP_COLOR, format!("— {} ({})", tr.temperature, tr.temp_source(self.cfg.auto.source)));
                ui.weak(tr.history_hint);
            });
            history_chart(ui, snap);
        });

        ui.add_space(6.0);
        card(ui, tr.fixed_gears, |ui| {
            self.gear_buttons(ui, snap);
        });
    }

    fn gear_buttons(&mut self, ui: &mut egui::Ui, snap: &Shared) {
        let tr = self.tr();
        let current = snap
            .status
            .as_ref()
            .filter(|s| s.mode == WorkMode::Fixed && !self.cfg.auto.enabled)
            .and_then(|s| s.selected);
        ui.horizontal_wrapped(|ui| {
            for g in Gear::ALL {
                let selected = current == Some(g);
                let text = RichText::new(tr.gear(Some(g))).size(15.0);
                let btn = egui::Button::new(text).selected(selected).min_size(Vec2::new(150.0, 40.0));
                if ui.add_enabled(!snap.busy, btn).clicked() {
                    self.manual_fan(Command::SetGear(g));
                }
            }
        });
        if let Some(max) = snap.status.as_ref().and_then(|s| s.maximum) {
            ui.weak(format!("{}: {}", tr.max_gear, tr.gear(Some(max)))).on_hover_text(tr.max_gear_hint);
        }
    }

    // ───────────────────────────── fan ─────────────────────────────
    fn fan(&mut self, ui: &mut egui::Ui, snap: &Shared) {
        let tr = self.tr();
        card(ui, tr.fixed_gears, |ui| self.gear_buttons(ui, snap));
        ui.add_space(6.0);

        card(ui, tr.realtime_rpm, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().slider_width = (ui.available_width() - 200.0).max(200.0);
                ui.add(
                    egui::Slider::new(&mut self.rpm_input, RPM_MIN..=RPM_MAX)
                        .step_by(50.0)
                        .suffix(format!(" {}", tr.rpm)),
                );
                if ui.add_enabled(!snap.busy, egui::Button::new(tr.apply)).clicked() {
                    self.manual_fan(Command::SetRpm(self.rpm_input));
                }
            });
            ui.weak(tr.manual_disables_auto);
        });
        ui.add_space(6.0);

        card(ui, tr.auto_curve, |ui| {
            ui.horizontal(|ui| {
                let mut enabled = self.cfg.auto.enabled;
                if ui.checkbox(&mut enabled, RichText::new(tr.auto_enabled).strong()).changed() {
                    self.cfg.auto.enabled = enabled;
                    self.push_auto();
                }
                ui.separator();
                ui.label(tr.temp_source);
                let mut src = self.cfg.auto.source;
                egui::ComboBox::from_id_salt("tsrc")
                    .selected_text(tr.temp_source(src))
                    .show_ui(ui, |ui| {
                        for s in TempSource::ALL {
                            ui.selectable_value(&mut src, s, tr.temp_source(s));
                        }
                    });
                if src != self.cfg.auto.source {
                    self.cfg.auto.source = src;
                    self.push_auto();
                }
            });

            let live_temp = snap.smoothed.or_else(|| snap.temps.pick(self.cfg.auto.source).map(|r| r.celsius));
            curve_editor(ui, &mut self.curve_edit, live_temp, snap.status.as_ref().map(|s| s.current_rpm));

            // Point table
            ui.horizontal_wrapped(|ui| {
                let n = self.curve_edit.len();
                let mut remove = None;
                for i in 0..n {
                    egui::Frame::group(ui.style()).inner_margin(6.0).show(ui, |ui| {
                        ui.vertical(|ui| {
                            let lo = if i > 0 { self.curve_edit[i - 1][0] + 1 } else { CURVE_TEMP_RANGE.0 };
                            let hi = if i + 1 < n { self.curve_edit[i + 1][0] - 1 } else { CURVE_TEMP_RANGE.1 };
                            let p = &mut self.curve_edit[i];
                            ui.add(egui::DragValue::new(&mut p[0]).range(lo..=hi).suffix(" °C"));
                            ui.add(egui::DragValue::new(&mut p[1]).range(1000..=4000).speed(10).suffix(" rpm"));
                            if n > CURVE_MIN_POINTS && ui.small_button("×").on_hover_text(tr.remove_point).clicked() {
                                remove = Some(i);
                            }
                        });
                    });
                }
                if let Some(i) = remove {
                    self.curve_edit.remove(i);
                }
            });

            ui.horizontal(|ui| {
                if ui
                    .add_enabled(self.curve_edit.len() < CURVE_MAX_POINTS, egui::Button::new(tr.add_point))
                    .clicked()
                {
                    add_point_in_largest_gap(&mut self.curve_edit);
                }
                if ui.button(tr.reset_default).clicked() {
                    self.curve_edit = default_curve();
                }
                let dirty = self.curve_edit != self.cfg.auto.curve;
                if ui.add_enabled(dirty, egui::Button::new(tr.revert)).clicked() {
                    self.curve_edit = self.cfg.auto.curve.clone();
                }
                match validate_curve(&self.curve_edit) {
                    Ok(()) => {
                        let save = egui::Button::new(RichText::new(tr.save_curve).strong()).fill(if dirty {
                            ACCENT.gamma_multiply(0.6)
                        } else {
                            Color32::TRANSPARENT
                        });
                        if ui.add_enabled(dirty, save).clicked() {
                            self.cfg.auto.curve = self.curve_edit.clone();
                            self.push_auto();
                            self.toast(tr.saved, true);
                        }
                        if dirty {
                            ui.colored_label(WARN_COLOR, tr.unsaved);
                        }
                    }
                    Err(e) => {
                        ui.colored_label(ERR_COLOR, tr.curve_error(e));
                    }
                }
            });

            ui.separator();
            egui::Grid::new("autoinfo").num_columns(2).show(ui, |ui| {
                ui.label(tr.temperature);
                let t = snap.temps.pick(self.cfg.auto.source);
                ui.label(match (t, snap.smoothed) {
                    (Some(r), Some(s)) => format!("{:.1} °C ({} {:.1} °C) · {}", r.celsius, tr.smoothed, s, r.sensor),
                    (Some(r), None) => format!("{:.1} °C · {}", r.celsius, r.sensor),
                    _ => tr.no_sensor.into(),
                });
                ui.end_row();
                ui.label(tr.calculated);
                ui.label(snap.calculated_rpm.map(|r| format!("{r} {}", tr.rpm)).unwrap_or("—".into()));
                ui.end_row();
                ui.label(tr.last_applied);
                ui.label(snap.last_applied_rpm.map(|r| format!("{r} {}", tr.rpm)).unwrap_or("—".into()));
                ui.end_row();
            });
            if let Some(e) = &snap.auto_error {
                ui.colored_label(ERR_COLOR, e.message(tr));
            }
            ui.weak(tr.curve_hint);
            ui.weak(tr.panic_hint);
        });
    }

    // ───────────────────────────── light ─────────────────────────────
    fn light(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr();
        let busy = self.worker.snapshot().busy;
        card(ui, tr.lighting, |ui| {
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, egui::Button::new(tr.rgb_on)).clicked() {
                    self.worker.send(Command::RgbPower(true));
                }
                if ui.add_enabled(!busy, egui::Button::new(tr.rgb_off)).clicked() {
                    self.worker.send(Command::RgbPower(false));
                }
            });
            ui.separator();

            ui.label(RichText::new(tr.light_mode).strong());
            ui.horizontal_wrapped(|ui| {
                for m in LightMode::ALL {
                    ui.selectable_value(&mut self.cfg.light.mode, m, tr.light_mode(m));
                }
            });
            ui.add_space(4.0);

            let mode = self.cfg.light.mode;
            let animated = matches!(mode, LightMode::Rotation | LightMode::Flowing | LightMode::Breathing);
            egui::Grid::new("lightgrid").num_columns(2).spacing([16.0, 10.0]).show(ui, |ui| {
                ui.label(tr.speed);
                ui.add_enabled_ui(animated, |ui| {
                    ui.horizontal(|ui| {
                        for s in [LightSpeed::Slow, LightSpeed::Medium, LightSpeed::Fast] {
                            ui.radio_value(&mut self.cfg.light.speed, s, tr.light_speed(s));
                        }
                    });
                });
                ui.end_row();
                ui.label(tr.brightness);
                ui.add_enabled(
                    !matches!(mode, LightMode::Off | LightMode::SmartTemp),
                    egui::Slider::new(&mut self.cfg.light.brightness, 0..=100).suffix(" %"),
                );
                ui.end_row();
            });

            ui.add_space(6.0);
            ui.label(RichText::new(tr.colors).strong());
            let used = mode.colors_used();
            ui.horizontal(|ui| {
                for (i, c) in self.cfg.light.colors.iter_mut().enumerate() {
                    ui.add_enabled_ui(i < used, |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().interact_size = Vec2::new(44.0, 32.0);
                            egui::color_picker::color_edit_button_srgb(ui, c);
                            ui.weak(format!("{}", i + 1));
                        });
                    });
                }
            });
            if used > 0 {
                ui.weak(format!("{}: {used}", tr.colors_used));
            } else if mode != LightMode::Off {
                ui.weak(tr.colors_builtin);
            }

            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr.palettes);
                let names = [tr.pal_rainbow, tr.pal_ice, tr.pal_sunset, tr.pal_forest, tr.pal_pink];
                for (name, pal) in names.iter().zip(PALETTES) {
                    let r = palette_button(ui, name, &pal);
                    if r.clicked() {
                        for (dst, src) in self.cfg.light.colors.iter_mut().zip(pal) {
                            *dst = crate::protocol::parse_hex_color(src).unwrap_or(*dst);
                        }
                    }
                }
            });

            ui.add_space(8.0);
            let preview_colors: Vec<Rgb> = self.cfg.light.colors[..used.max(1)].to_vec();
            light_preview(ui, mode, &preview_colors, self.cfg.light.brightness);

            ui.add_space(8.0);
            let apply = egui::Button::new(RichText::new(tr.apply_light).size(15.0).strong())
                .fill(ACCENT.gamma_multiply(0.6))
                .min_size(Vec2::new(200.0, 36.0));
            if ui.add_enabled(!busy, apply).clicked() {
                self.worker.send(Command::SetLight(self.cfg.light.clone()));
                self.save();
            }
            ui.weak(tr.light_note);
        });
    }

    // ───────────────────────────── settings ─────────────────────────────
    fn settings(&mut self, ui: &mut egui::Ui) {
        let tr = self.tr();
        card(ui, tr.tab_settings, |ui| {
            egui::Grid::new("settings").num_columns(2).spacing([16.0, 12.0]).show(ui, |ui| {
                ui.label(tr.language);
                ui.horizontal(|ui| {
                    let mut lang = self.cfg.language;
                    ui.radio_value(&mut lang, None, tr.lang_auto);
                    ui.radio_value(&mut lang, Some(Lang::Ru), Lang::Ru.native_name());
                    ui.radio_value(&mut lang, Some(Lang::En), Lang::En.native_name());
                    if lang != self.cfg.language {
                        self.cfg.language = lang;
                        self.save();
                    }
                });
                ui.end_row();

                ui.label(tr.device_address);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.add(egui::TextEdit::singleline(&mut self.address_edit).desired_width(220.0));
                        let valid = self.address_edit.trim().eq_ignore_ascii_case("auto")
                            || self.address_edit.trim().parse::<bluer::Address>().is_ok();
                        let changed = self.address_edit.trim() != self.cfg.address;
                        if ui.add_enabled(valid && changed, egui::Button::new(tr.save)).clicked() {
                            self.cfg.address = self.address_edit.trim().to_string();
                            self.worker.send(Command::SetAddress(self.cfg.address.clone()));
                            self.save();
                            self.toast(tr.saved, true);
                        }
                        if !valid {
                            ui.colored_label(ERR_COLOR, "×");
                        }
                    });
                    ui.weak(tr.address_hint);
                });
                ui.end_row();

                ui.label(tr.poll_interval);
                let mut p = self.cfg.poll_interval;
                ui.add(egui::Slider::new(&mut p, 1..=30).suffix(format!(" {}", tr.seconds)));
                if p != self.cfg.poll_interval {
                    self.cfg.poll_interval = p;
                    self.worker.send(Command::SetPollInterval(p));
                    self.save();
                }
                ui.end_row();

                ui.label(tr.config_file);
                ui.monospace(Config::path().display().to_string());
                ui.end_row();
            });
        });
        ui.add_space(6.0);
        ui.weak(format!("bs3pro {} — {}", env!("CARGO_PKG_VERSION"), tr.about));
    }
}

fn temp_color(c: f32) -> Color32 {
    if c >= 85.0 {
        ERR_COLOR
    } else if c >= 70.0 {
        TEMP_COLOR
    } else {
        OK_COLOR
    }
}

fn rgb(c: Rgb) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

fn palette_button(ui: &mut egui::Ui, name: &str, pal: &[&str; 6]) -> egui::Response {
    let galley_w = ui.fonts(|f| f.layout_no_wrap(name.into(), FontId::proportional(14.0), Color32::WHITE).size().x);
    let size = Vec2::new(galley_w.max(60.0) + 16.0, 40.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter();
    let vis = ui.style().interact(&resp);
    p.rect(rect, 6.0, vis.weak_bg_fill, vis.bg_stroke, StrokeKind::Inside);
    let strip = Rect::from_min_size(rect.min + Vec2::new(6.0, 6.0), Vec2::new(rect.width() - 12.0, 8.0));
    let w = strip.width() / 6.0;
    for (i, h) in pal.iter().enumerate() {
        let c = crate::protocol::parse_hex_color(h).map(rgb).unwrap_or_default();
        let r = Rect::from_min_size(strip.min + Vec2::new(w * i as f32, 0.0), Vec2::new(w, strip.height()));
        p.rect_filled(r, 0.0, c);
    }
    p.text(
        Pos2::new(rect.center().x, rect.max.y - 12.0),
        Align2::CENTER_CENTER,
        name,
        FontId::proportional(14.0),
        vis.text_color(),
    );
    resp
}

/// Small animated sketch of the effect so the user sees what they will apply.
fn light_preview(ui: &mut egui::Ui, mode: LightMode, colors: &[Rgb], brightness: u8) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width().min(520.0), 22.0), Sense::hover());
    let p = ui.painter_at(rect);
    p.rect_filled(rect, 11.0, Color32::from_gray(20));
    let t = ui.input(|i| i.time) as f32;
    let n = 24;
    let seg = rect.width() / n as f32;
    let b = brightness as f32 / 100.0;
    for i in 0..n {
        let c: Color32 = match mode {
            LightMode::Off => Color32::from_gray(35),
            LightMode::StaticSingle => rgb(colors[0]),
            LightMode::StaticMulti => rgb(colors[(i * colors.len()) / n]),
            LightMode::Rotation => rgb(colors[((i as f32 / 4.0 + t * 2.0) as usize) % colors.len()]),
            LightMode::Breathing => {
                let idx = ((t / 3.0) as usize) % colors.len();
                let k = ((t / 3.0).fract() * std::f32::consts::PI).sin();
                rgb(colors[idx]).gamma_multiply(k)
            }
            LightMode::Flowing | LightMode::SmartTemp => {
                let h = ((i as f32 / n as f32) + t * if mode == LightMode::Flowing { 0.2 } else { 0.0 }).fract();
                let c = egui::ecolor::Hsva::new(if mode == LightMode::SmartTemp { 0.6 - h * 0.6 } else { h }, 0.9, 1.0, 1.0);
                c.into()
            }
        };
        let c = if matches!(mode, LightMode::Off | LightMode::SmartTemp) { c } else { c.gamma_multiply(0.25 + 0.75 * b) };
        let r = Rect::from_min_size(Pos2::new(rect.min.x + seg * i as f32 + 1.0, rect.min.y + 4.0), Vec2::new(seg - 2.0, rect.height() - 8.0));
        p.rect_filled(r, 3.0, c);
    }
    if matches!(mode, LightMode::Rotation | LightMode::Breathing | LightMode::Flowing) {
        ui.ctx().request_repaint_after(Duration::from_millis(50));
    }
}

// ───────────────────────────── charts ─────────────────────────────

fn history_chart(ui: &mut egui::Ui, snap: &Shared) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 200.0), Sense::hover());
    let p = ui.painter_at(rect);
    let vis = ui.visuals();
    let plot = Rect::from_min_max(rect.min + Vec2::new(44.0, 6.0), rect.max - Vec2::new(44.0, 18.0));
    p.rect_filled(plot, 4.0, vis.extreme_bg_color);
    let grid = Stroke::new(1.0_f32, vis.weak_text_color().gamma_multiply(0.25));
    let font = FontId::proportional(11.0);
    let (rpm_max, t_min, t_max) = (4500.0, 20.0, 100.0);
    for k in 0..=3 {
        let f = k as f32 / 3.0;
        let y = plot.max.y - f * plot.height();
        p.line_segment([Pos2::new(plot.min.x, y), Pos2::new(plot.max.x, y)], grid);
        p.text(Pos2::new(plot.min.x - 4.0, y), Align2::RIGHT_CENTER, format!("{:.0}", f * rpm_max), font.clone(), RPM_COLOR);
        p.text(
            Pos2::new(plot.max.x + 4.0, y),
            Align2::LEFT_CENTER,
            format!("{:.0}°", t_min + f * (t_max - t_min)),
            font.clone(),
            TEMP_COLOR,
        );
    }
    for m in 0..=5 {
        let x = plot.max.x - (m as f32 * 60.0 / HISTORY_SECS as f32) * plot.width();
        p.text(Pos2::new(x, plot.max.y + 3.0), Align2::CENTER_TOP, format!("-{m}m"), font.clone(), vis.weak_text_color());
    }
    let now = snap.now;
    let x_of = |t: f64| plot.max.x - ((now - t) / HISTORY_SECS) as f32 * plot.width();
    let draw = |get: &dyn Fn(&worker::Sample) -> Option<f32>, to_y: &dyn Fn(f32) -> f32, color: Color32| {
        let mut line: Vec<Pos2> = Vec::new();
        for s in &snap.history {
            match get(s) {
                Some(v) => line.push(Pos2::new(x_of(s.t), to_y(v).clamp(plot.min.y, plot.max.y))),
                None => {
                    if line.len() > 1 {
                        p.add(Shape::line(std::mem::take(&mut line), Stroke::new(2.0_f32, color)));
                    }
                    line.clear();
                }
            }
        }
        if line.len() > 1 {
            p.add(Shape::line(line, Stroke::new(2.0_f32, color)));
        } else if let Some(pt) = line.first() {
            p.circle_filled(*pt, 2.5, color);
        }
    };
    draw(&|s| s.rpm, &|v| plot.max.y - v / rpm_max * plot.height(), RPM_COLOR);
    draw(&|s| s.temp, &|v| plot.max.y - (v - t_min) / (t_max - t_min) * plot.height(), TEMP_COLOR);
}

fn add_point_in_largest_gap(curve: &mut Vec<CurvePoint>) {
    if curve.len() >= CURVE_MAX_POINTS {
        return;
    }
    let mut best = None;
    let mut gap = 1;
    for (i, w) in curve.windows(2).enumerate() {
        if w[1][0] - w[0][0] > gap {
            gap = w[1][0] - w[0][0];
            best = Some(i);
        }
    }
    match best {
        Some(i) => {
            let t = (curve[i][0] + curve[i + 1][0]) / 2;
            let r = ((curve[i][1] + curve[i + 1][1]) / 2 / 50) * 50;
            curve.insert(i + 1, [t, r]);
        }
        None => {
            let last = *curve.last().unwrap();
            if last[0] < CURVE_TEMP_RANGE.1 {
                curve.push([(last[0] + 5).min(CURVE_TEMP_RANGE.1), last[1]]);
            }
        }
    }
}

/// Interactive fan curve: drag points, double-click to add, right-click to remove.
fn curve_editor(ui: &mut egui::Ui, curve: &mut Vec<CurvePoint>, live_temp: Option<f32>, live_rpm: Option<u16>) {
    let tr_rpm = "rpm";
    let (rect, bg) = ui.allocate_exact_size(Vec2::new(ui.available_width(), 280.0), Sense::click());
    let plot = Rect::from_min_max(rect.min + Vec2::new(48.0, 10.0), rect.max - Vec2::new(14.0, 22.0));
    let (t0, t1) = (CURVE_TEMP_RANGE.0 as f32, CURVE_TEMP_RANGE.1 as f32);
    let (r0, r1) = (800.0f32, 4200.0f32);
    let to_screen = |t: f32, r: f32| {
        Pos2::new(
            plot.min.x + (t - t0) / (t1 - t0) * plot.width(),
            plot.max.y - (r - r0) / (r1 - r0) * plot.height(),
        )
    };
    let from_screen = |p: Pos2| {
        let t = t0 + (p.x - plot.min.x) / plot.width() * (t1 - t0);
        let r = r0 + (plot.max.y - p.y) / plot.height() * (r1 - r0);
        (t.round() as i32, ((r / 50.0).round() * 50.0) as i32)
    };

    let vis = ui.visuals().clone();
    let painter = ui.painter_at(rect);
    painter.rect_filled(plot, 4.0, vis.extreme_bg_color);
    let grid = Stroke::new(1.0_f32, vis.weak_text_color().gamma_multiply(0.2));
    let font = FontId::proportional(11.0);
    for t in (20..=100).step_by(10) {
        let x = to_screen(t as f32, r0).x;
        painter.line_segment([Pos2::new(x, plot.min.y), Pos2::new(x, plot.max.y)], grid);
        painter.text(Pos2::new(x, plot.max.y + 4.0), Align2::CENTER_TOP, format!("{t}°"), font.clone(), vis.weak_text_color());
    }
    for r in (1000..=4000).step_by(500) {
        let y = to_screen(t0, r as f32).y;
        painter.line_segment([Pos2::new(plot.min.x, y), Pos2::new(plot.max.x, y)], grid);
        painter.text(Pos2::new(plot.min.x - 4.0, y), Align2::RIGHT_CENTER, r.to_string(), font.clone(), vis.weak_text_color());
    }
    // Panic zone
    let panic = Rect::from_min_max(to_screen(90.0, r1), to_screen(t1, r0));
    painter.rect_filled(panic, 0.0, ERR_COLOR.gamma_multiply(0.12));

    // Points interaction (after background so they win hit-testing).
    let n = curve.len();
    let mut remove = None;
    let mut hovered_point = false;
    for i in 0..n {
        let pos = to_screen(curve[i][0] as f32, curve[i][1] as f32);
        let hit = Rect::from_center_size(pos, Vec2::splat(18.0));
        let resp = ui.interact(hit, ui.id().with(("curve_pt", i)), Sense::click_and_drag());
        if resp.hovered() || resp.dragged() {
            hovered_point = true;
        }
        if resp.dragged() {
            if let Some(pp) = resp.interact_pointer_pos() {
                let (t, r) = from_screen(pp);
                let lo = if i > 0 { curve[i - 1][0] + 1 } else { CURVE_TEMP_RANGE.0 };
                let hi = if i + 1 < n { curve[i + 1][0] - 1 } else { CURVE_TEMP_RANGE.1 };
                curve[i] = [t.clamp(lo, hi), r.clamp(1000, 4000)];
            }
        }
        if resp.secondary_clicked() && n > CURVE_MIN_POINTS {
            remove = Some(i);
        }
        resp.on_hover_text(format!("{} °C: {} {tr_rpm}", curve[i][0], curve[i][1]));
    }
    if let Some(i) = remove {
        curve.remove(i);
    }
    if bg.double_clicked() && !hovered_point && curve.len() < CURVE_MAX_POINTS {
        if let Some(pp) = bg.interact_pointer_pos() {
            let (t, r) = from_screen(pp);
            let t = t.clamp(CURVE_TEMP_RANGE.0, CURVE_TEMP_RANGE.1);
            if !curve.iter().any(|p| p[0] == t) {
                let idx = curve.iter().position(|p| p[0] > t).unwrap_or(curve.len());
                curve.insert(idx, [t, r.clamp(1000, 4000)]);
            }
        }
    }
    if hovered_point {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
    }

    // Curve line (flat beyond the ends, like the controller).
    let mut pts = vec![to_screen(t0, curve[0][1] as f32)];
    pts.extend(curve.iter().map(|p| to_screen(p[0] as f32, p[1] as f32)));
    pts.push(to_screen(t1, curve[curve.len() - 1][1] as f32));
    painter.add(Shape::line(pts, Stroke::new(2.5_f32, ACCENT)));
    for p in curve.iter() {
        let pos = to_screen(p[0] as f32, p[1] as f32);
        painter.circle(pos, 6.0, vis.extreme_bg_color, Stroke::new(2.5_f32, ACCENT));
    }

    // Live temperature marker.
    if let Some(t) = live_temp {
        let tt = t.clamp(t0, t1);
        let x = to_screen(tt, r0).x;
        painter.line_segment([Pos2::new(x, plot.min.y), Pos2::new(x, plot.max.y)], Stroke::new(1.5_f32, TEMP_COLOR));
        if validate_curve(curve).is_ok() {
            let r = interpolate_curve(curve, t);
            painter.circle_filled(to_screen(tt, r as f32), 5.0, TEMP_COLOR);
            painter.text(
                to_screen(tt, r as f32) + Vec2::new(8.0, -8.0),
                Align2::LEFT_BOTTOM,
                format!("{t:.1}°: {r}"),
                font.clone(),
                TEMP_COLOR,
            );
        }
    }
    if let Some(r) = live_rpm {
        let y = to_screen(t0, r as f32).y;
        if y >= plot.min.y && y <= plot.max.y {
            painter.line_segment(
                [Pos2::new(plot.min.x, y), Pos2::new(plot.max.x, y)],
                Stroke::new(1.0_f32, RPM_COLOR.gamma_multiply(0.6)),
            );
        }
    }
}
