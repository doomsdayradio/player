#![cfg_attr(
    all(target_os = "windows", not(debug_assertions)),
    windows_subsystem = "windows"
)]

mod audio;
mod now_playing;
mod spectrum;
mod updates;

use audio::{Player, Status};
use eframe::egui::{self, Color32, FontId, Pos2, Rect, RichText, Sense, Stroke, Vec2};
use now_playing::NowPlaying;
use spectrum::{Spectrum, BANDS};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{Duration, Instant};
use updates::{State as UpdateState, Updater};

const BACKGROUND: Color32 = Color32::from_rgb(43, 33, 24);
const SURFACE: Color32 = Color32::from_rgb(28, 20, 16);
const TEXT: Color32 = Color32::from_rgb(232, 226, 214);
const MUTED: Color32 = Color32::from_rgb(173, 145, 120);
const AMBER: Color32 = Color32::from_rgb(255, 157, 47);
const GLOW: Color32 = Color32::from_rgb(255, 209, 102);
const RUST: Color32 = Color32::from_rgb(180, 75, 47);
const SIGNAL: Color32 = Color32::from_rgb(131, 255, 171);
const LINE: Color32 = Color32::from_rgb(83, 54, 38);
const LOGO: &[u8] = include_bytes!("../assets/doomsday-radio.png");
const RADIO_FONT: &[u8] = include_bytes!("../assets/ShareTechMono-Regular.ttf");

fn toggle_mute(muted: &mut bool, volume: &mut f32, last_nonzero_volume: f32) {
    if *muted {
        *muted = false;
    } else if *volume == 0.0 {
        *volume = last_nonzero_volume;
    } else {
        *muted = true;
    }
}

fn remember_nonzero_volume(last_volume: &mut f32, volume: f32, dragging: bool) {
    if volume > 0.0 && !dragging {
        *last_volume = volume;
    }
}

#[derive(Clone, Copy)]
enum Icon {
    Play,
    Stop,
    Volume,
    Muted,
}

fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str, primary: bool) -> egui::Response {
    let size = if primary { 52.0 } else { 32.0 };
    let response = ui.add(
        egui::Button::new("")
            .min_size(Vec2::splat(size))
            .fill(if primary { AMBER } else { SURFACE })
            .stroke(Stroke::new(1.0_f32, if primary { GLOW } else { LINE }))
            .corner_radius(6),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let color = if primary {
        SURFACE
    } else if response.hovered() || response.has_focus() {
        GLOW
    } else {
        TEXT
    };
    let center = response.rect.center();
    let point = |x, y| center + Vec2::new(x, y);
    let painter = ui.painter();
    if primary && response.hovered() {
        painter.rect_filled(response.rect.shrink(1.0), 5, GLOW);
    }
    match icon {
        Icon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![point(-6.0, -10.0), point(10.0, 0.0), point(-6.0, 10.0)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            painter.rect_filled(Rect::from_center_size(center, Vec2::splat(17.0)), 2, color);
        }
        Icon::Volume | Icon::Muted => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    point(-9.0, -3.0),
                    point(-5.0, -3.0),
                    point(0.0, -7.0),
                    point(0.0, 7.0),
                    point(-5.0, 3.0),
                    point(-9.0, 3.0),
                ],
                color,
                Stroke::NONE,
            ));
            let stroke = Stroke::new(1.5_f32, color);
            if matches!(icon, Icon::Muted) {
                painter.line_segment([point(4.0, -3.0), point(10.0, 3.0)], stroke);
                painter.line_segment([point(4.0, 3.0), point(10.0, -3.0)], stroke);
            } else {
                for (x, height) in [(4.0, 3.0), (8.0, 6.0)] {
                    painter.add(egui::Shape::line(
                        vec![point(x, -height), point(x + 2.0, 0.0), point(x, height)],
                        stroke,
                    ));
                }
            }
        }
    }
    if response.has_focus() {
        painter.rect_stroke(
            response.rect.expand(3.0),
            8,
            Stroke::new(2.0_f32, GLOW),
            egui::StrokeKind::Outside,
        );
    }
    response.on_hover_text(label)
}

fn spectrum_mesh(rect: Rect, levels: &[f32; BANDS]) -> egui::Mesh {
    let mut mesh = egui::Mesh::default();
    mesh.reserve_vertices(BANDS * 8);
    mesh.reserve_triangles(BANDS * 4);
    let step = rect.width() / BANDS as f32;
    for (index, level) in levels.iter().enumerate() {
        let left = rect.left() + index as f32 * step;
        let right = left + (step - 3.0).max(1.0);
        let top = rect.bottom() - (level * rect.height()).max(2.0);
        let top_color = if *level < 0.01 { LINE } else { AMBER };
        let bottom_color = if *level < 0.01 { LINE } else { RUST };
        let start = mesh.vertices.len() as u32;
        for (position, color) in [
            (Pos2::new(left, top), top_color),
            (Pos2::new(right, top), top_color),
            (Pos2::new(right, rect.bottom()), bottom_color),
            (Pos2::new(left, rect.bottom()), bottom_color),
        ] {
            mesh.colored_vertex(position, color);
        }
        mesh.add_triangle(start, start + 1, start + 2);
        mesh.add_triangle(start, start + 2, start + 3);
        if *level >= 0.01 {
            mesh.add_colored_rect(
                Rect::from_min_max(Pos2::new(left, top), Pos2::new(right, top + 1.5)),
                GLOW,
            );
        }
    }
    mesh
}

fn main() -> eframe::Result {
    let restart = Arc::new(AtomicBool::new(false));
    let restart_path = std::env::current_exe().ok();
    let app_restart = restart.clone();
    let logo = image::load_from_memory(LOGO)
        .expect("Embedded station logo must be a valid PNG")
        .into_rgba8();
    let icon = image::imageops::resize(&logo, 32, 32, image::imageops::FilterType::Triangle);
    let logo = egui::ColorImage::from_rgba_unmultiplied(
        [logo.width() as usize, logo.height() as usize],
        logo.as_raw(),
    );
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Doomsday Radio")
            .with_inner_size([440.0, 470.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(egui::IconData {
                rgba: icon.into_raw(),
                width: 32,
                height: 32,
            }),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    eframe::run_native(
        "Doomsday Radio",
        options,
        Box::new(move |context| Ok(Box::new(RadioApp::new(context, logo, app_restart)))),
    )?;
    if restart.load(Ordering::SeqCst) {
        if let Some(path) = restart_path {
            std::process::Command::new(path)
                .spawn()
                .map_err(|error| eframe::Error::AppCreation(Box::new(error)))?;
        }
    }
    Ok(())
}

struct RadioApp {
    player: Player,
    now_playing: NowPlaying,
    updater: Updater,
    spectrum: Spectrum,
    logo: egui::TextureHandle,
    volume: f32,
    last_nonzero_volume: f32,
    muted: bool,
    last_frame: Instant,
    started: Option<Instant>,
    last_spectrum_updated: Option<Instant>,
}

impl RadioApp {
    fn new(
        context: &eframe::CreationContext<'_>,
        logo: egui::ColorImage,
        restart: Arc<AtomicBool>,
    ) -> Self {
        let mut fonts = egui::FontDefinitions::default();
        fonts.font_data.insert(
            "radio-mono".into(),
            egui::FontData::from_static(RADIO_FONT).into(),
        );
        fonts
            .families
            .get_mut(&egui::FontFamily::Monospace)
            .unwrap()
            .insert(0, "radio-mono".into());
        context.egui_ctx.set_fonts(fonts);
        let logo =
            context
                .egui_ctx
                .load_texture("doomsday-logo", logo, egui::TextureOptions::LINEAR);
        context.egui_ctx.set_theme(egui::ThemePreference::Dark);
        let mut style = (*context.egui_ctx.style()).clone();
        style.visuals = egui::Visuals::dark();
        style.visuals.panel_fill = BACKGROUND;
        style.visuals.window_fill = SURFACE;
        style.visuals.window_stroke = Stroke::new(1.0_f32, LINE);
        style.visuals.hyperlink_color = GLOW;
        style.visuals.override_text_color = Some(TEXT);
        style.visuals.selection.bg_fill = AMBER;
        style.visuals.widgets.inactive.bg_fill = SURFACE;
        style.visuals.widgets.inactive.weak_bg_fill = SURFACE;
        style.visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, LINE);
        style.visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, MUTED);
        style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(63, 44, 28);
        style.visuals.widgets.hovered.weak_bg_fill = style.visuals.widgets.hovered.bg_fill;
        style.visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, AMBER);
        style.visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, GLOW);
        style.visuals.widgets.active.bg_fill = Color32::from_rgb(78, 58, 43);
        style.visuals.widgets.active.weak_bg_fill = style.visuals.widgets.active.bg_fill;
        style.visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, AMBER);
        style.spacing.item_spacing = Vec2::new(10.0, 6.0);
        context.egui_ctx.set_style(style);
        Self {
            player: Player::default(),
            now_playing: NowPlaying::new(context.egui_ctx.clone()),
            updater: Updater::new(context.egui_ctx.clone(), restart),
            spectrum: Spectrum::new(),
            logo,
            volume: 0.65,
            last_nonzero_volume: 0.65,
            muted: false,
            last_frame: Instant::now(),
            started: None,
            last_spectrum_updated: None,
        }
    }

    fn toggle(&mut self) {
        self.last_spectrum_updated = None;
        if self.player.session.is_some() {
            self.player.stop();
            self.started = None;
        } else {
            self.player
                .start(if self.muted { 0.0 } else { self.volume });
            self.started = Some(Instant::now());
        }
    }

    fn visible_title(snapshot: &now_playing::Snapshot) -> Option<&str> {
        if snapshot.error.is_some() {
            None
        } else {
            snapshot
                .message
                .as_deref()
                .filter(|text| !text.trim().is_empty())
        }
    }

    fn update_menu(&self, ui: &mut egui::Ui) {
        let state = self.updater.state();
        let color = match &state {
            UpdateState::Available(_) => SIGNAL,
            UpdateState::Error(_) => AMBER,
            _ => MUTED,
        };
        let tooltip = match &state {
            UpdateState::Available(release) => format!("Update verfügbar: {}", release.tag),
            UpdateState::Error(error) => error.clone(),
            _ => "Updates".to_owned(),
        };
        ui.menu_button(
            RichText::new(if matches!(state, UpdateState::Available(_)) {
                "UPDATE"
            } else {
                "UPDATES"
            })
            .monospace()
            .size(10.0)
            .color(color),
            |ui| {
                ui.set_max_width(280.0);
                ui.label(format!(
                    "Version {} ({})",
                    env!("CARGO_PKG_VERSION"),
                    updates::BUILD_TAG
                ));
                ui.separator();
                match &state {
                    UpdateState::Checking => {
                        ui.label("Prüfe auf Updates …");
                    }
                    UpdateState::Current => {
                        ui.label("Kein neueres Release verfügbar");
                    }
                    UpdateState::Available(release) => {
                        ui.label(RichText::new(&release.tag).color(SIGNAL));
                        if updates::CAN_INSTALL {
                            if ui.button("Herunterladen & neu starten").clicked() {
                                self.updater.install(release.clone());
                                ui.close_menu();
                            }
                        } else if ui.button("Release herunterladen").clicked() {
                            ui.ctx()
                                .open_url(egui::OpenUrl::new_tab(release.url(&release.asset)));
                        }
                    }
                    UpdateState::Downloading { received, total } => {
                        ui.add(
                            egui::ProgressBar::new(*received as f32 / (*total).max(1) as f32)
                                .show_percentage(),
                        );
                        ui.label("Update wird heruntergeladen");
                    }
                    UpdateState::Installing => {
                        ui.label("Update wird installiert …");
                    }
                    UpdateState::Restarting => {
                        ui.label("Player startet neu …");
                    }
                    UpdateState::Error(error) => {
                        ui.label(RichText::new(error).color(AMBER));
                    }
                }
                if ui
                    .add_enabled(!state.busy(), egui::Button::new("Auf Updates prüfen"))
                    .clicked()
                {
                    self.updater.check();
                }
                ui.hyperlink_to("GitHub Releases", updates::RELEASES_URL);
            },
        )
        .response
        .on_hover_text(tooltip);
    }

    fn visualizer(&self, ui: &mut egui::Ui, height: f32) {
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let painter = ui.painter_at(rect);
        for row in 1..4 {
            let vertical = rect.top() + height * row as f32 / 4.0;
            painter.line_segment(
                [
                    Pos2::new(rect.left(), vertical),
                    Pos2::new(rect.right(), vertical),
                ],
                Stroke::new(1.0_f32, LINE.gamma_multiply(0.6)),
            );
        }
        painter.add(spectrum_mesh(rect, &self.spectrum.levels));
    }

    fn station_header(&self, ui: &mut egui::Ui) {
        let height = 124.0;
        let (rect, _) =
            ui.allocate_exact_size(Vec2::new(ui.available_width(), height), Sense::hover());
        let painter = ui.painter_at(rect);
        let center = rect.center();
        for (left, right) in [
            (rect.left(), center.x - 80.0),
            (center.x + 80.0, rect.right()),
        ] {
            for offset in [-3.0, 3.0] {
                painter.line_segment(
                    [
                        Pos2::new(left, center.y + offset),
                        Pos2::new(right, center.y + offset),
                    ],
                    Stroke::new(1.0_f32, LINE),
                );
            }
        }
        let image_height = height - 4.0;
        let image_width = image_height * self.logo.size()[0] as f32 / self.logo.size()[1] as f32;
        let image_rect = Rect::from_center_size(center, Vec2::new(image_width, image_height));
        let response = ui.put(
            image_rect,
            egui::Image::new(&self.logo).fit_to_exact_size(image_rect.size()),
        );
        response.context_menu(|ui| {
            ui.label(RichText::new("Doomsday Radio").color(GLOW));
            ui.collapsing("Schriftlizenz", |ui| {
                egui::ScrollArea::vertical()
                    .max_height(180.0)
                    .show(ui, |ui| {
                        ui.label(include_str!("../assets/ShareTechMono-OFL.txt"));
                    });
            });
        });
    }
}

impl eframe::App for RadioApp {
    fn update(&mut self, context: &egui::Context, _: &mut eframe::Frame) {
        let elapsed = self.last_frame.elapsed().as_secs_f32().min(0.1);
        self.last_frame = Instant::now();
        if !context.wants_keyboard_input()
            && context.input(|input| input.key_pressed(egui::Key::Space))
        {
            self.toggle();
        }
        if context.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::M)) {
            toggle_mute(&mut self.muted, &mut self.volume, self.last_nonzero_volume);
        }
        let status = self
            .player
            .session
            .as_ref()
            .map(|session| session.status.lock().unwrap().clone());
        let samples = self.player.session.as_ref().and_then(|session| {
            let snapshot = session.snapshot.try_lock().ok()?;
            (!self.muted
                && self.volume > 0.0
                && self.last_spectrum_updated != Some(snapshot.updated)
                && snapshot.updated.elapsed() < Duration::from_millis(250))
            .then(|| (snapshot.samples, snapshot.sample_rate, snapshot.updated))
        });
        if let Some((samples, rate, updated)) = samples {
            self.spectrum.analyze(&samples, rate);
            self.last_spectrum_updated = Some(updated);
        }
        let audible = !self.muted
            && self.volume > 0.0
            && self
                .last_spectrum_updated
                .is_some_and(|updated| updated.elapsed() < Duration::from_millis(250));
        self.spectrum.advance(audible, elapsed);
        let (status_text, status_color) = match &status {
            None => ("SIGNAL BEREIT", MUTED),
            Some(Status::Connecting) => ("VERBINDET", AMBER),
            Some(Status::Live) => ("LIVE", SIGNAL),
            Some(Status::Buffering) => ("SIGNAL PUFFERT", AMBER),
            Some(Status::Retry(_)) => ("NEUER VERSUCH", Color32::from_rgb(255, 90, 61)),
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BACKGROUND).inner_margin(20.0))
            .show(context, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("LIVE TRANSMISSION")
                            .monospace()
                            .size(10.0)
                            .color(AMBER),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("EST. 2222")
                                .monospace()
                                .size(10.0)
                                .color(MUTED),
                        );
                    });
                });
                self.station_header(ui);
                egui::Frame::new()
                    .fill(SURFACE)
                    .stroke(Stroke::new(1.0_f32, LINE))
                    .corner_radius(6)
                    .inner_margin(12)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(if self.player.session.is_some() {
                                    "NOW PLAYING"
                                } else {
                                    "LIVE STREAM"
                                })
                                .monospace()
                                .size(10.0)
                                .color(AMBER),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    let (dot, _) =
                                        ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                    ui.painter().circle_filled(dot.center(), 3.0, status_color);
                                    let response = ui.label(
                                        RichText::new(status_text)
                                            .monospace()
                                            .size(10.0)
                                            .color(status_color),
                                    );
                                    if let Some(Status::Retry(message)) = &status {
                                        response.on_hover_text(message);
                                    }
                                },
                            );
                        });
                        let title = self.now_playing.snapshot();
                        let text = Self::visible_title(&title).unwrap_or("Doomsday Radio");
                        ui.add_sized(
                            [ui.available_width(), 28.0],
                            egui::Label::new(
                                RichText::new(text)
                                    .font(FontId::proportional(17.0))
                                    .color(TEXT),
                            )
                            .truncate(),
                        )
                        .on_hover_text(title.error.as_deref().unwrap_or(text));
                        ui.add_space(4.0);
                        self.visualizer(ui, 60.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("40 Hz").monospace().size(9.0).color(MUTED));
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        RichText::new("16 kHz").monospace().size(9.0).color(MUTED),
                                    );
                                },
                            );
                        });
                    });
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    let playing = self.player.session.is_some();
                    if icon_button(
                        ui,
                        if playing { Icon::Stop } else { Icon::Play },
                        if playing {
                            "Stoppen (Leertaste)"
                        } else {
                            "Abspielen (Leertaste)"
                        },
                        true,
                    )
                    .clicked()
                    {
                        self.toggle();
                    }
                    ui.vertical(|ui| {
                        ui.set_min_width(64.0);
                        ui.label(
                            RichText::new(if playing { "STOPPEN" } else { "ABSPIELEN" })
                                .monospace()
                                .size(11.0)
                                .color(TEXT),
                        );
                        ui.label(
                            RichText::new("LEERTASTE")
                                .monospace()
                                .size(9.0)
                                .color(MUTED),
                        );
                    });
                    let sound_silent = self.muted || self.volume == 0.0;
                    let icon = if sound_silent {
                        Icon::Muted
                    } else {
                        Icon::Volume
                    };
                    if icon_button(
                        ui,
                        icon,
                        if sound_silent {
                            "Ton einschalten (M)"
                        } else {
                            "Stummschalten (M)"
                        },
                        false,
                    )
                    .clicked()
                    {
                        toggle_mute(&mut self.muted, &mut self.volume, self.last_nonzero_volume);
                    }
                    let slider_width = (ui.available_width() - 47.0).max(60.0);
                    ui.spacing_mut().slider_width = slider_width;
                    let volume_response = ui
                        .add(egui::Slider::new(&mut self.volume, 0.0..=1.0).show_value(false))
                        .on_hover_text("Lautstärke");
                    if volume_response.changed() {
                        remember_nonzero_volume(
                            &mut self.last_nonzero_volume,
                            self.volume,
                            volume_response.dragged(),
                        );
                        self.muted = false;
                    }
                    if volume_response.drag_stopped() {
                        remember_nonzero_volume(&mut self.last_nonzero_volume, self.volume, false);
                    }
                    ui.label(
                        RichText::new(format!("{:02}%", (self.volume * 100.0).round() as u32))
                            .monospace()
                            .size(11.0)
                            .color(MUTED),
                    );
                });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    ui.hyperlink_to(
                        RichText::new("DOOMSDAY.RADIO")
                            .monospace()
                            .size(10.0)
                            .color(MUTED),
                        "https://doomsday.radio",
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let seconds = self.started.map_or(0, |start| start.elapsed().as_secs());
                        ui.label(
                            RichText::new(format!(
                                "{:02}:{:02}:{:02}",
                                seconds / 3600,
                                seconds / 60 % 60,
                                seconds % 60
                            ))
                            .monospace()
                            .size(10.0)
                            .color(MUTED),
                        );
                        self.update_menu(ui);
                    });
                });
            });
        if let Some(session) = &self.player.session {
            session.set_volume(if self.muted { 0.0 } else { self.volume });
        }
        if audible || self.spectrum.levels.iter().any(|level| *level > 0.001) {
            context.request_repaint_after(Duration::from_millis(33));
        } else if self.player.session.is_some() {
            context.request_repaint_after(Duration::from_millis(250));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mute_restores_the_last_nonzero_volume() {
        let mut muted = false;
        let mut volume = 0.0;
        toggle_mute(&mut muted, &mut volume, 0.65);
        assert_eq!(volume, 0.65);
        assert!(!muted);

        toggle_mute(&mut muted, &mut volume, 0.65);
        assert!(muted);
        assert_eq!(volume, 0.65);
        toggle_mute(&mut muted, &mut volume, 0.65);
        assert!(!muted);
    }

    #[test]
    fn dragging_volume_to_zero_preserves_the_previous_level() {
        let mut last_volume = 0.65;
        remember_nonzero_volume(&mut last_volume, 0.05, true);
        remember_nonzero_volume(&mut last_volume, 0.0, true);
        assert_eq!(last_volume, 0.65);

        remember_nonzero_volume(&mut last_volume, 0.35, false);
        assert_eq!(last_volume, 0.35);
        remember_nonzero_volume(&mut last_volume, 0.0, false);
        assert_eq!(last_volume, 0.35);
    }

    #[test]
    fn unavailable_titles_are_hidden_even_with_a_cached_message() {
        let mut snapshot = now_playing::Snapshot::default();
        assert_eq!(RadioApp::visible_title(&snapshot), None);
        snapshot.message = Some("Artist - Song".into());
        assert_eq!(RadioApp::visible_title(&snapshot), Some("Artist - Song"));
        snapshot.error = Some("Connection failed".into());
        assert_eq!(RadioApp::visible_title(&snapshot), None);
        snapshot.error = None;
        assert_eq!(RadioApp::visible_title(&snapshot), Some("Artist - Song"));
        snapshot.message = Some(" \n ".into());
        assert_eq!(RadioApp::visible_title(&snapshot), None);
    }

    #[test]
    fn spectrum_geometry_stays_bounded_at_full_volume() {
        let rect = Rect::from_min_size(Pos2::new(20.0, 40.0), Vec2::new(376.0, 60.0));
        for level in [0.0, 0.001, 0.5, 1.0] {
            let mesh = spectrum_mesh(rect, &[level; BANDS]);
            assert!(mesh.is_valid());
            assert!(mesh.vertices.len() <= 384);
            assert!(mesh.vertices.iter().all(|vertex| rect.contains(vertex.pos)));
        }
    }

    #[test]
    fn embedded_station_logo_is_small_and_nonblank() {
        let logo = image::load_from_memory(LOGO).unwrap().into_rgba8();
        assert_eq!(logo.dimensions(), (384, 391));
        assert!(LOGO.len() < 300_000);
        assert!(logo.pixels().any(|pixel| pixel[3] > 0 && pixel[0] > 200));
    }

    #[test]
    fn embedded_radio_font_has_a_truetype_header() {
        assert_eq!(&RADIO_FONT[..4], &[0, 1, 0, 0]);
        assert!(include_str!("../assets/ShareTechMono-OFL.txt").contains("SIL OPEN FONT LICENSE"));
    }
}
