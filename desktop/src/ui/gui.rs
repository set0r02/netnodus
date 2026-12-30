use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use eframe::egui::{
    self, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, RichText,
    Stroke, TextureHandle, Vec2,
};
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

// Clean minimalist neutral slate dark palette (easy on the eyes)
const BG_APP: Color32 = Color32::from_rgb(17, 19, 24);         // #111318
const BG_CARD: Color32 = Color32::from_rgb(24, 28, 36);        // #181C24
const BG_INPUT: Color32 = Color32::from_rgb(19, 22, 29);       // #13161D
const BORDER_SUBTLE: Color32 = Color32::from_rgb(40, 46, 58);  // #282E3A
const ACCENT: Color32 = Color32::from_rgb(16, 185, 129);       // #10B981 refined emerald
const ACCENT_SOFT: Color32 = Color32::from_rgb(20, 46, 39);    // subtle tint
const TEXT_PRIMARY: Color32 = Color32::from_rgb(241, 245, 249);// #F1F5F9
const TEXT_MUTED: Color32 = Color32::from_rgb(148, 163, 184);  // #94A3B8
const DANGER: Color32 = Color32::from_rgb(239, 68, 68);        // #EF4444
const WARNING: Color32 = Color32::from_rgb(245, 158, 11);      // #F59E0B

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
            .with_title("NetNodus")
            .with_inner_size([940.0, 620.0])
            .with_min_inner_size([740.0, 500.0]),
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

fn configure_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // Load native Windows Segoe UI for crisp Cyrillic & Latin rendering.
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

    // Load Windows Consolas for clean monospace 9-digit Device IDs.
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

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 35, 45);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, BORDER_SUBTLE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(8);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(38, 45, 58);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(65, 76, 96));
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(8);

    visuals.widgets.active.bg_fill = ACCENT;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(8);

    visuals.selection.bg_fill = Color32::from_rgba_unmultiplied(16, 185, 129, 60);
    visuals.selection.stroke = Stroke::new(1.2_f32, ACCENT);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(14.0, 8.0);
    ctx.set_style(style);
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

        let cached_id = IdentityStore::new(config.identity_file.clone())
            .load()
            .ok()
            .flatten()
            .map(|i| i.device_id)
            .unwrap_or_default();

        let server_url = config.server_ws_url.clone();
        let mac_address = config.mac_address.clone();
        let stream_fps = config.stream_fps;
        let max_stream_width = config.max_stream_width;
        let jpeg_quality = config.jpeg_quality;

        spawn_backend_thread(config, cmd_rx, evt_tx, ctx);
        let _ = cmd_tx.send(UiCommand::ConnectServer(server_url.clone()));

        Self {
            cmd_tx,
            evt_rx,
            server_url,
            server_connected: false,
            own_device_id: cached_id,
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
                        self.notice = "Нет связи с сервером — запустите NetNodus-Server.exe".into();
                    }
                }
                BackendEvent::Registered(id) => {
                    self.own_device_id = id;
                    self.last_error.clear();
                    self.notice = "Готов к подключению".into();
                }
                BackendEvent::DeviceStatus(st) => {
                    self.last_error.clear();
                    self.target_status = Some(st);
                }
                BackendEvent::Incoming(inc) => {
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
                        Role::Host => format!("Идёт трансляция экрана ({} FPS)", self.stream_fps),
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

        // Minimal Top Header
        egui::TopBottomPanel::top("top_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new("NetNodus")
                            .size(20.0)
                            .strong()
                            .color(TEXT_PRIMARY),
                    );
                    ui.add_space(12.0);

                    let (badge_txt, badge_col) = if self.server_connected {
                        ("● В сети", ACCENT)
                    } else {
                        ("● Оффлайн", DANGER)
                    };
                    ui.label(RichText::new(badge_txt).size(13.0).color(badge_col));

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Обновить").clicked() {
                            let _ = self
                                .cmd_tx
                                .send(UiCommand::ConnectServer(self.server_url.clone()));
                        }
                        ui.add(
                            egui::TextEdit::singleline(&mut self.server_url)
                                .desired_width(230.0)
                                .hint_text("ws://127.0.0.1:8080/ws"),
                        );
                        ui.label(RichText::new("Сервер").size(13.0).color(TEXT_MUTED));
                    });
                });
            });

        // Subtle Footer Status
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                egui::Frame::new()
                    .fill(BG_APP)
                    .inner_margin(egui::Margin::symmetric(20, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if !self.last_error.is_empty() {
                        ui.label(RichText::new(&self.last_error).size(12.5).color(DANGER));
                    } else {
                        ui.label(RichText::new(&self.notice).size(12.5).color(TEXT_MUTED));
                    }
                });
            });

        if self.active_role == Some(Role::Client) {
            self.render_remote_viewer(ctx);
            return;
        }

        // Main Clean Dashboard
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG_APP).inner_margin(24.0))
            .show(ctx, |ui| {
                // Incoming Connection Card
                if let Some(inc) = self.incoming.clone() {
                    egui::Frame::new()
                        .fill(ACCENT_SOFT)
                        .stroke(Stroke::new(1.5_f32, ACCENT))
                        .corner_radius(CornerRadius::same(12))
                        .inner_margin(16.0)
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new("Входящее подключение")
                                            .size(16.0)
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
                                        .size(13.0)
                                        .color(TEXT_MUTED),
                                    );
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Отклонить").color(Color32::WHITE),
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
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(ACCENT),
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
                    ui.add_space(16.0);
                }

                ui.columns(2, |cols| {
                    // LEFT CARD: THIS PC
                    card_frame().show(&mut cols[0], |ui| {
                        ui.label(
                            RichText::new("Ваш код доступа")
                                .size(16.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.label(
                            RichText::new("Постоянный ID этого компьютера")
                                .size(12.5)
                                .color(TEXT_MUTED),
                        );
                        ui.add_space(14.0);

                        let display_id = if self.own_device_id.is_empty() {
                            "Ожидание сервера...".to_string()
                        } else {
                            format_id(&self.own_device_id)
                        };

                        egui::Frame::new()
                            .fill(BG_INPUT)
                            .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(16, 14))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&display_id)
                                            .size(if self.own_device_id.is_empty() {
                                                18.0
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
                                    ui.with_layout(
                                        egui::Layout::right_to_left(egui::Align::Center),
                                        |ui| {
                                            if !self.own_device_id.is_empty()
                                                && ui.button("Копировать").clicked()
                                            {
                                                ui.ctx().copy_text(display_id);
                                                self.notice = "Код скопирован".into();
                                            }
                                        },
                                    );
                                });
                            });

                        if !self.mac_address.is_empty() {
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new(format!("MAC-адрес (WoL): {}", self.mac_address))
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                        }

                        ui.add_space(18.0);
                        ui.separator();
                        ui.add_space(12.0);

                        ui.label(
                            RichText::new("Параметры трансляции")
                                .size(14.0)
                                .strong()
                                .color(TEXT_PRIMARY),
                        );
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Кадры/сек:").color(TEXT_MUTED));
                            for fps in [15u8, 25, 30] {
                                ui.selectable_value(&mut self.stream_fps, fps, format!("{fps} FPS"));
                            }
                        });
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("Качество:").color(TEXT_MUTED));
                            ui.selectable_value(&mut self.max_stream_width, 1280, "720p (плавно)");
                            ui.selectable_value(&mut self.max_stream_width, 1920, "1080p (чётко)");
                        });

                        if self.active_role == Some(Role::Host) {
                            ui.add_space(16.0);
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new("● Идёт трансляция экрана")
                                        .color(ACCENT)
                                        .strong(),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui
                                            .add(
                                                egui::Button::new(
                                                    RichText::new("Завершить")
                                                        .color(Color32::WHITE),
                                                )
                                                .fill(DANGER),
                                            )
                                            .clicked()
                                        {
                                            let _ = self.cmd_tx.send(UiCommand::DisconnectSession);
                                        }
                                    },
                                );
                            });
                        }
                    });

                    // RIGHT COLUMN: CONNECT TO ANOTHER PC + LOCATE PHONE
                    cols[1].vertical(|ui| {
                        card_frame().show(ui, |ui| {
                            ui.label(
                                RichText::new("Подключиться к ПК")
                                    .size(16.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new("Введите 9-значный код удалённого компьютера")
                                    .size(12.5)
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(12.0);

                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.target_code)
                                        .hint_text("482 915 307")
                                        .desired_width(210.0),
                                );
                                if ui.button("Проверить").clicked() {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::CheckStatus(self.target_code.clone()));
                                }
                            });

                            if let Some(st) = &self.target_status {
                                ui.add_space(8.0);
                                let (txt, col) = if st.online {
                                    (format!("● {} — Включён", st.device_name), ACCENT)
                                } else {
                                    (format!("● {} — Выключен", st.device_name), WARNING)
                                };
                                ui.label(RichText::new(txt).size(13.0).color(col));
                            }

                            ui.add_space(12.0);
                            ui.horizontal(|ui| {
                                if ui
                                    .add(
                                        egui::Button::new(
                                            RichText::new("Подключиться")
                                                .strong()
                                                .color(Color32::WHITE),
                                        )
                                        .fill(ACCENT),
                                    )
                                    .clicked()
                                {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::RequestConnect(self.target_code.clone()));
                                }
                                if ui.button("Включить (WoL)").clicked() {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::RequestWol(self.target_code.clone()));
                                }
                            });
                        });

                        ui.add_space(16.0);

                        card_frame().show(ui, |ui| {
                            ui.label(
                                RichText::new("Поиск телефона")
                                    .size(16.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.add(
                                    egui::TextEdit::singleline(&mut self.phone_code)
                                        .hint_text("9-значный ID телефона")
                                        .desired_width(210.0),
                                );
                                if ui.button("Найти").clicked() {
                                    let _ = self
                                        .cmd_tx
                                        .send(UiCommand::RequestLocation(self.phone_code.clone()));
                                }
                            });
                            if let Some(loc) = &self.phone_location {
                                ui.add_space(8.0);
                                ui.label(
                                    RichText::new(format!(
                                        "{} • Батарея {}% • ±{:.0} м",
                                        if loc.online { "В сети" } else { "Не в сети" },
                                        loc.battery,
                                        loc.accuracy
                                    ))
                                    .size(13.0)
                                    .color(TEXT_MUTED),
                                );
                                let url = format!(
                                    "https://www.openstreetmap.org/?mlat={}&mlon={}#map=16/{}/{}",
                                    loc.lat, loc.lng, loc.lat, loc.lng
                                );
                                ui.hyperlink_to(
                                    RichText::new(format!(
                                        "Открыть на карте ({:.5}, {:.5})",
                                        loc.lat, loc.lng
                                    ))
                                    .color(ACCENT),
                                    url,
                                );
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
            .frame(
                egui::Frame::new()
                    .fill(BG_CARD)
                    .stroke(Stroke::new(1.0_f32, BORDER_SUBTLE))
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new("Отключиться").color(Color32::WHITE))
                                .fill(DANGER),
                        )
                        .clicked()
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
        .corner_radius(CornerRadius::same(14))
        .inner_margin(20.0)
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
                            client = None;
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

                if let Some(c) = client.as_mut() {
                    match tokio::time::timeout(std::time::Duration::from_millis(15), c.recv()).await
                    {
                        Ok(Some(env)) => {
                            handle_ws_event(env, c, &config, &identity_store, &mut active_session, &emit);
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
                    // Auto-reconnect every 3 seconds if server was started after Desktop GUI.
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
                        emit(BackendEvent::Notice("ПК уже включён".into()));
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
                    // If server store was reset and doesn't recognize old cached device_id,
                    // automatically re-register using hardware_id so the user ALWAYS gets a code!
                    if err.code == "device_not_found" {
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
                    emit(BackendEvent::Error(format!("{}: {}", err.code, err.message)));
                }
            }
        }
        _ => {}
    }
}
