use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Nexora Drop")
            .with_inner_size([1120.0, 760.0])
            .with_min_inner_size([860.0, 600.0])
            .with_drag_and_drop(true),
        ..Default::default()
    };

    eframe::run_native(
        "Nexora Drop",
        options,
        Box::new(|creation_context| Ok(Box::new(DesktopApp::new(creation_context)))),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Page {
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

struct DesktopApp {
    page: Page,
    files: Vec<FileEntry>,
    status: String,
}

impl DesktopApp {
    fn new(creation_context: &eframe::CreationContext<'_>) -> Self {
        creation_context.egui_ctx.set_visuals(egui::Visuals::dark());
        Self {
            page: Page::Send,
            files: Vec::new(),
            status: "Pronto para adicionar ficheiros".to_owned(),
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
                ui.label("O processamento local é executado pelo Nexora Core em Rust.");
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
            egui::ScrollArea::vertical().show(ui, |ui| {
                for (index, file) in self.files.iter().enumerate() {
                    egui::Frame::group(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.vertical(|ui| {
                                ui.strong(&file.name);
                                ui.small(format!("{} · {} bytes", file.path.display(), file.size));
                            });
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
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
        }

        ui.add_space(12.0);
        ui.label("Nota: o envio por rede, descoberta de dispositivos e emparelhamento QR serão ligados nas próximas fases.");
    }

    fn render_receive_page(&self, ui: &mut egui::Ui) {
        ui.heading("Receber ficheiros");
        ui.add_space(8.0);
        ui.label("O dispositivo ficará disponível para receber quando o serviço de descoberta e transporte estiver activo.");
        ui.add_space(16.0);
        ui.label("Estado do receptor");
        ui.colored_label(
            egui::Color32::YELLOW,
            "A aguardar implementação do transporte P2P",
        );
    }

    fn render_transfers_page(&self, ui: &mut egui::Ui) {
        ui.heading("Transferências");
        ui.add_space(8.0);
        ui.label("As transferências activas, concluídas e interrompidas serão apresentadas aqui.");
        ui.label("O motor de rede ainda não está ligado nesta versão.");
    }
}

impl eframe::App for DesktopApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let dropped_paths = ui.ctx().input(|input| {
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        self.add_files(dropped_paths);

        egui::Panel::top("nexora_header").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("NEXORA DROP");
                ui.separator();
                ui.label("Desktop nativo · Rust Core");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label("P2P · Em desenvolvimento");
                });
            });
        });

        egui::Panel::left("nexora_navigation")
            .resizable(false)
            .default_size(190.0)
            .show(ui, |ui| {
                ui.add_space(12.0);
                ui.strong("ESPAÇO DE TRABALHO");
                ui.add_space(8.0);
                if ui
                    .selectable_label(self.page == Page::Send, "↗  Enviar")
                    .clicked()
                {
                    self.page = Page::Send;
                }
                if ui
                    .selectable_label(self.page == Page::Receive, "↙  Receber")
                    .clicked()
                {
                    self.page = Page::Receive;
                }
                if ui
                    .selectable_label(self.page == Page::Transfers, "⇄  Transferências")
                    .clicked()
                {
                    self.page = Page::Transfers;
                }

                ui.with_layout(egui::Layout::bottom_up(egui::Align::Min), |ui| {
                    ui.separator();
                    ui.small("Nexora Drop 0.1.0");
                    ui.small("Interface 100% Rust");
                });
            });

        egui::CentralPanel::default().show(ui, |ui| {
            ui.add_space(8.0);
            match self.page {
                Page::Send => self.render_send_page(ui),
                Page::Receive => self.render_receive_page(ui),
                Page::Transfers => self.render_transfers_page(ui),
            }
        });

        egui::Panel::bottom("nexora_status").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.small(&self.status);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.small("Rust Full Core");
                });
            });
        });
    }
}
