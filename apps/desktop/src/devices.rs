//! Página principal: telemóveis, tablets e navegadores da rede.

use crate::{
    settings::Settings,
    theme::{palette, primary, soft, strong},
};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, ScrollArea,
    Sense, Stroke, StrokeKind, Ui,
};
use std::{
    path::{Path, PathBuf},
    sync::mpsc,
    time::Duration,
};
use tokio::runtime::Runtime;
use web_host::{Command, Host, PeerInfo, Status, Transfer, View};

const NOTICE_TIME: Duration = Duration::from_secs(6);
const SIDE_WIDTH: f32 = 290.0;

enum Picked {
    Files(Vec<PathBuf>),
    /// Escolhidos depois de clicar num dispositivo: seguem logo para ele.
    For(String, Vec<PathBuf>),
    Folder(PathBuf),
}

pub struct DevicesPage {
    host: Result<Host, String>,
    settings: Settings,
    tray: Vec<PathBuf>,
    code: String,
    name: String,
    picked: (mpsc::Sender<Picked>, mpsc::Receiver<Picked>),
    qr: Option<(String, Vec<Vec<bool>>)>,
}

impl DevicesPage {
    pub fn new(ctx: &egui::Context, runtime: &Runtime) -> Self {
        let settings = Settings::load();
        let repaint = ctx.clone();
        let host = Host::start(
            runtime.handle(),
            web_host::Settings {
                name: settings.name.clone(),
                visible: settings.visible,
                folder: settings.folder.clone(),
                port: web_host::DEFAULT_PORT,
                share_origin: None,
            },
            move || repaint.request_repaint(),
        )
        .map_err(|error| format!("{error:#}"));
        Self {
            host,
            name: settings.name.clone(),
            settings,
            tray: Vec::new(),
            code: String::new(),
            picked: mpsc::channel(),
            qr: None,
        }
    }

    pub fn add(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            if !self.tray.contains(&path) {
                self.tray.push(path);
            }
        }
    }

    fn command(&self, command: Command) {
        if let Ok(host) = &self.host {
            host.send(command);
        }
    }

    /// O selector do sistema bloqueia, por isso corre fora do ciclo de desenho.
    fn pick(&self, ui: &Ui, open: impl FnOnce(rfd::FileDialog) -> Option<Picked> + Send + 'static) {
        let (sender, ctx) = (self.picked.0.clone(), ui.ctx().clone());
        std::thread::spawn(move || {
            if let Some(picked) = open(rfd::FileDialog::new()) {
                let _ = sender.send(picked);
                ctx.request_repaint();
            }
        });
    }

    fn save_profile(&mut self) {
        self.settings.save();
        self.command(Command::Profile {
            name: self.settings.name.clone(),
            visible: self.settings.visible,
        });
    }

    pub fn show(&mut self, ui: &mut Ui) {
        while let Ok(picked) = self.picked.1.try_recv() {
            match picked {
                Picked::Files(paths) => self.add(paths),
                Picked::For(peer, paths) => self.command(Command::Send { peer, paths }),
                Picked::Folder(folder) => {
                    self.settings.folder.clone_from(&folder);
                    self.settings.save();
                    self.command(Command::Folder(folder));
                }
            }
        }
        let (view, port) = match &self.host {
            Ok(host) => (host.view(), host.port()),
            Err(error) => {
                ui.label(strong(ui, "Não foi possível começar", 30.0));
                ui.label(format!(
                    "{error}. Feche outras janelas do Nexora Drop e abra-o de novo."
                ));
                return;
            }
        };
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let main_width = ui.available_width() - SIDE_WIDTH - 40.0;
            ui.horizontal_top(|ui| {
                ui.allocate_ui_with_layout(
                    vec2(main_width, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(main_width);
                        self.show_main(ui, &view);
                    },
                );
                ui.add_space(24.0);
                ui.allocate_ui_with_layout(
                    vec2(SIDE_WIDTH, 0.0),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(SIDE_WIDTH);
                        self.show_side(ui, &view, port);
                    },
                );
            });
        });
    }

    fn show_main(&mut self, ui: &mut Ui, view: &View) {
        let hovering = ui.ctx().input(|i| !i.raw.hovered_files.is_empty());
        let title = if hovering {
            "Largue aqui os ficheiros"
        } else if view.peers.is_empty() {
            "Abra o Nexora Drop no outro dispositivo"
        } else if self.tray.is_empty() {
            "Escolha um dispositivo para lhe enviar ficheiros"
        } else {
            "Escolha quem recebe"
        };
        ui.label(strong(ui, title, 32.0));
        self.show_notice(ui, view);

        if view.peers.is_empty() {
            ui.add_space(4.0);
            let firewall = if cfg!(windows) {
                "firewall do Windows"
            } else {
                "firewall"
            };
            let text = format!(
                "Na mesma rede, computadores e telemóveis com a app aparecem aqui sozinhos. Sem a app, \
                 aponte a câmara do telemóvel ao QR Code. Se nada aparecer, autorize o Nexora Drop na {firewall}."
            );
            ui.label(soft(ui, text).size(17.0));
        } else {
            ui.add_space(20.0);
            let mut chosen = None;
            ui.with_layout(
                Layout::left_to_right(Align::Max).with_main_wrap(true),
                |ui| {
                    ui.spacing_mut().item_spacing = vec2(28.0, 20.0);
                    for peer in &view.peers {
                        let transfer = view
                            .transfers
                            .iter()
                            .find(|t| t.peer.id == peer.id && t.status.is_running());
                        if device(ui, peer, transfer, !self.tray.is_empty()) {
                            chosen = Some(peer.id.clone());
                        }
                    }
                },
            );
            if let Some(peer) = chosen {
                self.send_to(ui, peer);
            }
        }

        ui.add_space(20.0);
        if !self.tray.is_empty() {
            ui.horizontal(|ui| {
                let names: Vec<_> = self.tray.iter().take(3).map(|p| file_name(p)).collect();
                let more = self.tray.len().saturating_sub(3);
                let mut text = format!("Para enviar: {}", names.join(", "));
                if more > 0 {
                    text.push_str(&format!(" e mais {more}"));
                }
                ui.add(egui::Label::new(text).truncate());
            });
        }
        ui.horizontal(|ui| {
            let button = primary(ui, "Escolher ficheiros");
            if ui.add(button).clicked() {
                self.pick(ui, |d| d.pick_files().map(Picked::Files));
            }
            if ui.button("Escolher pasta").clicked() {
                self.pick(ui, |d| d.pick_folders().map(Picked::Files));
            }
            if !self.tray.is_empty() && ui.button("Limpar").clicked() {
                self.tray.clear();
            }
        });

        self.show_transfers(ui, view);
    }

    fn send_to(&mut self, ui: &Ui, peer: String) {
        if !self.tray.is_empty() {
            let paths = std::mem::take(&mut self.tray);
            return self.command(Command::Send { peer, paths });
        }
        self.pick(ui, |d| d.pick_files().map(|paths| Picked::For(peer, paths)));
    }

    fn show_notice(&self, ui: &mut Ui, view: &View) {
        let Some(notice) = &view.notice else {
            return;
        };
        let Some(left) = NOTICE_TIME.checked_sub(notice.at.elapsed()) else {
            return;
        };
        let c = palette(ui);
        let (fill, text) = if notice.error {
            (c.danger, c.on_blue)
        } else {
            (c.ink, c.ground)
        };
        egui::Frame::new()
            .fill(fill)
            .corner_radius(8)
            .inner_margin(egui::Margin::symmetric(14, 9))
            .show(ui, |ui| ui.colored_label(text, &notice.text));
        ui.ctx().request_repaint_after(left);
    }

    fn show_side(&mut self, ui: &mut Ui, view: &View, port: u16) {
        let c = palette(ui);
        egui::Frame::new()
            .fill(c.surface)
            .corner_radius(16)
            .inner_margin(20)
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(strong(ui, "Ligar outro dispositivo", 19.0));
                match web_host::lan_address() {
                    Some(ip) if web_host::has_page() => {
                        let address = format!("{ip}:{port}");
                        if !view.code.is_empty() {
                            self.show_qr(ui, format!("http://{address}/#c={}", view.code));
                            ui.label("Código para escrever no outro dispositivo:");
                            let (a, b) = view.code.split_at(view.code.len() / 2);
                            ui.label(strong(ui, format!("{a} {b}"), 36.0));
                        }
                        ui.label(soft(ui, format!("em http://{address}")));
                    }
                    Some(_) => {
                        ui.label("Esta cópia foi compilada sem a página web.");
                    }
                    None => {
                        ui.label("Este computador não está ligado a uma rede. Ligue-o à rede Wi-Fi do telemóvel.");
                    }
                }
                ui.add_space(10.0);
                ui.label("Ou escreva o código ou o endereço que o outro mostra:");
                ui.horizontal(|ui| {
                    let field = egui::TextEdit::singleline(&mut self.code)
                        .hint_text("000000")
                        .char_limit(40)
                        .desired_width(160.0);
                    let response = ui.add(field);
                    let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    let digits: String = self.code.chars().filter(|c| !c.is_whitespace()).collect();
                    let is_code = digits.len() == 6 && digits.bytes().all(|b| b.is_ascii_digit());
                    let ready = is_code || digits.contains('.');
                    let clicked = ui.add_enabled(ready, egui::Button::new("Ligar")).clicked();
                    if ready && (enter || clicked) {
                        self.code.clear();
                        self.command(if is_code {
                            Command::Join(digits)
                        } else {
                            Command::Connect(digits)
                        });
                    }
                });
            });

        ui.add_space(20.0);
        ui.label(strong(ui, "Este computador", 19.0));
        ui.horizontal(|ui| {
            ui.label("Nome");
            let field = egui::TextEdit::singleline(&mut self.name)
                .char_limit(40)
                .desired_width(f32::INFINITY);
            if ui.add(field).lost_focus() {
                let name = self.name.trim().to_owned();
                if name.is_empty() {
                    self.name.clone_from(&self.settings.name);
                } else if name != self.settings.name {
                    self.settings.name = name;
                    self.save_profile();
                }
            }
        });
        if ui
            .checkbox(&mut self.settings.visible, "Visível na rede")
            .changed()
        {
            self.save_profile();
        }
        ui.label(soft(ui, format!("Recebe em {}", view.folder.display())));
        ui.horizontal(|ui| {
            if ui.button("Abrir pasta").clicked() {
                let _ = std::fs::create_dir_all(&view.folder);
                open_folder(&view.folder);
            }
            if ui.button("Mudar").clicked() {
                self.pick(ui, |d| d.pick_folder().map(Picked::Folder));
            }
        });
    }

    fn show_qr(&mut self, ui: &mut Ui, text: String) {
        if self.qr.as_ref().is_none_or(|(old, _)| *old != text) {
            let Ok(code) = qrcode::QrCode::new(&text) else {
                return;
            };
            let width = code.width();
            let dark: Vec<bool> = code
                .to_colors()
                .into_iter()
                .map(|color| color == qrcode::Color::Dark)
                .collect();
            self.qr = Some((text, dark.chunks(width).map(<[bool]>::to_vec).collect()));
        }
        let Some((_, rows)) = &self.qr else {
            return;
        };
        let (rect, response) = ui.allocate_exact_size(vec2(216.0, 216.0), Sense::hover());
        response.widget_info(|| {
            egui::WidgetInfo::labeled(egui::Role::Image, true, "QR Code de ligação")
        });
        let painter = ui.painter();
        painter.rect_filled(rect, 0, Color32::WHITE);
        // 4 módulos de margem branca, exigidos pela norma.
        let cell = rect.width() / (rows.len() + 8) as f32;
        let corner =
            |x: usize, y: usize| rect.min + vec2((x + 4) as f32 * cell, (y + 4) as f32 * cell);
        for (y, row) in rows.iter().enumerate() {
            for (x, dark) in row.iter().enumerate() {
                if *dark {
                    let module = Rect::from_min_max(corner(x, y), corner(x + 1, y + 1));
                    painter.rect_filled(module.expand(0.2), 0, Color32::from_rgb(0x13, 0x1f, 0x4a));
                }
            }
        }
    }

    fn show_transfers(&self, ui: &mut Ui, view: &View) {
        let listed: Vec<&Transfer> = view.transfers.iter().filter(|t| !is_request(t)).collect();
        if listed.is_empty() {
            return;
        }
        ui.add_space(24.0);
        ui.label(strong(ui, "Transferências", 21.0));
        for t in listed {
            ui.push_id(t.key, |ui| self.show_transfer(ui, t));
        }
    }

    fn show_transfer(&self, ui: &mut Ui, t: &Transfer) {
        let c = palette(ui);
        ui.separator();
        ui.horizontal_top(|ui| {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                if t.status.is_running() {
                    if ui.button("Cancelar").clicked() {
                        self.command(Command::Cancel(t.key));
                    }
                } else {
                    if ui.button("Remover").clicked() {
                        self.command(Command::Dismiss(t.key));
                    }
                    if t.sending
                        && t.status != Status::Done
                        && ui.button("Enviar de novo").clicked()
                    {
                        self.command(Command::Retry(t.key));
                    }
                    if let Some(folder) = t.saved.first().and_then(|p| p.parent()) {
                        if ui.button("Abrir pasta").clicked() {
                            open_folder(folder);
                        }
                    }
                }
                ui.with_layout(Layout::top_down(Align::Min), |ui| {
                    let what = match t.files.as_slice() {
                        [one] => one.path.clone(),
                        many => count_files(many.len()),
                    };
                    let direction = if t.sending { "para" } else { "de" };
                    let title = format!("{what} {direction} {}", t.peer.name);
                    ui.add(egui::Label::new(strong(ui, title, 16.0)).truncate());
                    let color = if matches!(t.status, Status::Failed(_)) {
                        c.danger
                    } else {
                        c.soft
                    };
                    ui.colored_label(color, describe(t));
                    if t.status.is_running() {
                        let fraction = if t.status == Status::Active {
                            t.fraction()
                        } else {
                            0.0
                        };
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(ui.available_width(), 9.0), Sense::hover());
                        ui.painter().rect_filled(rect, 4, c.line);
                        let mut filled = rect;
                        filled.set_width(rect.width() * fraction);
                        ui.painter().rect_filled(filled, 4, c.mango);
                        if !t.words.is_empty() {
                            let words =
                                format!("Cifrado. Palavras de segurança: {}", t.words.join(", "));
                            ui.label(soft(ui, words));
                        }
                    }
                });
            });
        });
    }

    /// Pergunta se aceita, qualquer que seja a página aberta.
    pub fn show_request(&mut self, ctx: &egui::Context) {
        let Ok(host) = &self.host else {
            return;
        };
        let view = host.view();
        let Some(t) = view.transfers.iter().rev().find(|t| is_request(t)) else {
            return;
        };
        if !ctx.input(|i| i.focused) {
            let attention = egui::UserAttentionType::Informational;
            ctx.send_viewport_cmd(egui::ViewportCommand::RequestUserAttention(attention));
        }
        let frame = egui::Frame::popup(&ctx.global_style())
            .corner_radius(16)
            .inner_margin(24);
        let modal = egui::Modal::new(egui::Id::unique(("pedido", t.key))).frame(frame);
        modal.show(ctx, |ui| {
            ui.set_width(430.0);
            ui.spacing_mut().item_spacing.y = 10.0;
            let title = format!(
                "{} quer enviar-lhe {}",
                t.peer.name,
                count_files(t.files.len())
            );
            ui.label(strong(ui, title, 23.0));
            ui.separator();
            for file in t.files.iter().take(5) {
                ui.horizontal(|ui| {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(soft(ui, format_bytes(file.size as f64)));
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(&file.path).truncate());
                        });
                    });
                });
            }
            if t.files.len() > 5 {
                let more = count_files(t.files.len() - 5);
                ui.label(soft(
                    ui,
                    format!("e mais {more}, {} no total", format_bytes(t.total as f64)),
                ));
            }
            ui.separator();
            ui.label(soft(
                ui,
                "Se o outro ecrã mostrar as mesmas palavras, a ligação é segura:",
            ));
            ui.label(strong(ui, t.words.join(", "), 18.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let accept = primary(ui, "Aceitar");
                if ui.add(accept).clicked() {
                    host.send(Command::Accept(t.key));
                }
                if ui.button("Recusar").clicked() {
                    host.send(Command::Reject(t.key));
                }
            });
        });
    }
}

fn is_request(t: &Transfer) -> bool {
    !t.sending && t.status == Status::Waiting
}

/// O próprio ecrã desenhado enche-se à medida que os ficheiros passam.
fn device(ui: &mut Ui, peer: &PeerInfo, transfer: Option<&Transfer>, ready: bool) -> bool {
    let c = palette(ui);
    let computer = peer.kind == "computer";
    let screen_size = match peer.kind.as_str() {
        "computer" => vec2(208.0, 134.0),
        "tablet" => vec2(138.0, 182.0),
        _ => vec2(92.0, 176.0),
    };
    let base = if computer {
        vec2(44.0, 11.0)
    } else {
        vec2(0.0, 0.0)
    };
    let width = (screen_size.x + base.x).max(150.0);
    let height = screen_size.y + base.y + 58.0;
    let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
    let active = transfer.filter(|t| t.status == Status::Active);
    let label = match transfer.map(|t| (&t.status, t.sending)) {
        Some((Status::Connecting, _)) => "A ligar…".to_owned(),
        Some((Status::Waiting, true)) => "À espera\nde resposta".to_owned(),
        Some((Status::Waiting, false)) => "Quer\nenviar".to_owned(),
        Some((Status::Active, _)) => format!(
            "{}%",
            (transfer.map_or(0.0, Transfer::fraction) * 100.0) as u32
        ),
        _ if ready => "Enviar aqui".to_owned(),
        _ => "Enviar".to_owned(),
    };
    response.widget_info(|| {
        let text = format!("{}, {}. {label}", peer.name, peer.os);
        egui::WidgetInfo::labeled(egui::Role::Button, true, text)
    });

    let painter = ui.painter();
    let screen = Rect::from_min_size(
        pos2(rect.center().x - screen_size.x / 2.0, rect.min.y),
        screen_size,
    );
    let radius = if computer {
        CornerRadius {
            nw: 9,
            ne: 9,
            sw: 0,
            se: 0,
        }
    } else {
        CornerRadius::same(15)
    };
    let highlighted = response.hovered() || response.has_focus();
    let frame = if highlighted { c.blue } else { c.ink };
    let background = if ready {
        c.surface.lerp_to_gamma(c.mango, 0.28)
    } else {
        c.surface
    };
    painter.rect_filled(screen, radius, background);
    if let Some(t) = active {
        let mut fill = screen;
        fill.min.y = screen.max.y - screen.height() * t.fraction();
        painter
            .with_clip_rect(fill)
            .rect_filled(screen, radius, c.mango);
    }
    painter.rect_stroke(screen, radius, Stroke::new(5.0, frame), StrokeKind::Inside);
    if computer {
        let foot = Rect::from_min_size(
            pos2(
                rect.center().x - (screen_size.x + base.x) / 2.0,
                screen.max.y,
            ),
            vec2(screen_size.x + base.x, base.y),
        );
        painter.rect_filled(
            foot,
            CornerRadius {
                nw: 2,
                ne: 2,
                sw: 9,
                se: 9,
            },
            frame,
        );
    }
    let center = |at: egui::Pos2, text: egui::RichText, size: f32, color: Color32, max: f32| {
        let mut job =
            std::sync::Arc::unwrap_or_clone(egui::WidgetText::from(text).into_layout_job(
                ui.style(),
                egui::FontSelection::FontId(FontId::proportional(size)),
                Align::Center,
            ));
        job.halign = Align::Center;
        job.wrap = egui::text::TextWrapping::truncate_at_width(max);
        if job.text.contains('\n') {
            job.wrap = egui::text::TextWrapping::default();
        }
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let place = Align2::CENTER_CENTER.anchor_size(at, galley.size());
        ui.painter().galley(pos2(at.x, place.min.y), galley, color);
    };
    let (label_size, label_color) = if active.is_some() {
        (30.0, c.ink)
    } else {
        (16.0, if ready { c.ink } else { c.blue })
    };
    let bold = |text: &str, size, color| {
        egui::RichText::new(text)
            .size(size)
            .color(color)
            .variation("wght", 600.0)
    };
    center(
        screen.center(),
        bold(&label, label_size, label_color),
        label_size,
        label_color,
        screen.width() - 14.0,
    );
    let below = rect.max.y - 58.0;
    center(
        pos2(rect.center().x, below + 22.0),
        bold(&peer.name, 18.0, c.ink),
        18.0,
        c.ink,
        width,
    );
    let os = egui::RichText::new(&peer.os).size(15.0).color(c.soft);
    center(pos2(rect.center().x, below + 44.0), os, 15.0, c.soft, width);
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn describe(t: &Transfer) -> String {
    let total = format_bytes(t.total as f64);
    match &t.status {
        Status::Connecting => "A ligar…".to_owned(),
        Status::Waiting => format!("À espera que {} aceite", t.peer.name),
        Status::Active => {
            let mut text = format!("{} de {total}", format_bytes(t.bytes as f64));
            if t.speed > 0.0 {
                let seconds = ((t.total - t.bytes) as f64 / t.speed).ceil() as u64;
                let left = if seconds < 60 {
                    format!("{seconds} s")
                } else {
                    format!("{} min", seconds.div_ceil(60))
                };
                text.push_str(&format!(", {}/s, faltam {left}", format_bytes(t.speed)));
            }
            text
        }
        Status::Done if t.sending => format!("Entregue, {total}"),
        Status::Done => format!("Recebido, {total}"),
        Status::Rejected => format!("{} recusou", t.peer.name),
        Status::Cancelled => "Cancelado".to_owned(),
        Status::Failed(reason) => reason.clone(),
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    )
}

fn count_files(n: usize) -> String {
    if n == 1 {
        "1 ficheiro".to_owned()
    } else {
        format!("{n} ficheiros")
    }
}

fn format_bytes(mut n: f64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let mut unit = 0;
    while n >= 1000.0 && unit < units.len() - 1 {
        n /= 1000.0;
        unit += 1;
    }
    let text = if unit < 2 || (n * 10.0).round() % 10.0 == 0.0 {
        format!("{n:.0}")
    } else {
        format!("{n:.1}").replace('.', ",")
    };
    format!("{text} {}", units[unit])
}

fn open_folder(folder: &Path) {
    let program = if cfg!(windows) {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    let _ = std::process::Command::new(program).arg(folder).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_sizes_in_portuguese() {
        assert_eq!(format_bytes(999.0), "999 B");
        assert_eq!(format_bytes(1_500_000.0), "1,5 MB");
        assert_eq!(format_bytes(30_000_000.0), "30 MB");
    }
}
