use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use eframe::egui::{self, Color32, ColorImage, CornerRadius, RichText, Stroke, TextureHandle, Vec2};
use tracing::{error, warn};

use crate::config::AppConfig;
use crate::error::AppError;
use crate::identity::{format_id, normalize_id, DeviceIdentity, IdentityStore};
use crate::input::{InputEvent, MouseButton};
use crate::network::protocol::{
    msg_type, ConnectRequest, ConnectResponse, DeviceStatusRequest, DeviceStatusResponse,
    DisconnectMessage, Envelope, ErrorMessage, IncomingConnection, LocationRequest,
    LocationResponse, RegisterRequest, RegisteredResponse, SignalMessage, WolInfo, WolRequest,
};
use crate::network::signaling::SignalingClient;
use crate::power::{self, PowerAction, PowerCommand};
use crate::session::{ActiveSession, FramePacket, Role};
use crate::wol;

const BG_DEEP: Color32 = Color32::from_rgb(6, 10, 8);
const BG_CARD: Color32 = Color32::from_rgb(16, 26, 21);
const BG_SURFACE: Color32 = Color32::from_rgb(11, 18, 15);
const NEON_GREEN: Color32 = Color32::from_rgb(0, 255, 136);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(232, 255, 242);
const TEXT_DIM: Color32 = Color32::from_rgb(127, 166, 146);
const DANGER: Color32 = Color32::from_rgb(255, 77, 109);
const WARNING: Color32 = Color32::from_rgb(255, 183, 3);

enum UiCommand {
    ConnectServer(String),
    CheckStatus(String),
    RequestConnect(String),
    RespondIncoming {
        session_id: String,
        accepted: bool,
        fps: u8,
        quality: u8,
        max_width: u32,
    },
    DisconnectSession,
    SendInput(InputEvent),
    SendPower(PowerAction),
    RequestLocation(String),
    RequestWol(String),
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
    Notice(String),
    Error(String),
}

pub fn run(config: AppConfig) -> Result<(), AppError> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("NetNodus — Удалённый доступ")
            .with_inner_size([960.0, 660.0])
            .with_min_inner_size([760.0, 520.0]),
        ..Default::default()
    };

    eframe::run_native(
        "NetNodus",
        options,
        Box::new(move |cc| {
            apply_neon_theme(&cc.egui_ctx);
            Ok(Box::new(NetNodusGui::new(config, cc.egui_ctx.clone())))
        }),
    )
    .map_err(|e| AppError::Input(format!("GUI error: {e}")))
}

fn apply_neon_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.window_fill = BG_DEEP;
    visuals.panel_fill = BG_DEEP;
    visuals.extreme_bg_color = BG_SURFACE;
    visuals.widgets.noninteractive.bg_fill = BG_CARD;
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = BG_SURFACE;
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(20, 42, 32);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, NEON_GREEN);
    visuals.widgets.active.bg_fill = NEON_GREEN;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, BG_DEEP);
    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(0, 255, 136, 70);
    visuals.selection.stroke = Stroke::new(1.2_f32, NEON_GREEN);
    ctx.set_visuals(visuals);
}

struct NetNodusGui {
    cmd_tx: Sender<UiCommand>,
    evt_rx: Receiver<BackendEvent>,

    server_url: String,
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

    incoming: Option<IncomingConnection>,
    active_role: Option<Role>,
    active_session_id: Option<String>,

    remote_texture: Option<TextureHandle>,
    remote_size: (usize, usize),
    remote_text_input: String,
    frames_count: u64,

    notice: String,
    last_error: String,
}

impl NetNodusGui {
    fn new(config: AppConfig, ctx: egui::Context) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<UiCommand>();
        let (evt_tx, evt_rx) = mpsc::channel::<BackendEvent>();

        let server_url = config.server_ws_url.clone();
        let mac_address = config.mac_address.clone();
        let stream_fps = config.stream_fps;
        let max_stream_width = config.max_stream_width;
        let jpeg_quality = config.jpeg_quality;

        spawn_backend_thread(config, cmd_rx, evt_tx, ctx);

        // Auto-connect to server on startup.
        let _ = cmd_tx.send(UiCommand::ConnectServer(server_url.clone()));

        Self {
            cmd_tx,
            evt_rx,
            server_url,
            server_connected: false,
            own_device_id: String::new(),
            mac_address,
            stream_fps,
            max_stream_width,
            jpeg_quality,
            target_code: String::new(),
            target_status: None,
            phone_code: String::new(),
            phone_location: None,
            incoming: None,
            active_role: None,
            active_session_id: None,
            remote_texture: None,
            remote_size: (0, 0),
            remote_text_input: String::new(),
            frames_count: 0,
            notice: "Подключение к серверу...".into(),
            last_error: String::new(),
        }
    }

    fn drain_events(&mut self, ctx: &egui::Context) {
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                BackendEvent::ServerConnected(ok) => {
                    self.server_connected = ok;
                    if !ok {
                        self.active_role = None;
                        self.active_session_id = None;
                        self.incoming = None;
                        self.notice = "Нет подключения к серверу".into();
                    }
                }
                BackendEvent::Registered(id) => {
                    self.own_device_id = id;
                    self.last_error.clear();
                    self.notice = "ПК в сети и готов к подключению".into();
                }
                BackendEvent::DeviceStatus(st) => {
                    self.last_error.clear();
                    self.target_status = Some(st);
                }
                BackendEvent::Incoming(inc) => {
                    self.incoming = Some(inc);
                    self.notice = "Входящий запрос на подключение!".into();
                }
                BackendEvent::SessionAccepted { session_id, role } => {
                    self.incoming = None;
                    self.active_session_id = Some(session_id);
                    self.active_role = Some(role);
                    self.frames_count = 0;
                    self.last_error.clear();
                    self.notice = match role {
                        Role::Host => format!(
                            "Идёт онлайн-трансляция экрана ({} FPS)",
                            self.stream_fps
                        ),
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
                    self.frames_count += 1;
                }
                BackendEvent::Location(loc) => {
                    self.last_error.clear();
                    self.phone_location = Some(loc);
                }
                BackendEvent::Notice(msg) => {
                    self.notice = msg;
                    self.last_error.clear();
                }
                BackendEvent::Error(err) => {
                    self.last_error = err;
                }
            }
        }
    }
}

impl eframe::App for NetNodusGui {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.drain_events(ctx);

        // Top Bar
        egui::TopBottomPanel::top("top_bar")
            .frame(egui::Frame::new().fill(BG_SURFACE).inner_margin(12.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("NetNodus")
                            .size(22.0)
                            .strong()
                            .color(NEON_GREEN),
                    );
                    ui.add_space(10.0);
                    let dot_color = if self.server_connected {
                        NEON_GREEN
                    } else {
                        DANGER
                    };
                    ui.label(
                        RichText::new(if self.server_connected {
                            "● Сервер онлайн"
                        } else {
                            "● Сервер оффлайн"
                        })
                        .color(dot_color)
                        .strong(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Подключить").clicked() {
                            let _ = self
                                .cmd_tx
                                .send(UiCommand::ConnectServer(self.server_url.clone()));
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.server_url)
                                .desired_width(240.0)
                                .hint_text("ws://127.0.0.1:8080/ws"),
                        );
                        ui.label(RichText::new("Сервер:").color(TEXT_DIM));
                    });
                });
            });

        // Bottom Status Bar
        egui::TopBottomPanel::bottom("status_bar")
            .frame(egui::Frame::new().fill(BG_SURFACE).inner_margin(8.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if !self.last_error.is_empty() {
                        ui.label(RichText::new(&self.last_error).color(DANGER).strong());
                    } else {
                        ui.label(RichText::new(&self.notice).color(NEON_GREEN));
                    }
                });
            });

        // If connected as Client to another PC -> Full live remote desktop view!
        if self.active_role == Some(Role::Client) {
            self.render_remote_viewer(ctx);
            return;
        }

        // Main Dashboard
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_DEEP).inner_margin(18.0))
            .show(ctx, |ui| {
                // Incoming connection banner
                if let Some(inc) = self.incoming.clone() {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(14, 40, 28))
                        .stroke(Stroke::new(2.0, NEON_GREEN))
                        .corner_radius(CornerRadius::same(14))
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("⚡ Входящее подключение!")
                                            .size(17.0)
                                            .strong()
                                            .color(NEON_GREEN),
                                    );
                                    ui.label(format!(
                                        "{} ({}) • ID: {}",
                                        inc.from_name,
                                        inc.from_platform,
                                        format_id(&inc.from_id)
                                    ));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Отклонить").color(TEXT_PRIMARY),
                                                )
                                                .fill(DANGER),
                                            )
                                            .clicked()
                                        {
                                            let _ = self.cmd_tx.send(UiCommand::RespondIncoming {
                                                session_id: inc.session_id.clone(),
                                                accepted: false,
                                                fps: self.stream_fps,
                                                quality: self.jpeg_quality,
                                                max_width: self.max_stream_width,
                                            });
                                            self.incoming = None;
                                        }
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Принять")
                                                        .strong()
                                                        .color(BG_DEEP),
                                                )
                                                .fill(NEON_GREEN),
                                            )
                                            .clicked()
                                        {
                                            let _ = self.cmd_tx.send(UiCommand::RespondIncoming {
                                                session_id: inc.session_id.clone(),
                                                accepted: true,
                                                fps: self.stream_fps,
                                                quality: self.jpeg_quality,
                                                max_width: self.max_stream_width,
                                            });
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(14.0);
                }

                ui.columns(2, |cols| {
                    // Left column: THIS PC (Host)
                    card_frame().show(&mut cols[0], |ui| {
                        ui.label(RichText::new("Этот ПК (Ваш код)").size(18.0).strong());
                        ui.label(
                            RichText::new("Постоянный код, привязанный к железу этого ПК")
                                .size(12.0)
                                .color(TEXT_DIM),
                        );
                        ui.add_space(12.0);

                        let display_id = if self.own_device_id.is_empty() {
                            "--- --- ---".to_string()
                        } else {
                            format_id(&self.own_device_id)
                        };

                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(&display_id)
                                    .size(34.0)
                                    .strong()
                                    .color(NEON_GREEN)
                                    .monospace(),
                            );
                            if !self.own_device_id.is_empty() && ui.button("Копировать").clicked() {
                                ui.ctx().copy_text(display_id);
                                self.notice = "Код скопирован в буфер обмена".into();
                            }
                        });

                        if !self.mac_address.is_empty() {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format!("MAC (WoL): {}", self.mac_address))
                                    .size(12.0)
                                    .color(TEXT_DIM),
                            );
                        }

                        ui.add_space(16.0);
                        ui.separator();
                        ui.add_space(10.0);

                        ui.label(RichText::new("Настройки онлайн-видео").strong());
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label("FPS:");
                            for fps in [15u8, 25, 30] {
                                ui.selectable_value(&mut self.stream_fps, fps, format!("{fps}"));
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label("Разрешение:");
                            ui.selectable_value(&mut self.max_stream_width, 1280, "720p (плавно)");
                            ui.selectable_value(&mut self.max_stream_width, 1920, "1080p (чётко)");
                        });

                        if self.active_role == Some(Role::Host) {
                            ui.add_space(14.0);
                            ui.label(
                                RichText::new("● Идёт активная трансляция экрана")
                                    .color(NEON_GREEN)
                                    .strong(),
                            );
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Завершить сессию").color(TEXT_PRIMARY),
                                    )
                                    .fill(DANGER),
                                )
                                .clicked()
                            {
                                let _ = self.cmd_tx.send(UiCommand::DisconnectSession);
                            }
                        }
                    });

                    // Right column: Connect to another PC + Locate Phone
                    cols[1].vertical(|ui| {
                        card_frame().show(ui, |ui| {
                            ui.label(
                                RichText::new("Подключиться к другому ПК")
                                    .size(18.0)
                                    .strong(),
                            );
                            ui.label(
                                RichText::new("Введите 9-значный код друга или второго ПК")
                                    .size(12.0)
                                    .color(TEXT_DIM),
                            );
                            ui.add_space(10.0);

                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.target_code)
                                        .hint_text("482 915 307")
                                        .desired_width(180.0),
                                );
                                if ui.button("Статус").clicked() {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::CheckStatus(self.target_code.clone()));
                                }
                            });

                            if let Some(st) = &self.target_status {
                                ui.add_space(8.0);
                                let (txt, col) = if st.online {
                                    (format!("● {} — ВКЛЮЧЁН", st.device_name), NEON_GREEN)
                                } else {
                                    (format!("● {} — ВЫКЛЮЧЕН", st.device_name), WARNING)
                                };
                                ui.label(RichText::new(txt).color(col).strong());
                            }

                            ui.add_space(10.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Подключиться к экрану")
                                                .strong()
                                                .color(BG_DEEP),
                                        )
                                        .fill(NEON_GREEN),
                                    )
                                    .clicked()
                                {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::RequestConnect(self.target_code.clone()));
                                }
                                if ui.button("⚡ Включить (WoL)").clicked() {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::RequestWol(self.target_code.clone()));
                                }
                            });
                        });

                        ui.add_space(14.0);

                        card_frame().show(ui, |ui| {
                            ui.label(RichText::new("Найти телефон").size(17.0).strong());
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.phone_code)
                                        .hint_text("9-значный ID телефона")
                                        .desired_width(180.0),
                                );
                                if ui.button("Найти").clicked() {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::RequestLocation(self.phone_code.clone()));
                                }
                            });
                            if let Some(loc) = &self.phone_location {
                                ui.add_space(8.0);
                                ui.label(format!(
                                    "Онлайн: {} | Батарея: {}% | Точность: ±{:.0}м",
                                    if loc.online { "Да" } else { "Нет" },
                                    loc.battery,
                                    loc.accuracy
                                ));
                                ui.label(
                                    RichText::new(format!(
                                        "Координаты: {:.6}, {:.6}",
                                        loc.lat, loc.lng
                                    ))
                                    .color(NEON_GREEN),
                                );
                                let url = format!(
                                    "https://www.openstreetmap.org/?mlat={}&mlon={}#map=16/{}/{}",
                                    loc.lat, loc.lng, loc.lat, loc.lng
                                );
                                ui.hyperlink_to("Открыть на карте (OpenStreetMap)", url);
                            }
                        });
                    });
                });
            });
    }
}

impl NetNodusGui {
    fn render_remote_viewer(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("remote_controls")
            .frame(egui::Frame::new().fill(BG_CARD).inner_margin(8.0))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("✕ Отключиться").color(TEXT_PRIMARY))
                                .fill(DANGER),
                        )
                        .clicked()
                    {
                        let _ = self.cmd_tx.send(UiCommand::DisconnectSession);
                    }
                    ui.label(
                        RichText::new(format!(
                            "Видео: {}×{} • кадров: {}",
                            self.remote_size.0, self.remote_size.1, self.frames_count
                        ))
                        .color(NEON_GREEN),
                    );
                    ui.separator();
                    let resp = ui.add(
                        egui::TextEdit::singleline(&mut self.remote_text_input)
                            .hint_text("Ввести текст на удалённый ПК...")
                            .desired_width(220.0),
                    );
                    if (ui.button("Печать").clicked()
                        || (resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))))
                        && !self.remote_text_input.is_empty()
                    {
                        let text = std::mem::take(&mut self.remote_text_input);
                        let _ = self
                            .cmd_tx
                            .send(UiCommand::SendInput(InputEvent::TextInput { text }));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Выключить ПК").clicked() {
                            let _ = self.cmd_tx.send(UiCommand::SendPower(PowerAction::Shutdown));
                        }
                        if ui.button("Перезагрузить").clicked() {
                            let _ = self.cmd_tx.send(UiCommand::SendPower(PowerAction::Restart));
                        }
                    });
                });
            });

        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(Color32::BLACK))
            .show(ctx, |ui| {
                if let Some(tex) = &self.remote_texture {
                    let avail = ui.available_size();
                    let tex_size = tex.size_vec2();
                    let scale = (avail.x / tex_size.x).min(avail.y / tex_size.y);
                    let display_size = Vec2::new(tex_size.x * scale, tex_size.y * scale);

                    ui.centered_and_justified(|ui| {
                        let resp = ui.add(
                            egui::Image::new((tex.id(), display_size))
                                .sense(egui::Sense::click_and_drag()),
                        );
                        let rect = resp.rect;
                        if let Some(pos) = resp.interact_pointer_pos() {
                            let x_norm = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0);
                            let y_norm = ((pos.y - rect.top()) / rect.height()).clamp(0.0, 1.0);

                            if resp.double_clicked() {
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseMoveAbsolute { x_norm, y_norm },
                                ));
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseDoubleClick {
                                        button: MouseButton::Left,
                                    },
                                ));
                            } else if resp.clicked() {
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseMoveAbsolute { x_norm, y_norm },
                                ));
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseClick {
                                        button: MouseButton::Left,
                                    },
                                ));
                            } else if resp.secondary_clicked() {
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseMoveAbsolute { x_norm, y_norm },
                                ));
                                let _ = self.cmd_tx.send(UiCommand::SendInput(
                                    InputEvent::MouseClick {
                                        button: MouseButton::Right,
                                    },
                                ));
                            }
                        }
                    });
                } else {
                    ui.centered_and_justified(|ui| {
                        ui.label(
                            RichText::new("Ожидание онлайн-видеопотока с удалённого ПК...")
                                .size(16.0)
                                .color(TEXT_DIM),
                        );
                    });
                }
            });
    }
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(BG_CARD)
        .stroke(Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(0, 255, 136, 55),
        ))
        .corner_radius(CornerRadius::same(16))
        .inner_margin(16.0)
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

            let emit = |evt: BackendEvent| {
                let _ = evt_tx.send(evt);
                ctx.request_repaint();
            };

            loop {
                // Drain UI commands non-blockingly.
                while let Ok(cmd) = cmd_rx.try_recv() {
                    match cmd {
                        UiCommand::ConnectServer(url) => {
                            if let Some(mut s) = active_session.take() {
                                s.stop();
                            }
                            client = None;
                            match SignalingClient::connect(&url).await {
                                Ok(c) => {
                                    emit(BackendEvent::ServerConnected(true));
                                    let saved = identity_store.load().ok().flatten();
                                    let req = RegisterRequest {
                                        device_id: saved.as_ref().map(|i| i.device_id.clone()),
                                        device_secret: saved
                                            .as_ref()
                                            .map(|i| i.device_secret.clone()),
                                        hardware_id: Some(config.hardware_id.clone()),
                                        device_name: config.device_name.clone(),
                                        platform: std::env::consts::OS.to_string(),
                                        mac_address: (!config.mac_address.is_empty())
                                            .then(|| config.mac_address.clone()),
                                    };
                                    if let Ok(env) = Envelope::new(msg_type::REGISTER, &req) {
                                        let _ = c.send(env);
                                    }
                                    client = Some(c);
                                }
                                Err(e) => {
                                    emit(BackendEvent::ServerConnected(false));
                                    emit(BackendEvent::Error(format!(
                                        "Ошибка подключения к серверу: {e}"
                                    )));
                                }
                            }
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
                                    let sender = c.sender();
                                    active_session = Some(ActiveSession::start_host(
                                        session_id.clone(),
                                        fps,
                                        quality,
                                        max_width,
                                        move |e| sender.send(e),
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
                        UiCommand::SendPower(action) => {
                            if let (Some(c), Some(sess)) = (&client, &active_session) {
                                if let Ok(data) = serde_json::to_value(&PowerCommand { action }) {
                                    let sig = SignalMessage {
                                        session_id: sess.id.clone(),
                                        signal_type: "power".into(),
                                        data,
                                    };
                                    if let Ok(env) = Envelope::new(msg_type::SIGNAL, &sig) {
                                        let _ = c.send(env);
                                        emit(BackendEvent::Notice(format!(
                                            "Команда питания ({action:?}) отправлена"
                                        )));
                                    }
                                }
                            }
                        }
                        UiCommand::RequestLocation(code) => {
                            let target = normalize_id(&code);
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::LOCATION_REQUEST,
                                    &LocationRequest { target_id: target },
                                ) {
                                    let _ = c.send(env);
                                }
                            }
                        }
                        UiCommand::RequestWol(code) => {
                            let target = normalize_id(&code);
                            if let Some(c) = &client {
                                if let Ok(env) = Envelope::new(
                                    msg_type::WOL_REQUEST,
                                    &WolRequest { target_id: target },
                                ) {
                                    let _ = c.send(env);
                                }
                            }
                        }
                    }
                }

                // Poll incoming WebSocket messages with a short timeout so UI commands stay instant.
                if let Some(c) = client.as_mut() {
                    match tokio::time::timeout(
                        std::time::Duration::from_millis(15),
                        c.recv(),
                    )
                    .await
                    {
                        Ok(Some(env)) => {
                            handle_ws_event(env, &identity_store, &mut active_session, &emit);
                        }
                        Ok(None) => {
                            client = None;
                            if let Some(mut s) = active_session.take() {
                                s.stop();
                            }
                            emit(BackendEvent::ServerConnected(false));
                        }
                        Err(_) => {}
                    }
                } else {
                    tokio::time::sleep(std::time::Duration::from_millis(25)).await;
                }
            }
        });
    });
}

fn handle_ws_event(
    env: Envelope,
    identity_store: &IdentityStore,
    active_session: &mut Option<ActiveSession>,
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
                            if let Some(sess) = active_session.as_ref() {
                                if sess.role == Role::Host {
                                    if let Ok(cmd) = serde_json::from_value::<PowerCommand>(sig.data)
                                    {
                                        if let Err(e) = power::execute(cmd.action) {
                                            warn!("Power command failed: {e}");
                                        }
                                    }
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
        msg_type::WOL_INFO => {
            if let Some(p) = env.payload {
                if let Ok(info) = serde_json::from_value::<WolInfo>(p) {
                    if info.online {
                        emit(BackendEvent::Notice("ПК уже включён!".into()));
                    } else {
                        match wol::wake_lan(&info.mac_address) {
                            Ok(()) => emit(BackendEvent::Notice(format!(
                                "Magic Packet отправлен на {}",
                                info.mac_address
                            ))),
                            Err(e) => emit(BackendEvent::Error(format!("Ошибка WoL: {e}"))),
                        }
                    }
                }
            }
        }
        msg_type::ERROR => {
            if let Some(p) = env.payload {
                if let Ok(err) = serde_json::from_value::<ErrorMessage>(p) {
                    emit(BackendEvent::Error(format!("{}: {}", err.code, err.message)));
                }
            }
        }
        _ => {}
    }
}
