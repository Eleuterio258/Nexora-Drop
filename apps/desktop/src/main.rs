// Sem janela de consola no Windows, excepto ao desenvolver.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod devices;
mod settings;
mod theme;

use eframe::egui;
use std::{collections::HashMap, net::SocketAddr, path::PathBuf};
use tcp_transport::{IncomingTransferOffer, TransferDirection, TransferEvent, DEFAULT_PORT};
use tokio::{net::TcpListener, runtime::Runtime, sync::mpsc, task::JoinHandle};
use uuid::Uuid;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Nexora Drop")
            .with_inner_size([1180.0, 800.0])
            .with_min_inner_size([900.0, 640.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png"))
                    .expect("ícone incluído na compilação"),
            )
            .with_drag_and_drop(true),
        ..Default::default()
    };

    let result = eframe::run_native(
        "Nexora Drop",
        options,
        Box::new(|creation_context| Ok(Box::new(DesktopApp::new(creation_context)))),
    );
    if let Err(error) = &result {
        // Sem consola, esta é a única forma de a pessoa saber porque nada apareceu.
        rfd::MessageDialog::new()
            .set_level(rfd::MessageLevel::Error)
            .set_title("Nexora Drop")
            .set_description(format!(
                "Não foi possível abrir a janela. Actualize o controlador da placa gráfica e tente de novo.\n\n{error}"
            ))
            .show();
    }
    result
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
    Devices,
    Send,
    Receive,
    Transfers,
}

struct FileEntry {
    path: PathBuf,
    name: String,
    size: u64,
    digest: Option<String>,
    error: Option<String>,
}

struct TransferRow {
    file_name: String,
    transferred: u64,
    total: u64,
    direction: TransferDirection,
    completed: bool,
    location: Option<PathBuf>,
}

struct DesktopApp {
    devices: devices::DevicesPage,
    page: Page,
    files: Vec<FileEntry>,
    status: String,
    runtime: Runtime,
    event_tx: mpsc::UnboundedSender<TransferEvent>,
    event_rx: mpsc::UnboundedReceiver<TransferEvent>,
    target_address: String,
    pairing_code_input: String,
    receive_port: String,
    receive_directory: String,
    receiver_task: Option<JoinHandle<()>>,
    receiver_listening: bool,
    receiver_address: Option<SocketAddr>,
    receiver_pairing_code: Option<String>,
    incoming_offers: Vec<IncomingTransferOffer>,
    transfers: HashMap<Uuid, TransferRow>,
}

impl DesktopApp {
    fn new(creation_context: &eframe::CreationContext<'_>) -> Self {
        theme::install(&creation_context.egui_ctx);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .expect("não foi possível iniciar o runtime Tokio");
        let (event_tx, event_rx) = mpsc::unbounded_channel();

        Self {
            devices: devices::DevicesPage::new(&creation_context.egui_ctx, &runtime),
            page: Page::Devices,
            files: Vec::new(),
            status: "Pronto para adicionar ficheiros".to_owned(),
            runtime,
            event_tx,
            event_rx,
            target_address: format!("192.168.1.10:{DEFAULT_PORT}"),
            pairing_code_input: String::new(),
            receive_port: DEFAULT_PORT.to_string(),
            receive_directory: std::env::current_dir()
                .unwrap_or_else(|_| PathBuf::from("."))
                .join("Nexora Drop Received")
                .display()
                .to_string(),
            receiver_task: None,
            receiver_listening: false,
            receiver_address: None,
            receiver_pairing_code: None,
            incoming_offers: Vec::new(),
            transfers: HashMap::new(),
        }
    }

    fn add_files(&mut self, paths: Vec<PathBuf>) {
        let mut added = 0;

        for path in paths {
            if !path.is_file() || self.files.iter().any(|entry| entry.path == path) {
                continue;
            }

            let Ok(metadata) = std::fs::metadata(&path) else {
                continue;
            };

            let name = path
                .file_name()
                .and_then(|value| value.to_str())
                .unwrap_or("ficheiro")
                .to_owned();

            self.files.push(FileEntry {
                path,
                name,
                size: metadata.len(),
                digest: None,
                error: None,
            });
            added += 1;
        }

        if added > 0 {
            self.status = format!("{added} ficheiro(s) adicionado(s)");
        }
    }

    fn poll_network_events(&mut self) {
        while let Ok(event) = self.event_rx.try_recv() {
            match event {
                TransferEvent::ListenerStarted { address } => {
                    self.receiver_listening = true;
                    self.receiver_address = Some(address);
                    self.status = format!("Receptor activo em {address}");
                }
                TransferEvent::IncomingOffer(offer) => {
                    self.status = format!("Novo pedido: {}", offer.offer.file_name);
                    self.incoming_offers.push(offer);
                }
                TransferEvent::Progress {
                    transfer_id,
                    file_name,
                    transferred,
                    total,
                    direction,
                } => {
                    let entry = self.transfers.entry(transfer_id).or_insert(TransferRow {
                        file_name: file_name.clone(),
                        transferred: 0,
                        total,
                        direction,
                        completed: false,
                        location: None,
                    });
                    entry.file_name = file_name;
                    entry.transferred = transferred;
                    entry.total = total;
                    entry.direction = direction;
                }
                TransferEvent::Completed {
                    transfer_id,
                    file_name,
                    path,
                    direction,
                } => {
                    let entry = self.transfers.entry(transfer_id).or_insert(TransferRow {
                        file_name: file_name.clone(),
                        transferred: 0,
                        total: 0,
                        direction,
                        completed: true,
                        location: None,
                    });
                    entry.file_name = file_name.clone();
                    entry.transferred = entry.total;
                    entry.completed = true;
                    entry.location = Some(path);
                    self.status = format!("Transferência concluída: {file_name}");
                }
                TransferEvent::Failed { message } => {
                    if message.starts_with("Receptor:") {
                        self.receiver_listening = false;
                        self.receiver_address = None;
                        self.receiver_pairing_code = None;
                        self.receiver_task = None;
                    }
                    self.status = message;
                }
            }
        }
    }

    fn start_receiver(&mut self) {
        let port = match self.receive_port.trim().parse::<u16>() {
            Ok(port) => port,
            Err(_) => {
                self.status = "Porta de recepção inválida".to_owned();
                return;
            }
        };
        let address = SocketAddr::from(([0, 0, 0, 0], port));
        let destination = PathBuf::from(self.receive_directory.trim());
        if destination.as_os_str().is_empty() {
            self.status = "Indique a pasta para receber ficheiros".to_owned();
            return;
        }

        let pairing_code = tcp_transport::generate_pairing_code();
        self.receiver_pairing_code = Some(pairing_code.clone());
        self.receiver_listening = false;
        self.receiver_address = None;
        self.status = "A iniciar o receptor...".to_owned();

        let event_tx = self.event_tx.clone();
        self.receiver_task = Some(self.runtime.spawn(async move {
            let result = async {
                tokio::fs::create_dir_all(&destination).await?;
                let listener = TcpListener::bind(address).await?;
                tcp_transport::serve(listener, destination, pairing_code, event_tx.clone()).await
            }
            .await;

            if let Err(error) = result {
                let _ = event_tx.send(TransferEvent::Failed {
                    message: format!("Receptor: {error:#}"),
                });
            }
        }));
    }

    fn stop_receiver(&mut self) {
        if let Some(task) = self.receiver_task.take() {
            task.abort();
        }
        self.receiver_listening = false;
        self.receiver_address = None;
        self.receiver_pairing_code = None;
        self.status = "Receptor parado".to_owned();
    }

    fn send_selected_files(&mut self) {
        let address = match self.target_address.trim().parse::<SocketAddr>() {
            Ok(address) => address,
            Err(_) => {
                self.status = "Endereço inválido. Exemplo: 192.168.1.20:45454".to_owned();
                return;
            }
        };
        if uuid::Uuid::parse_str(self.pairing_code_input.trim()).is_err() {
            self.status =
                "Introduza o código de emparelhamento apresentado pelo receptor".to_owned();
            return;
        }
        if self.files.is_empty() {
            self.status = "Adicione pelo menos um ficheiro".to_owned();
            return;
        }

        let files = self
            .files
            .iter()
            .map(|file| file.path.clone())
            .collect::<Vec<_>>();
        let pairing_code = self.pairing_code_input.trim().to_owned();

        for path in files {
            let event_tx = self.event_tx.clone();
            let code = pairing_code.clone();
            self.runtime.spawn(async move {
                let _ = tcp_transport::send_file(address, path, &code, event_tx).await;
            });
        }
        self.status = format!("A enviar {} ficheiro(s) para {address}", self.files.len());
        self.page = Page::Transfers;
    }

    fn render_send_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Enviar ficheiros");
        ui.label("Arraste ficheiros do computador para esta janela.");
        ui.add_space(12.0);

        let hovering_files = ui.ctx().input(|input| !input.raw.hovered_files.is_empty());
        let drop_frame = egui::Frame::group(ui.style()).inner_margin(egui::Margin::same(24));
        drop_frame.show(ui, |ui| {
            ui.set_min_height(112.0);
            ui.vertical_centered(|ui| {
                let title = if hovering_files {
                    "Solte os ficheiros para os adicionar"
                } else {
                    "Arraste e largue aqui"
                };
                ui.heading(title);
                ui.label("Os ficheiros são processados e enviados pelo núcleo Rust.");
            });
        });

        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.heading("Fila de envio");
            ui.label(format!("{} ficheiro(s)", self.files.len()));
        });

        if self.files.is_empty() {
            ui.add_space(8.0);
            ui.label("Ainda não existem ficheiros na fila.");
        } else {
            let mut inspect_index = None;
            let mut remove_index = None;
            egui::ScrollArea::vertical()
                .max_height(240.0)
                .show(ui, |ui| {
                    for (index, file) in self.files.iter().enumerate() {
                        egui::Frame::group(ui.style()).show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.strong(&file.name);
                                    ui.small(format!(
                                        "{} · {} bytes",
                                        file.path.display(),
                                        file.size
                                    ));
                                });
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if ui.button("Remover").clicked() {
                                            remove_index = Some(index);
                                        }
                                        if ui.button("Verificar BLAKE3").clicked() {
                                            inspect_index = Some(index);
                                        }
                                    },
                                );
                            });

                            if let Some(digest) = &file.digest {
                                ui.small(format!("BLAKE3: {digest}"));
                            }
                            if let Some(error) = &file.error {
                                ui.colored_label(egui::Color32::LIGHT_RED, error);
                            }
                        });
                        ui.add_space(6.0);
                    }
                });

            if let Some(index) = inspect_index {
                let path = self.files[index].path.clone();
                match drop_core::inspect_file(&path) {
                    Ok((size, digest)) => {
                        self.files[index].size = size;
                        self.files[index].digest = Some(digest);
                        self.files[index].error = None;
                        self.status = format!("Integridade verificada: {}", self.files[index].name);
                    }
                    Err(error) => {
                        self.files[index].error = Some(error.to_string());
                        self.status = "Não foi possível verificar o ficheiro".to_owned();
                    }
                }
            }
            if let Some(index) = remove_index {
                let removed = self.files.remove(index);
                self.status = format!("Removido: {}", removed.name);
            }
        }

        ui.add_space(16.0);
        ui.heading("Dispositivo de destino");
        ui.horizontal(|ui| {
            ui.label("Endereço IP:porta");
            ui.add(
                egui::TextEdit::singleline(&mut self.target_address)
                    .desired_width(240.0)
                    .hint_text("192.168.1.20:45454"),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Código de emparelhamento");
            ui.add(
                egui::TextEdit::singleline(&mut self.pairing_code_input)
                    .desired_width(300.0)
                    .password(true)
                    .hint_text("Código apresentado no receptor"),
            );
        });
        ui.add_space(8.0);
        if ui
            .add_enabled(
                !self.files.is_empty(),
                egui::Button::new("Enviar ficheiros"),
            )
            .clicked()
        {
            self.send_selected_files();
        }
        ui.label("O receptor terá de aprovar cada pedido antes de receber os dados.");
    }

    fn render_receive_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Receber ficheiros");
        ui.label("Inicie o receptor e partilhe o endereço e o código apenas com o dispositivo destinatário.");
        ui.add_space(12.0);

        ui.horizontal(|ui| {
            ui.label("Porta TCP");
            ui.add(
                egui::TextEdit::singleline(&mut self.receive_port)
                    .desired_width(100.0)
                    .interactive(!self.receiver_listening),
            );
        });
        ui.horizontal(|ui| {
            ui.label("Pasta de destino");
            ui.add(
                egui::TextEdit::singleline(&mut self.receive_directory)
                    .desired_width(420.0)
                    .interactive(!self.receiver_listening),
            );
        });

        ui.add_space(8.0);
        if self.receiver_listening {
            ui.colored_label(egui::Color32::LIGHT_GREEN, "Receptor activo");
            if let Some(address) = self.receiver_address {
                ui.label(format!("Socket de escuta: {address}"));
            }
            if let Some(address) = web_host::lan_address() {
                ui.label("Endereço para partilhar com o remetente:");
                ui.code(format!("{address}:{}", self.receive_port));
            } else {
                ui.label("Não foi possível detectar o IP LAN. Consulte as definições de rede do computador.");
            }
            if let Some(code) = &self.receiver_pairing_code {
                ui.label("Código temporário de emparelhamento:");
                ui.code(code);
            }
            if ui.button("Parar receptor").clicked() {
                self.stop_receiver();
            }
        } else if ui.button("Activar recepção").clicked() {
            self.start_receiver();
        }

        ui.add_space(20.0);
        ui.heading("Pedidos recebidos");
        if self.incoming_offers.is_empty() {
            ui.label("Ainda não existem pedidos pendentes.");
        } else {
            let mut decision = None;
            for (index, incoming) in self.incoming_offers.iter().enumerate() {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.strong(&incoming.offer.file_name);
                    ui.label(format!("Tamanho: {} bytes", incoming.offer.file_size));
                    ui.label(format!("BLAKE3: {}", incoming.offer.blake3_hex));
                    ui.horizontal(|ui| {
                        if ui.button("Aceitar").clicked() {
                            decision = Some((index, true));
                        }
                        if ui.button("Rejeitar").clicked() {
                            decision = Some((index, false));
                        }
                    });
                });
            }

            if let Some((index, accepted)) = decision {
                let incoming = self.incoming_offers.remove(index);
                let _ = incoming.decision.send(accepted);
                self.status = if accepted {
                    format!("Pedido aceite: {}", incoming.offer.file_name)
                } else {
                    format!("Pedido rejeitado: {}", incoming.offer.file_name)
                };
            }
        }

        ui.add_space(12.0);
        ui.label("Os blocos são cifrados com ChaCha20-Poly1305 e a integridade final é validada com BLAKE3.");
    }

    fn render_transfers_page(&mut self, ui: &mut egui::Ui) {
        ui.heading("Transferências");
        ui.label("Progresso das transferências locais e estado de validação.");
        ui.add_space(12.0);

        if self.transfers.is_empty() {
            ui.label("Ainda não existem transferências nesta sessão.");
            return;
        }

        let mut rows = self.transfers.values().collect::<Vec<_>>();
        rows.sort_by_key(|row| row.file_name.clone());
        egui::ScrollArea::vertical().show(ui, |ui| {
            for row in rows {
                egui::Frame::group(ui.style()).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.strong(&row.file_name);
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let label = if row.completed {
                                "Concluída"
                            } else {
                                "Em curso"
                            };
                            ui.label(label);
                        });
                    });
                    let fraction = if row.total == 0 {
                        if row.completed {
                            1.0
                        } else {
                            0.0
                        }
                    } else {
                        (row.transferred as f32 / row.total as f32).clamp(0.0, 1.0)
                    };
                    ui.add(
                        egui::ProgressBar::new(fraction)
                            .show_percentage()
                            .text(format!("{} / {} bytes", row.transferred, row.total)),
                    );
                    ui.small(match row.direction {
                        TransferDirection::Sending => "A enviar",
                        TransferDirection::Receiving => "A receber",
                    });
                    if let Some(path) = &row.location {
                        ui.small(format!("Localização: {}", path.display()));
                    }
                });
                ui.add_space(6.0);
            }
        });
    }
}

impl eframe::App for DesktopApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_network_events();

        let dropped_paths = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        if self.page == Page::Devices {
            self.devices.add(dropped_paths);
        } else {
            self.add_files(dropped_paths);
        }

        egui::Panel::top("nexora_header")
            .frame(theme::panel(ui, 16, 10))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.heading("Nexora Drop");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.receiver_listening {
                            ui.label("Receptor activo");
                        }
                    });
                });
            });

        egui::Panel::left("nexora_navigation")
            .resizable(false)
            .default_size(200.0)
            .frame(theme::panel(ui, 16, 8))
            .show(ui, |ui| {
                ui.add_space(12.0);
                if ui
                    .selectable_label(self.page == Page::Devices, "Dispositivos")
                    .clicked()
                {
                    self.page = Page::Devices;
                }
                ui.add_space(20.0);
                ui.label(theme::soft(ui, "Entre dois PCs, por IP"));
                ui.add_space(4.0);
                if ui
                    .selectable_label(self.page == Page::Send, "Enviar")
                    .clicked()
                {
                    self.page = Page::Send;
                }
                if ui
                    .selectable_label(self.page == Page::Receive, "Receber")
                    .clicked()
                {
                    self.page = Page::Receive;
                }
                if ui
                    .selectable_label(self.page == Page::Transfers, "Transferências")
                    .clicked()
                {
                    self.page = Page::Transfers;
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.small(concat!("Versão ", env!("CARGO_PKG_VERSION")));
                });
            });

        // Na página de dispositivos, os avisos aparecem na própria página.
        if self.page != Page::Devices {
            egui::Panel::bottom("nexora_status").show(ui, |ui| ui.small(&self.status));
        }

        egui::CentralPanel::default()
            .frame(theme::panel(ui, 28, 20))
            .show(ui, |ui| match self.page {
                Page::Devices => self.devices.show(ui),
                Page::Send => self.render_send_page(ui),
                Page::Receive => self.render_receive_page(ui),
                Page::Transfers => self.render_transfers_page(ui),
            });

        self.devices.show_request(ui.ctx());
    }
}
