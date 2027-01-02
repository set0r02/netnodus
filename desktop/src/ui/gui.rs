use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, CursorIcon, Direction, FontData, FontDefinitions,
    FontFamily, IconData, Layout, RichText, Stroke, TextureHandle, Vec2,
};
use tracing::{error, warn};

use crate::config::AppConfig;
use crate::error::AppError;
use crate::identity::{format_id, normalize_id, DeviceIdentity, IdentityStore};
use crate::input::{InputEvent, MouseButton};
use crate::network::protocol::{
    msg_type, ConnectRequest, ConnectResponse, DeviceStatusRequest, DeviceStatusResponse,
    DisconnectMessage, Envelope, ErrorMessage, IncomingConnection, LocationRequest,
    LocationResponse, PowerCommandMessage, RegisterRequest, RegisteredResponse, RingRequest,
    SignalMessage,
};
use crate::network::signaling::SignalingClient;
use crate::power::{self, PowerAction, PowerCommand};
use crate::session::{ActiveSession, FramePacket, Role};
use crate::updater::{self, UpdateCheckResult};

const APP_ICON_PNG: &[u8] = include_bytes!("../../assets/app_icon.png");

const BG_APP: Color32 = Color32::from_rgb(15, 17, 23);
const BG_CARD: Color32 = Color32::from_rgb(22, 26, 35);
const BG_INPUT: Color32 = Color32::from_rgb(17, 20, 28);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(39, 45, 59);
const BTN_SECONDARY: Color32 = Color32::from_rgb(33, 39, 52);
const ACCENT: Color32 = Color32::from_rgb(16, 185, 129);
const ACCENT_SOFT: Color32 = Color32::from_rgb(18, 44, 38);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);
const DANGER: Color32 = Color32::from_rgb(239, 68, 68);
const WARNING: Color32 = Color32::from_rgb(245, 158, 11);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Access,
    LocatePhone,
}

enum UiCommand {
    ConnectServer(String),
    CheckStatus(String),
    RequestConnect(String),
    RespondIncoming {
        session_id: String,
        peer_platform: String,
        accepted: bool,
        fps: u8,
        quality: u8,
        max_width: u32,
    },
    DisconnectSession,
    SendInput(InputEvent),
    RequestLocation(String),
    RingPhone { target_id: String, duration_ms: u32 },
}

enum BackendEvent {
    ServerConnected(bool),
    Registered(String),
    DeviceStatus(DeviceStatusResponse),
    Incoming(IncomingConnection),
    SessionAccepted { session_id: String, role: Role },
    SessionRejected(String),
    SessionEnded(String),
    RemoteFrame {
        width: usize,
        height: usize,
        rgba: Vec<u8>,
    },
    Location(LocationResponse),
    LocationError(String),
    Notice(String),
    Error(String),
    UpdateAvailable(UpdateCheckResult),
}

pub fn run(config: AppConfig) -> Result<(), AppError> {
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("NetNodus")
        .with_inner_size([920.0, 520.0])
        .with_min_inner_size([780.0, 460.0]);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(Arc::new(icon));
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "NetNodus",
        options,
        Box::new(move |cc| {
            configure_fonts(&cc.egui_ctx);
            apply_minimal_theme(&cc.egui_ctx);
            Ok(Box::new(NetNodusGui::new(config, cc.egui_ctx.clone())))
        }),
    )
    .map_err(|e| AppError::Input(format!("GUI error: {e}")))
}

fn load_window_icon() -> Option<IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn load_logo_texture(ctx: &egui::Context) -> Option<TextureHandle> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    let color_image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &img.into_raw());
    Some(ctx.load_texture("netnodus_logo", color_image, egui::TextureOptions::LINEAR))
}

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\segoeui.ttf") {
        fonts
            .font_data
            .insert("segoe_ui".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "segoe_ui".to_owned());
    }

    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts
            .font_data
            .insert("consolas".to_owned(), FontData::from_owned(bytes).into());
        fonts
            .families
            .entry(FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".to_owned());
    }

    ctx.set_fonts(fonts);
}

fn apply_minimal_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_APP;
    visuals.panel_fill = BG_APP;
    visuals.extreme_bg_color = BG_INPUT;
    visuals.faint_bg_color = BG_CARD;

    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);

    visuals.widgets.inactive.bg_fill = BTN_SECONDARY;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(10);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 52, 68);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, ACCENT);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(10);

    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(10);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(16, 185, 129, 65);
    visuals.selection.stroke = Stroke::new(1.2_f32, ACCENT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(14.0, 0.0);
    ctx.set_style(style);
}

struct NetNodusGui {
    cmd_tx: Sender<UiCommand>,
    evt_rx: Receiver<BackendEvent>,
    logo_texture: Option<TextureHandle>,

    active_tab: ActiveTab,
    server_url: String,
    show_settings: bool,
    server_connected: bool,
    own_device_id: String,
    mac_address: String,

    stream_fps: u8,
    max_stream_width: u32,
    jpeg_quality: u8,

    target_code: String,
    target_status: Option<DeviceStatusResponse>,

    phone_code: String,
    phone_location: Option<LocationResponse>,
    phone_location_error: String,

    incoming: Option<IncomingConnection>,
    active_role: Option<Role>,
    active_session_id: Option<String>,

    remote_texture: Option<TextureHandle>,
    remote_size: (usize, usize),
    remote_text_input: String,
    frames_count: u64,
    last_move_sent: Instant,
    last_cursor_norm: Option<(f32, f32)>,
    click_ripples: Vec<(f32, f32, Instant)>,

    notice: String,
    last_error: String,
    available_update: Option<UpdateCheckResult>,
    updating_now: bool,
}

impl NetNodusGui {
    fn new(config: AppConfig, ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<UiCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<BackendEvent>();
        let logo_texture = load_logo_texture(&ctx);

        let cached_id = IdentityStore::new(config.identity_file.clone())
            .load()
            .ok()
            .flatten()
            .map(|i| i.device_id)
            .unwrap_or_default();

        let saved_phone_id = load_saved_phone_id();

        let server_url = config.server_ws_url.clone();
        let mac_address = config.mac_address.clone();
        let stream_fps = config.stream_fps;
        let max_stream_width = config.max_stream_width;
        let jpeg_quality = config.jpeg_quality;

        spawn_backend_thread(config, cmd_rx, evt_tx.clone(), ctx.clone());
        let _ = cmd_tx.send(UiCommand::ConnectServer(server_url.clone()));

        let check_url = server_url.clone();
        let check_tx = evt_tx;
        let check_ctx = ctx;
        thread::spawn(move || {
            if let Some(res) = updater::check_for_desktop_update(&check_url, env!("CARGO_PKG_VERSION")) {
                let _ = check_tx.send(BackendEvent::UpdateAvailable(res));
                check_ctx.request_repaint();
            }
        });

        Self {
            cmd_tx,
            evt_rx,
            logo_texture,
            active_tab: ActiveTab::Access,
            server_url,
            show_settings: false,
            server_connected: false,
            own_device_id: cached_id,
            mac_address,
            stream_fps,
            max_stream_width,
            jpeg_quality,
            target_code: String::new(),
            target_status: None,
            phone_code: saved_phone_id,
            phone_location: None,
            phone_location_error: String::new(),
            incoming: None,
            active_role: None,
            active_session_id: None,
            remote_texture: None,
            remote_size: (0, 0),
            remote_text_input: String::new(),
            frames_count: 0,
            last_move_sent: Instant::now() - Duration::from_secs(1),
            last_cursor_norm: None,
            click_ripples: Vec::new(),
            notice: "Подключение к серверу...".into(),
            last_error: String::new(),
            available_update: None,
            updating_now: false,
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        let mut latest_frame: Option<(usize, usize, Vec<u8>)> = None;
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                BackendEvent::ServerConnected(ok) => {
                    self.server_connected = ok;
                    if !ok {
                        self.active_role = None;
                        self.active_session_id = None;
                        self.incoming = None;
                        self.notice = "Нет связи с сервером — запустите NetNodus-Server.exe".into();
                    }
                }
                BackendEvent::Registered(id) => {
                    self.own_device_id = id;
                    self.last_error.clear();
                    self.notice = "Готов к подключению • 60 FPS • Нативное качество".into();
                }
                BackendEvent::DeviceStatus(st) => {
                    self.last_error.clear();
                    self.target_status = Some(st);
                }
                BackendEvent::Incoming(inc) => {
                    let p = inc.from_platform.to_lowercase();
                    if p == "android" || p == "ios" {
                        let formatted = format_id(&inc.from_id);
                        self.phone_code = formatted.clone();
                        save_phone_id(&formatted);
                    }
                    self.incoming = Some(inc);
                    self.notice = "Входящий запрос на подключение".into();
                }
                BackendEvent::SessionAccepted { session_id, role } => {
                    self.incoming = None;
                    self.active_session_id = Some(session_id);
                    self.active_role = Some(role);
                    self.frames_count = 0;
                    self.last_error.clear();
                    self.notice = match role {
                        Role::Host => "Идёт онлайн-трансляция экрана (60 FPS)".into(),
                        Role::Client => "Подключено к удалённому ПК".into(),
                    };
                }
                BackendEvent::SessionRejected(reason) => {
                    self.last_error = format!("Подключение отклонено: {reason}");
                }
                BackendEvent::SessionEnded(reason) => {
                    self.active_role = None;
                    self.active_session_id = None;
                    self.remote_texture = None;
                    self.notice = format!("Сессия завершена ({reason})");
                }
                BackendEvent::RemoteFrame {
                    width,
                    height,
                    rgba,
                } => {
                    latest_frame = Some((width, height, rgba));
                    self.frames_count += 1;
                }
                BackendEvent::Location(loc) => {
                    self.phone_location_error.clear();
                    self.last_error.clear();
                    self.phone_location = Some(loc);
                }
                BackendEvent::LocationError(msg) => {
                    self.phone_location = None;
                    self.phone_location_error = msg;
                }
                BackendEvent::Notice(msg) => {
                    self.notice = msg;
                    self.last_error.clear();
                }
                BackendEvent::Error(err) => {
                    self.last_error = err;
                }
                BackendEvent::UpdateAvailable(upd) => {
                    self.available_update = Some(upd);
                }
            }
        }
        if let Some((width, height, rgba)) = latest_frame {
            let img = ColorImage::from_rgba_unmultiplied([width, height], &rgba);
            match &mut self.remote_texture {
                Some(tex) => tex.set(img, egui::TextureOptions::LINEAR),
                None => {
                    self.remote_texture = Some(ctx.load_texture(
                        "remote_screen",
                        img,
                        egui::TextureOptions::LINEAR,
                    ));
                }
            }
            self.remote_size = (width, height);
        }
    }
}

impl eframe::App for NetNodusGui {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);

        // Perfectly vertically centered Top Header
        egui::TopBottomPanel::top("top_bar")
            .exact_height(62.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(24, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if let Some(logo) = &self.logo_texture {
                        ui.add(
                            egui::Image::new((logo.id(), Vec2::splat(30.0)))
                                .corner_radius(CornerRadius::same(8)),
                        );
                        ui.add_space(4.0);
                    }
                    ui.label(
                        RichText::new("NetNodus")
                            .size(19.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(10.0);

                    let (badge_txt, badge_col) = if self.server_connected {
                        ("● В сети", ACCENT)
                    } else {
                        ("● Оффлайн", DANGER)
                    };
                    egui::Frame::new()
                        .fill(BG_INPUT)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(egui::Margin::symmetric(10, 0))
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(66.0, 26.0),
                                Layout::centered_and_justified(Direction::LeftToRight),
                                |ui| {
                                    ui.label(
                                        RichText::new(badge_txt)
                                            .size(12.0)
                                            .color(badge_col)
                                            .strong(),
                                    );
                                },
                            );
                        });

                    ui.add_space(18.0);

                    // Clean section tabs
                    if tab_button(ui, "Доступ", self.active_tab == ActiveTab::Access, 92.0)
                        .clicked()
                    {
                        self.active_tab = ActiveTab::Access;
                    }
                    if tab_button(
                        ui,
                        "Поиск телефона",
                        self.active_tab == ActiveTab::LocatePhone,
                        136.0,
                    )
                    .clicked()
                    {
                        self.active_tab = ActiveTab::LocatePhone;
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if pill_button(ui, "⚙ Настройки", BTN_SECONDARY, TEXT_PRIMARY, 118.0, 34.0)
                            .clicked()
                        {
                            self.show_settings = !self.show_settings;
                        }
                    });
                });
            });

        // 1-Click Self-Update Bar
        if let Some(upd) = self.available_update.clone() {
            egui::TopBottomPanel::top("update_bar")
                .exact_height(46.0)
                .frame(
                    egui::Frame::new()
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, ACCENT))
                        .inner_margin(egui::Margin::symmetric(24, 0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        let label = if self.updating_now {
                            format!("Загрузка и установка обновления v{}...", upd.version)
                        } else if upd.notes.is_empty() {
                            format!("Доступно обновление NetNodus v{}", upd.version)
                        } else {
                            format!("Доступно обновление v{} — {}", upd.version, upd.notes)
                        };
                        ui.label(RichText::new(label).color(TEXT_PRIMARY).size(13.5).strong());
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            let btn_label = if self.updating_now { "Обновление..." } else { "Обновить" };
                            if pill_button(ui, btn_label, ACCENT, Color32::from_rgb(9, 19, 15), 120.0, 30.0)
                                .clicked()
                                && !self.updating_now
                            {
                                self.updating_now = true;
                                let dl = upd.download_url.clone();
                                thread::spawn(move || {
                                    let _ = updater::download_and_restart(&dl);
                                });
                            }
                        });
                    });
                });
        }

        // Settings Modal
        if self.show_settings {
            egui::Window::new("Настройки сервера")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .frame(
                    egui::Frame::new()
                        .fill(BG_CARD)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(16))
                        .inner_margin(22.0),
                )
                .show(ctx, |ui| {
                    ui.set_width(370.0);
                    ui.vertical_centered(|ui| {
                        ui.label(
                            RichText::new("Адрес сервера NetNodus")
                                .size(15.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("По умолчанию: ws://127.0.0.1:8080/ws")
                                .size(12.0)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(12.0);
                        centered_input_box(ui, &mut self.server_url, "ws://127.0.0.1:8080/ws", 46.0, 14.5);
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            let w = (ui.available_width() - 10.0) / 2.0;
                            if pill_button(ui, "Подключить", ACCENT, Color32::WHITE, w, 38.0)
                                .clicked()
                            {
                                let _ = self
                                    .cmd_tx
                                    .send(UiCommand::ConnectServer(self.server_url.clone()));
                                self.show_settings = false;
                            }
                            if pill_button(ui, "Закрыть", BTN_SECONDARY, TEXT_PRIMARY, w, 38.0)
                                .clicked()
                            {
                                self.show_settings = false;
                            }
                        });
                    });
                });
        }

        // Subtle Footer
        egui::TopBottomPanel::bottom("status_bar")
            .exact_height(34.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_APP)
                    .inner_margin(egui::Margin::symmetric(24, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if !self.last_error.is_empty() {
                        ui.label(RichText::new(&self.last_error).size(12.5).color(DANGER));
                    } else {
                        ui.label(RichText::new(&self.notice).size(12.5).color(TEXT_MUTED));
                    }
                });
            });

        // Sleek compact Incoming Connection toast pinned at the BOTTOM (above footer)
        if let Some(inc) = self.incoming.clone() {
            egui::TopBottomPanel::bottom("incoming_bar")
                .exact_height(64.0)
                .frame(
                    egui::Frame::new()
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.0_f32, ACCENT))
                        .inner_margin(egui::Margin::symmetric(24, 0)),
                )
                .show(ctx, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.label(
                            RichText::new("Входящее подключение:")
                                .size(14.5)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new(format!(
                                "{} ({}) • ID {}",
                                inc.from_name,
                                inc.from_platform,
                                format_id(&inc.from_id)
                            ))
                            .size(13.5)
                            .color(ACCENT),
                        );
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if pill_button(ui, "Отклонить", DANGER, Color32::WHITE, 108.0, 36.0)
                                .clicked()
                            {
                                let _ = self.cmd_tx.send(UiCommand::RespondIncoming {
                                    session_id: inc.session_id.clone(),
                                    peer_platform: inc.from_platform.clone(),
                                    accepted: false,
                                    fps: self.stream_fps,
                                    quality: self.jpeg_quality,
                                    max_width: self.max_stream_width,
                                });
                                self.incoming = None;
                            }
                            if pill_button(ui, "Принять", ACCENT, Color32::WHITE, 108.0, 36.0)
                                .clicked()
                            {
                                let _ = self.cmd_tx.send(UiCommand::RespondIncoming {
                                    session_id: inc.session_id.clone(),
                                    peer_platform: inc.from_platform.clone(),
                                    accepted: true,
                                    fps: self.stream_fps,
                                    quality: self.jpeg_quality,
                                    max_width: self.max_stream_width,
                                });
                            }
                        });
                    });
                });
        }

        if self.active_role == Some(Role::Client) {
            self.render_remote_viewer(ctx);
            return;
        }

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_APP).inner_margin(24.0))
            .show(ctx, |ui| {
                match self.active_tab {
                    ActiveTab::Access => self.render_access_tab(ui),
                    ActiveTab::LocatePhone => self.render_locate_tab(ui),
                }
            });
    }
}

impl NetNodusGui {
    fn render_access_tab(&mut self, ui: &mut egui::Ui) {
        ui.columns(2, |cols| {
            // LEFT CARD: THIS PC
            card_frame().show(&mut cols[0], |ui| {
                ui.set_min_height(280.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Ваш код доступа")
                            .size(17.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("Постоянный ID этого компьютера")
                            .size(12.5)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(20.0);

                    let display_id = if self.own_device_id.is_empty() {
                        "Ожидание сервера...".to_string()
                    } else {
                        format_id(&self.own_device_id)
                    };

                    // Mathematically centered box (same height 58.0 as right input!)
                    egui::Frame::new()
                        .fill(BG_INPUT)
                        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(0.0)
                        .show(ui, |ui| {
                            ui.allocate_ui_with_layout(
                                Vec2::new(ui.available_width(), 58.0),
                                Layout::centered_and_justified(Direction::LeftToRight),
                                |ui| {
                                    ui.label(
                                        RichText::new(&display_id)
                                            .size(if self.own_device_id.is_empty() {
                                                16.0
                                            } else {
                                                30.0
                                            })
                                            .strong()
                                            .color(if self.own_device_id.is_empty() {
                                                TEXT_MUTED
                                            } else {
                                                TEXT_PRIMARY
                                            })
                                            .monospace(),
                                    );
                                },
                            );
                        });

                    ui.add_space(22.0);

                    if self.active_role == Some(Role::Host) {
                        ui.label(
                            RichText::new("● Идёт онлайн-трансляция (60 FPS)")
                                .color(ACCENT)
                                .strong(),
                        );
                        ui.add_space(10.0);
                        if pill_button(ui, "Завершить сессию", DANGER, Color32::WHITE, 220.0, 42.0)
                            .clicked()
                        {
                            let _ = self.cmd_tx.send(UiCommand::DisconnectSession);
                        }
                    } else if !self.own_device_id.is_empty() {
                        if pill_button(ui, "Скопировать код", ACCENT, Color32::WHITE, 220.0, 42.0)
                            .clicked()
                        {
                            ui.ctx().copy_text(display_id);
                            self.notice = "Код скопирован в буфер обмена".into();
                        }
                    }

                    if !self.mac_address.is_empty() {
                        ui.add_space(18.0);
                        ui.label(
                            RichText::new(format!("MAC: {}", self.mac_address))
                                .size(11.5)
                                .color(TEXT_MUTED),
                        );
                    }
                });
            });

            // RIGHT CARD: CONNECT TO ANOTHER PC
            card_frame().show(&mut cols[1], |ui| {
                ui.set_min_height(280.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Подключиться к ПК")
                            .size(17.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("Введите 9-значный код другого компьютера")
                            .size(12.5)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(20.0);

                    // Mathematically centered input box (same height 58.0 as left code box!)
                    centered_input_box(ui, &mut self.target_code, "482 915 307", 58.0, 22.0);

                    ui.add_space(10.0);
                    if let Some(st) = &self.target_status {
                        let (txt, col) = if st.online {
                            (format!("● {} — Включён", st.device_name), ACCENT)
                        } else {
                            (format!("● {} — Выключен", st.device_name), WARNING)
                        };
                        ui.label(RichText::new(txt).size(13.0).color(col).strong());
                        ui.add_space(8.0);
                    } else {
                        ui.add_space(12.0);
                    }

                    if pill_button(
                        ui,
                        "Подключиться к экрану",
                        ACCENT,
                        Color32::WHITE,
                        240.0,
                        42.0,
                    )
                    .clicked()
                    {
                        let _ = self
                            .cmd_tx
                            .send(UiCommand::RequestConnect(self.target_code.clone()));
                    }

                    ui.add_space(10.0);
                    if pill_button(
                        ui,
                        "Проверить статус",
                        BTN_SECONDARY,
                        TEXT_PRIMARY,
                        240.0,
                        38.0,
                    )
                    .clicked()
                    {
                        let _ = self
                            .cmd_tx
                            .send(UiCommand::CheckStatus(self.target_code.clone()));
                    }
                });
            });
        });
    }

    fn render_locate_tab(&mut self, ui: &mut egui::Ui) {
        ui.vertical_centered(|ui| {
            ui.set_max_width(560.0);
            card_frame().show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new("Поиск телефона")
                            .size(18.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("Введите 9-значный ID телефона, указанный в приложении NetNodus")
                            .size(12.5)
                            .color(TEXT_MUTED),
                    );
                    ui.add_space(18.0);

                    centered_input_box(ui, &mut self.phone_code, "123 456 789", 54.0, 20.0);

                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        let w = (ui.available_width() - 12.0) / 2.0;
                        if pill_button(ui, "Найти устройство", ACCENT, Color32::WHITE, w, 42.0)
                            .clicked()
                        {
                            self.phone_location_error.clear();
                            let _ = self
                                .cmd_tx
                                .send(UiCommand::RequestLocation(self.phone_code.clone()));
                        }
                        if pill_button(
                            ui,
                            "Сигнал (0.1 сек)",
                            BTN_SECONDARY,
                            TEXT_PRIMARY,
                            w,
                            42.0,
                        )
                        .clicked()
                        {
                            let _ = self.cmd_tx.send(UiCommand::RingPhone {
                                target_id: self.phone_code.clone(),
                                duration_ms: 100,
                            });
                        }
                    });

                    if !self.phone_location_error.is_empty() {
                        ui.add_space(14.0);
                        ui.label(
                            RichText::new(&self.phone_location_error)
                                .size(13.0)
                                .color(WARNING),
                        );
                    }

                    if let Some(loc) = &self.phone_location {
                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new(format!(
                                "{}  •  Батарея {}%  •  Точность ±{:.0} м",
                                if loc.online { "● Телефон в сети" } else { "● Не в сети" },
                                loc.battery,
                                loc.accuracy
                            ))
                            .size(14.0)
                            .strong()
                            .color(if loc.online { ACCENT } else { WARNING }),
                        );
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new(format!("Координаты: {:.6}, {:.6}", loc.lat, loc.lng))
                                .size(13.5)
                                .color(TEXT_PRIMARY)
                                .monospace(),
                        );
                        ui.add_space(10.0);
                        let url = format!(
                            "https://www.openstreetmap.org/?mlat={}&mlon={}#map=16/{}/{}",
                            loc.lat, loc.lng, loc.lat, loc.lng
                        );
                        ui.hyperlink_to(
                            RichText::new("Открыть на карте OpenStreetMap →")
                                .size(14.0)
                                .color(ACCENT)
                                .strong(),
                            url,
                        );
                    }
                });
            });
        });
    }

    fn render_remote_viewer(&mut self, ctx: &egui::Context) {
        // PC -> PC Viewer: NO Shutdown/Restart buttons (power control is phone-only!)
        egui::TopBottomPanel::top("remote_controls")
            .exact_height(52.0)
            .frame(
                egui::Frame::new()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(16, 0)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    if pill_button(ui, "Отключиться", DANGER, Color32::WHITE, 120.0, 34.0).clicked()
                    {
                        let _ = self.cmd_tx.send(UiCommand::DisconnectSession);
                    }
                    ui.label(
                        RichText::new(format!(
                            "{}×{} • кадров: {}",
                            self.remote_size.0, self.remote_size.1, self.frames_count
                        ))
                        .size(13.0)
                        .color(TEXT_MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let send_clicked =
                            pill_button(ui, "Печать", ACCENT, Color32::WHITE, 90.0, 34.0).clicked();
                        let resp = ui.add_sized(
                            Vec2::new(260.0, 34.0),
                            egui::TextEdit::singleline(&mut self.remote_text_input)
                                .horizontal_align(Align::Center)
                                .vertical_align(Align::Center)
                                .hint_text("Ввести текст на удалённый ПК..."),
                        );
                        if (send_clicked
                            || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                            && !self.remote_text_input.is_empty()
                        {
                            let text = std::mem::take(&mut self.remote_text_input);
                            let _ = self
                                .cmd_tx
                                .send(UiCommand::SendInput(InputEvent::TextInput { text }));
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK))
            .show(ctx, |ui| {
                if let Some(tex) = &self.remote_texture {
                    // Exact aspect-preserving fit rect (excludes black letterbox bars!)
                    // so 2560x1600 <-> 1920x1080 or any other screen pair maps 1:1 pixel-accurately.
                    let avail_rect = ui.available_rect_before_wrap();
                    let tex_size = tex.size_vec2();
                    let scale = (avail_rect.width() / tex_size.x)
                        .min(avail_rect.height() / tex_size.y)
                        .max(0.01);
                    let display_size = Vec2::new(tex_size.x * scale, tex_size.y * scale);
                    let image_rect = egui::Rect::from_center_size(avail_rect.center(), display_size);

                    let resp = ui.allocate_rect(image_rect, egui::Sense::click_and_drag());
                    let painter = ui.painter_at(image_rect);
                    painter.image(
                        tex.id(),
                        image_rect,
                        egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
                        Color32::WHITE,
                    );

                    // Track pointer inside the exact image_rect
                    let pointer_pos = resp
                        .hover_pos()
                        .or_else(|| resp.interact_pointer_pos())
                        .filter(|p| image_rect.contains(*p));

                    if let Some(pos) = pointer_pos {
                        let x_norm =
                            ((pos.x - image_rect.left()) / image_rect.width()).clamp(0.0, 1.0);
                        let y_norm =
                            ((pos.y - image_rect.top()) / image_rect.height()).clamp(0.0, 1.0);

                        let moved_enough = match self.last_cursor_norm {
                            Some((lx, ly)) => (lx - x_norm).abs() > 0.0008 || (ly - y_norm).abs() > 0.0008,
                            None => true,
                        };
                        if moved_enough && self.last_move_sent.elapsed() >= Duration::from_millis(22) {
                            self.last_move_sent = Instant::now();
                            let _ = self.cmd_tx.send(UiCommand::SendInput(
                                InputEvent::MouseMoveAbsolute { x_norm, y_norm },
                            ));
                        }
                        self.last_cursor_norm = Some((x_norm, y_norm));

                        // Handle instant MouseDown / MouseUp (supports click, double-click, drag, right-click)
                        let (l_down, l_up, r_down, r_up, m_down, m_up, scroll_y) =
                            ui.input(|i| {
                                let mut ld = false;
                                let mut lu = false;
                                let mut rd = false;
                                let mut ru = false;
                                let mut md = false;
                                let mut mu = false;
                                for ev in &i.events {
                                    if let egui::Event::PointerButton {
                                        button, pressed, ..
                                    } = ev
                                    {
                                        match (button, *pressed) {
                                            (egui::PointerButton::Primary, true) => ld = true,
                                            (egui::PointerButton::Primary, false) => lu = true,
                                            (egui::PointerButton::Secondary, true) => rd = true,
                                            (egui::PointerButton::Secondary, false) => ru = true,
                                            (egui::PointerButton::Middle, true) => md = true,
                                            (egui::PointerButton::Middle, false) => mu = true,
                                            _ => {}
                                        }
                                    }
                                }
                                (ld, lu, rd, ru, md, mu, i.smooth_scroll_delta.y)
                            });

                        if l_down {
                            self.click_ripples.push((x_norm, y_norm, Instant::now()));
                            let _ = self.cmd_tx.send(UiCommand::SendInput(
                                InputEvent::MouseMoveAbsolute { x_norm, y_norm },
                            ));
                            let _ = self.cmd_tx.send(UiCommand::SendInput(InputEvent::MouseDown {
                                button: MouseButton::Left,
                            }));
                        }
                        if l_up {
                            let _ = self.cmd_tx.send(UiCommand::SendInput(InputEvent::MouseUp {
                                button: MouseButton::Left,
                            }));
                        }
                        if r_down {
                            self.click_ripples.push((x_norm, y_norm, Instant::now()));
                            let _ = self.cmd_tx.send(UiCommand::SendInput(
                                InputEvent::MouseMoveAbsolute { x_norm, y_norm },
                            ));
                            let _ = self.cmd_tx.send(UiCommand::SendInput(InputEvent::MouseDown {
                                button: MouseButton::Right,
                            }));
                        }
                        if r_up {
                            let _ = self.cmd_tx.send(UiCommand::SendInput(InputEvent::MouseUp {
                                button: MouseButton::Right,
                            }));
                        }
                        if m_down {
                            let _ = self.cmd_tx.send(UiCommand::SendInput(InputEvent::MouseDown {
                                button: MouseButton::Middle,
                            }));
                        }
                        if m_up {
                            let _ = self.cmd_tx.send(UiCommand::SendInput(InputEvent::MouseUp {
                                button: MouseButton::Middle,
                            }));
                        }
                        if scroll_y.abs() >= 1.0 {
                            let dy = (scroll_y / 40.0).round() as i32;
                            if dy != 0 {
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseScroll { dx: 0, dy },
                                ));
                            }
                        }

                        // Draw crisp emerald local pointer marker on the remote canvas
                        painter.circle_stroke(pos, 7.0, Stroke::new(1.8, ACCENT));
                        painter.circle_filled(pos, 2.5, Color32::WHITE);
                    }

                    // Draw animated click ripples so every click is immediately visible
                    self.click_ripples
                        .retain(|(_, _, t)| t.elapsed() < Duration::from_millis(320));
                    if !self.click_ripples.is_empty() {
                        for &(rx, ry, t) in &self.click_ripples {
                            let frac = (t.elapsed().as_secs_f32() / 0.32).clamp(0.0, 1.0);
                            let p = egui::pos2(
                                image_rect.left() + rx * image_rect.width(),
                                image_rect.top() + ry * image_rect.height(),
                            );
                            let alpha = ((1.0 - frac) * 210.0) as u8;
                            let radius = 6.0 + frac * 18.0;
                            painter.circle_stroke(
                                p,
                                radius,
                                Stroke::new(2.0, Color32::from_rgba_unmultiplied(16, 185, 129, alpha)),
                            );
                        }
                        ctx.request_repaint();
                    }
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("Ожидание видеопотока с удалённого ПК...")
                                .size(15.0)
                                .color(TEXT_MUTED),
                        );
                    });
                }
            });
    }
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(24.0)
}

/// Custom rounded input container with mathematically centered text (vertical & horizontal).
fn centered_input_box(
    ui: &mut egui::Ui,
    value: &mut String,
    hint: &str,
    height: f32,
    font_size: f32,
) {
    egui::Frame::new()
        .fill(BG_INPUT)
        .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(egui::Margin::symmetric(12, 0))
        .show(ui, |ui| {
            ui.allocate_ui_with_layout(
                Vec2::new(ui.available_width(), height),
                Layout::centered_and_justified(Direction::LeftToRight),
                |ui| {
                    ui.add(
                        egui::TextEdit::singleline(value)
                            .frame(false)
                            .font(egui::FontId::monospace(font_size))
                            .horizontal_align(Align::Center)
                            .vertical_align(Align::Center)
                            .hint_text(RichText::new(hint).color(TEXT_MUTED)),
                    );
                },
            );
        });
}

/// Clean button with strictly vertically & horizontally centered text and hand cursor.
fn pill_button(
    ui: &mut egui::Ui,
    label: &str,
    fill: Color32,
    text_color: Color32,
    width: f32,
    height: f32,
) -> egui::Response {
    let btn = egui::Button::new(RichText::new(label).size(14.0).strong().color(text_color))
        .fill(fill)
        .corner_radius(CornerRadius::same(10));
    ui.add_sized(Vec2::new(width, height), btn)
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn tab_button(ui: &mut egui::Ui, label: &str, active: bool, width: f32) -> egui::Response {
    let (fill, text_col) = if active {
        (ACCENT_SOFT, ACCENT)
    } else {
        (Color32::TRANSPARENT, TEXT_MUTED)
    };
    let mut btn = egui::Button::new(RichText::new(label).size(13.5).strong().color(text_col))
        .fill(fill)
        .corner_radius(CornerRadius::same(10));
    if active {
        btn = btn.stroke(Stroke::new(1.0_f32, ACCENT));
    } else {
        btn = btn.stroke(Stroke::NONE);
    }
    ui.add_sized(Vec2::new(width, 34.0), btn)
        .on_hover_cursor(CursorIcon::PointingHand)
}

fn spawn_backend_thread(
    config: AppConfig,
    cmd_rx: Receiver<UiCommand>,
    evt_tx: Sender<BackendEvent>,
    ctx: egui::Context,
) {
    thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("tokio runtime");
        rt.block_on(async move {
            let identity_store = IdentityStore::new(config.identity_file.clone());
            let mut client: Option<SignalingClient> = None;
            let mut active_session: Option<ActiveSession> = None;
            let mut host_peer_is_mobile = false;
            let mut current_url = config.server_ws_url.clone();
            let mut last_reconnect = std::time::Instant::now() - std::time::Duration::from_secs(10);

            let emit = |evt: BackendEvent| {
                let _ = evt_tx.send(evt);
                ctx.request_repaint();
            };

            loop {
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        UiCommand::ConnectServer(url) => {
                            current_url = url;
                            if let Some(mut s) = active_session.take() {
                                s.stop();
                            }
                            host_peer_is_mobile = false;
                            last_reconnect = std::time::Instant::now();
                            client = try_connect_and_register(
                                &current_url,
                                &config,
                                &identity_store,
                                &emit,
                            )
                            .await;
                        }
                        UiCommand::CheckStatus(code) => {
                            let target = normalize_id(&code);
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::DEVICE_STATUS_REQUEST,
                                    &DeviceStatusRequest { target_id: target },
                                ) {
                                    let _ = c.send(env);
                                }
                            }
                        }
                        UiCommand::RequestConnect(code) => {
                            let target = normalize_id(&code);
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::CONNECT_REQUEST,
                                    &ConnectRequest {
                                        target_id: target,
                                        password: String::new(),
                                    },
                                ) {
                                    let _ = c.send(env);
                                    emit(BackendEvent::Notice(
                                        "Запрос отправлен — ждём подтверждения...".into(),
                                    ));
                                }
                            }
                        }
                        UiCommand::RespondIncoming {
                            session_id,
                            peer_platform,
                            accepted,
                            fps,
                            quality,
                            max_width,
                        } => {
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::CONNECT_RESPONSE,
                                    &ConnectResponse {
                                        session_id: session_id.clone(),
                                        accepted,
                                        reason: if accepted {
                                            String::new()
                                        } else {
                                            "rejected_by_user".into()
                                        },
                                    },
                                ) {
                                    let _ = c.send(env);
                                }
                                if accepted {
                                    let p = peer_platform.to_lowercase();
                                    host_peer_is_mobile = p == "android" || p == "ios";
                                    let sender = c.sender();
                                    active_session = Some(ActiveSession::start_host(
                                        session_id.clone(),
                                        fps,
                                        quality,
                                        max_width,
                                        move |e| sender.send_frame(e),
                                    ));
                                    emit(BackendEvent::SessionAccepted {
                                        session_id,
                                        role: Role::Host,
                                    });
                                }
                            }
                        }
                        UiCommand::DisconnectSession => {
                            if let Some(mut s) = active_session.take() {
                                let sid = s.id.clone();
                                s.stop();
                                host_peer_is_mobile = false;
                                if let Some(c) = &client {
                                    if let Ok(env) = Envelope::new(
                                        msg_type::DISCONNECT,
                                        &DisconnectMessage {
                                            session_id: sid,
                                            reason: "user_closed".into(),
                                        },
                                    ) {
                                        let _ = c.send(env);
                                    }
                                }
                                emit(BackendEvent::SessionEnded("user_closed".into()));
                            }
                        }
                        UiCommand::SendInput(ev) => {
                            if let (Some(c), Some(sess)) = (&client, &active_session) {
                                if let Ok(data) = serde_json::to_value(&ev) {
                                    let sig = SignalMessage {
                                        session_id: sess.id.clone(),
                                        signal_type: "input".into(),
                                        data,
                                    };
                                    if let Ok(env) = Envelope::new(msg_type::SIGNAL, &sig) {
                                        let _ = c.send(env);
                                    }
                                }
                            }
                        }
                        UiCommand::RequestLocation(code) => {
                            let target = normalize_id(&code);
                            if target.len() != 9 {
                                emit(BackendEvent::LocationError(
                                    "Введите 9-значный ID телефона".into(),
                                ));
                                continue;
                            }
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::LOCATION_REQUEST,
                                    &LocationRequest { target_id: target },
                                ) {
                                    let _ = c.send(env);
                                }
                            } else {
                                emit(BackendEvent::LocationError("Нет связи с сервером".into()));
                            }
                        }
                        UiCommand::RingPhone {
                            target_id,
                            duration_ms,
                        } => {
                            let target = normalize_id(&target_id);
                            if target.len() != 9 {
                                emit(BackendEvent::LocationError(
                                    "Введите 9-значный ID телефона".into(),
                                ));
                                continue;
                            }
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::RING_REQUEST,
                                    &RingRequest {
                                        target_id: target,
                                        duration_ms,
                                    },
                                ) {
                                    let _ = c.send(env);
                                    emit(BackendEvent::Notice(
                                        "Звуковой сигнал (0.1 сек) отправлен на телефон".into(),
                                    ));
                                }
                            }
                        }
                    }
                }

                if let Some(c) = client.as_mut() {
                    match tokio::time::timeout(std::time::Duration::from_millis(12), c.recv()).await
                    {
                        Ok(Some(env)) => {
                            handle_ws_event(
                                env,
                                c,
                                &config,
                                &identity_store,
                                &mut active_session,
                                host_peer_is_mobile,
                                &emit,
                            );
                        }
                        Ok(None) => {
                            client = None;
                            host_peer_is_mobile = false;
                            if let Some(mut s) = active_session.take() {
                                s.stop();
                            }
                            emit(BackendEvent::ServerConnected(false));
                        }
                        Err(_) => {}
                    }
                } else {
                    if last_reconnect.elapsed() >= std::time::Duration::from_secs(3) {
                        last_reconnect = std::time::Instant::now();
                        client = try_connect_and_register(
                            &current_url,
                            &config,
                            &identity_store,
                            &emit,
                        )
                        .await;
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }
        });
    });
}

async fn try_connect_and_register(
    url: &str,
    config: &AppConfig,
    identity_store: &IdentityStore,
    emit: &dyn Fn(BackendEvent),
) -> Option<SignalingClient> {
    match SignalingClient::connect(url).await {
        Ok(c) => {
            emit(BackendEvent::ServerConnected(true));
            let saved = identity_store.load().ok().flatten();
            let req = RegisterRequest {
                device_id: saved.as_ref().map(|i| i.device_id.clone()),
                device_secret: saved.as_ref().map(|i| i.device_secret.clone()),
                hardware_id: Some(config.hardware_id.clone()),
                device_name: config.device_name.clone(),
                platform: std::env::consts::OS.to_string(),
                mac_address: (!config.mac_address.is_empty()).then(|| config.mac_address.clone()),
            };
            if let Ok(env) = Envelope::new(msg_type::REGISTER, &req) {
                let _ = c.send(env);
            }
            Some(c)
        }
        Err(e) => {
            emit(BackendEvent::ServerConnected(false));
            emit(BackendEvent::Error(format!(
                "Нет подключения к серверу ({url}): {e}"
            )));
            None
        }
    }
}

fn handle_ws_event(
    env: Envelope,
    client: &SignalingClient,
    config: &AppConfig,
    identity_store: &IdentityStore,
    active_session: &mut Option<ActiveSession>,
    host_peer_is_mobile: bool,
    emit: &dyn Fn(BackendEvent),
) {
    match env.msg_type.as_str() {
        msg_type::REGISTERED => {
            if let Some(p) = env.payload {
                if let Ok(reg) = serde_json::from_value::<RegisteredResponse>(p) {
                    let id = DeviceIdentity {
                        device_id: reg.device_id.clone(),
                        device_secret: reg.device_secret,
                    };
                    if let Err(e) = identity_store.save(&id) {
                        error!("save identity failed: {e}");
                    }
                    emit(BackendEvent::Registered(reg.device_id));
                }
            }
        }
        msg_type::DEVICE_STATUS => {
            if let Some(p) = env.payload {
                if let Ok(st) = serde_json::from_value::<DeviceStatusResponse>(p) {
                    emit(BackendEvent::DeviceStatus(st));
                }
            }
        }
        msg_type::INCOMING_CONNECTION => {
            if let Some(p) = env.payload {
                if let Ok(inc) = serde_json::from_value::<IncomingConnection>(p) {
                    emit(BackendEvent::Incoming(inc));
                }
            }
        }
        msg_type::CONNECT_RESPONSE => {
            if let Some(p) = env.payload {
                if let Ok(resp) = serde_json::from_value::<ConnectResponse>(p) {
                    if resp.accepted {
                        *active_session = Some(ActiveSession::start_client(resp.session_id.clone()));
                        emit(BackendEvent::SessionAccepted {
                            session_id: resp.session_id,
                            role: Role::Client,
                        });
                    } else {
                        emit(BackendEvent::SessionRejected(resp.reason));
                    }
                }
            }
        }
        msg_type::SIGNAL => {
            if let Some(p) = env.payload {
                if let Ok(sig) = serde_json::from_value::<SignalMessage>(p) {
                    match sig.signal_type.as_str() {
                        "frame" => {
                            if let Ok(pkt) = serde_json::from_value::<FramePacket>(sig.data) {
                                if let Ok(bytes) = BASE64.decode(&pkt.jpeg_b64) {
                                    if let Ok(dyn_img) = image::load_from_memory(&bytes) {
                                        let rgba = dyn_img.to_rgba8();
                                        let (w, h) = rgba.dimensions();
                                        emit(BackendEvent::RemoteFrame {
                                            width: w as usize,
                                            height: h as usize,
                                            rgba: rgba.into_raw(),
                                        });
                                    }
                                }
                            }
                        }
                        "input" => {
                            if let Some(sess) = active_session.as_ref() {
                                if sess.role == Role::Host {
                                    if let Ok(ev) = serde_json::from_value::<InputEvent>(sig.data) {
                                        if let Err(e) = sess.apply_input(ev) {
                                            warn!("Input injection failed: {e}");
                                        }
                                    }
                                }
                            }
                        }
                        "power" => {
                            // Security rule: remote shutdown/restart is ONLY permitted from a mobile phone, never from another PC!
                            if let Some(sess) = active_session.as_ref() {
                                if sess.role == Role::Host && host_peer_is_mobile {
                                    if let Ok(cmd) = serde_json::from_value::<PowerCommand>(sig.data)
                                    {
                                        if let Err(e) = power::execute(cmd.action) {
                                            warn!("Power command failed: {e}");
                                        }
                                    }
                                } else {
                                    warn!("Blocked power command from non-mobile peer");
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
        }
        msg_type::DISCONNECT => {
            if let Some(p) = env.payload {
                if let Ok(disc) = serde_json::from_value::<DisconnectMessage>(p) {
                    if let Some(mut s) = active_session.take() {
                        s.stop();
                    }
                    emit(BackendEvent::SessionEnded(disc.reason));
                }
            }
        }
        msg_type::LOCATION_RESPONSE => {
            if let Some(p) = env.payload {
                if let Ok(loc) = serde_json::from_value::<LocationResponse>(p) {
                    emit(BackendEvent::Location(loc));
                }
            }
        }
        msg_type::POWER_COMMAND => {
            // Direct power command from mobile HomeScreen (only allowed from android/ios!)
            if let Some(p) = env.payload {
                if let Ok(cmd) = serde_json::from_value::<PowerCommandMessage>(p) {
                    let plat = cmd.from_platform.to_lowercase();
                    if plat == "android" || plat == "ios" {
                        let action = match cmd.action.as_str() {
                            "shutdown" => Some(PowerAction::Shutdown),
                            "restart" => Some(PowerAction::Restart),
                            "sleep" => Some(PowerAction::Sleep),
                            _ => None,
                        };
                        if let Some(act) = action {
                            emit(BackendEvent::Notice(format!(
                                "Получена команда питания ({:?}) с телефона {}",
                                act,
                                format_id(&cmd.from_id)
                            )));
                            if let Err(e) = power::execute(act) {
                                warn!("Power command failed: {e}");
                            }
                        }
                    }
                }
            }
        }
        msg_type::ERROR => {
            if let Some(p) = env.payload {
                if let Ok(err) = serde_json::from_value::<ErrorMessage>(p) {
                    if err.code == "device_not_found" && active_session.is_none() {
                        let req = RegisterRequest {
                            device_id: None,
                            device_secret: None,
                            hardware_id: Some(config.hardware_id.clone()),
                            device_name: config.device_name.clone(),
                            platform: std::env::consts::OS.to_string(),
                            mac_address: (!config.mac_address.is_empty())
                                .then(|| config.mac_address.clone()),
                        };
                        if let Ok(env) = Envelope::new(msg_type::REGISTER, &req) {
                            let _ = client.send(env);
                            return;
                        }
                    }
                    if err.code == "no_location" {
                        emit(BackendEvent::LocationError(
                            "Координаты ещё не поступили с телефона — откройте NetNodus на телефоне и разрешите геолокацию.".into(),
                        ));
                        return;
                    }
                    emit(BackendEvent::Error(format!("{}: {}", err.code, err.message)));
                }
            }
        }
        _ => {}
    }
}

fn phone_id_file_path() -> std::path::PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        std::path::PathBuf::from(appdata)
            .join("NetNodus")
            .join("last_phone.txt")
    } else {
        std::path::PathBuf::from("data/last_phone.txt")
    }
}

fn load_saved_phone_id() -> String {
    std::fs::read_to_string(phone_id_file_path())
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

fn save_phone_id(id: &str) {
    let path = phone_id_file_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, id.trim());
}
