use super::{
    ACCENT, BACKGROUND, Desktop, ForwardForm, Job, MUTED, Page, SURFACE, card, field, primary,
};
use crate::backend::{Ports, Rule, Session, Status};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Vec2};
use serde_json::{Value, json};

const AMBER: Color32 = Color32::from_rgb(255, 201, 113);

impl ForwardForm {
    fn edit(rule: &Rule) -> Self {
        Self {
            original: Some(rule.name.clone()),
            name: rule.name.clone(),
            udp: rule.protocol == "udp",
            target_ip: rule.ip.clone(),
            target_port: rule.local_port.to_string(),
            public_port: rule.public_port.to_string(),
        }
    }

    fn spec(&self, ports: &Ports) -> Result<Value, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Enter a name for this forward.".into());
        }
        let local = self
            .target_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|&p| p > 0);
        let public = self
            .public_port
            .trim()
            .parse::<u16>()
            .ok()
            .filter(|p| (ports.start..=ports.end).contains(p));
        let (Some(local), Some(public)) = (local, public) else {
            return Err(format!(
                "Enter a target port and a public port in {}–{}.",
                ports.start, ports.end
            ));
        };
        Ok(json!({
            "name": name,
            "type": if self.udp { "udp" } else { "tcp" },
            "localIP": self.target_ip.trim(),
            "localPort": local,
            "remotePort": public,
        }))
    }

    fn preset(&mut self, name: &str, udp: bool, target: u16, status: &Status) {
        self.name = name.into();
        self.udp = udp;
        self.target_port = target.to_string();
        let protocol = if udp { "udp" } else { "tcp" };
        let allowed = status.ports.start..=status.ports.end;
        let available = |port| {
            !status
                .rules
                .iter()
                .any(|rule| rule.protocol == protocol && rule.public_port == port)
        };
        let suggested = if allowed.contains(&target) && available(target) {
            Some(target)
        } else {
            allowed.into_iter().find(|&port| available(port))
        };
        self.public_port = suggested.map_or_else(String::new, |port| port.to_string());
    }
}

impl Desktop {
    pub(super) fn workspace(&mut self, ctx: &egui::Context) {
        if self.session.is_some() {
            egui::SidePanel::left("navigation")
                .exact_width(174.0)
                .resizable(false)
                .frame(Frame::new().fill(SURFACE).inner_margin(Margin::same(16)))
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("Forward It")
                            .size(24.0)
                            .strong()
                            .color(ACCENT),
                    );
                    ui.add_space(20.0);
                    for (page, label) in [
                        (Page::Overview, "Overview"),
                        (Page::Forwards, "Port forwards"),
                        (Page::Relay, "Relay setup"),
                        (Page::Help, "Help"),
                    ] {
                        let selected = self.page == page;
                        if ui
                            .add_sized(
                                [ui.available_width(), 34.0],
                                egui::Button::new(RichText::new(label).color(if selected {
                                    ACCENT
                                } else {
                                    MUTED
                                }))
                                .selected(selected),
                            )
                            .clicked()
                        {
                            self.page = page;
                        }
                    }
                    ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                        if ui
                            .add_enabled(self.busy.is_none(), egui::Button::new("Sign out"))
                            .clicked()
                        {
                            self.session = None;
                            self.status = None;
                            self.notice.clear();
                            self.editor = None;
                            self.remove = None;
                        }
                    });
                });
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(Margin::same(24)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(self.page as usize)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if let Some(busy) = self.busy {
                            ui.horizontal(|ui| {
                                ui.spinner();
                                ui.label(busy);
                            });
                        }
                        if !self.notice.is_empty() && self.editor.is_none() {
                            ui.label(RichText::new(&self.notice).color(if self.error {
                                AMBER
                            } else {
                                ACCENT
                            }));
                        }
                        let Some(session) = self.session.clone() else {
                            self.welcome(ui);
                            return;
                        };
                        match self.page {
                            Page::Overview => self.overview(ui, &session),
                            Page::Forwards => self.forwards(ui),
                            Page::Relay => {
                                heading(
                                    ui,
                                    "Relay setup",
                                    "Prepare a self-hosted relay for a Linux VPS.",
                                );
                                self.relay(ui);
                            }
                            Page::Help => self.help(ui),
                        }
                    });
            });
        if let Some(session) = self.session.clone() {
            self.forward_modal(ctx, &session);
            self.remove_modal(ctx, &session);
        }
    }

    fn welcome(&mut self, ui: &mut egui::Ui) {
        ui.add_space(22.0);
        ui.label(RichText::new("Forward It").color(ACCENT).strong());
        heading(
            ui,
            "Share a local service",
            "Give your game server or app a public address through a Linux VPS you control.",
        );
        ui.add_space(10.0);
        ui.columns(2, |cols| {
            self.sign_in(&mut cols[0]);
            card().show(&mut cols[1], |ui| {
                ui.set_min_width(ui.available_width());
                ui.heading("Set up your first forward");
                for (title, description) in [
                    (
                        "Prepare a relay",
                        "Export the relay files and install them on your VPS.",
                    ),
                    (
                        "Pair this machine",
                        "Import the pairing file on the machine hosting your service.",
                    ),
                    (
                        "Share an address",
                        "Choose a local target and a public port, then copy the endpoint.",
                    ),
                ] {
                    ui.add_space(4.0);
                    ui.label(RichText::new(title).strong());
                    ui.label(RichText::new(description).color(MUTED));
                }
                ui.add_space(4.0);
                ui.hyperlink_to(
                    "Read the setup guide ↗",
                    "https://forward-it.hackthe.world/#setup",
                );
            });
        });
    }

    fn overview(&mut self, ui: &mut egui::Ui, session: &Session) {
        heading(
            ui,
            "Overview",
            "Background service and relay status for this machine.",
        );
        if !self
            .agent
            .as_ref()
            .is_some_and(|agent| agent.clerk.is_some())
        {
            let migrating = self.agent.is_some();
            card().show(ui, |ui| {
                ui.heading(if migrating {
                    "Link your existing agent"
                } else {
                    "Pair this machine"
                });
                ui.label(if migrating {
                    "Link this Clerk account to your existing forwards."
                } else {
                    "Import the pairing file generated for your VPS relay."
                });
                ui.add_space(8.0);
                let label = if migrating {
                    "Link existing agent"
                } else {
                    "Import pairing file…"
                };
                if ui
                    .add_enabled(self.busy.is_none(), primary(label))
                    .clicked()
                {
                    let file = if migrating {
                        None
                    } else {
                        rfd::FileDialog::new()
                            .add_filter("Relay pairing file", &["json"])
                            .pick_file()
                    };
                    if migrating || file.is_some() {
                        self.submit(
                            Job::Pair(self.clerk.clone(), session.clone(), file),
                            "Setting up this agent…",
                        );
                    }
                }
                if !migrating && ui.link("Create a relay first").clicked() {
                    self.page = Page::Relay;
                }
            });
            return;
        }
        let status = self.status.clone();
        let running = status.is_some();
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Background service");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if running {
                        "Stop service"
                    } else {
                        "Start service"
                    };
                    if ui
                        .add_enabled(self.busy.is_none(), egui::Button::new(label))
                        .clicked()
                    {
                        if running {
                            self.submit(Job::Stop, "Stopping the service…");
                        } else {
                            self.submit(Job::Start, "Starting the service…");
                        }
                    }
                });
            });
            match &status {
                Some(status) => {
                    ui.label(
                        RichText::new(if status.engine_ready {
                            "Service running · tunnel engine ready"
                        } else {
                            "Service running · starting tunnel engine"
                        })
                        .color(ACCENT),
                    );
                    ui.label(RichText::new(&status.relay).monospace().color(MUTED));
                }
                None if self.status_error.is_empty() => {
                    ui.label("Checking the service…");
                }
                None => {
                    ui.label(RichText::new(&self.status_error).color(AMBER));
                }
            }
        });
        let Some(status) = status else {
            return;
        };
        let listening = status
            .rules
            .iter()
            .filter(|rule| rule.status == "running")
            .count();
        let paused = status
            .rules
            .iter()
            .filter(|rule| rule.enabled == Some(false))
            .count();
        ui.add_space(8.0);
        ui.columns(3, |cols| {
            metric(&mut cols[0], "Listening", &listening.to_string());
            metric(&mut cols[1], "Paused", &paused.to_string());
            metric(
                &mut cols[2],
                "Service uptime",
                &uptime(status.uptime_seconds),
            );
        });
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.heading("Relay ports");
            ui.label(format!(
                "Public forwards can use ports {}–{} on this relay.",
                status.ports.start, status.ports.end
            ));
            ui.label(
                RichText::new(
                    "Closing the app leaves the background service and your forwards running.",
                )
                .color(MUTED),
            );
            if ui.button("Manage port forwards").clicked() {
                self.page = Page::Forwards;
            }
        });
    }

    fn forwards(&mut self, ui: &mut egui::Ui) {
        heading(
            ui,
            "Port forwards",
            "Manage public endpoints for services on this machine.",
        );
        let Some(status) = self.status.clone() else {
            card().show(ui, |ui| {
                ui.label("Start the paired background service to manage forwards.");
                if ui.link("Open Overview").clicked() {
                    self.page = Page::Overview;
                }
            });
            return;
        };
        ui.horizontal(|ui| {
            ui.add(
                egui::TextEdit::singleline(&mut self.filter)
                    .hint_text("Search by name, address, or protocol")
                    .desired_width(275.0),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(self.busy.is_none(), primary("New forward"))
                    .clicked()
                {
                    self.editor = Some(ForwardForm::default());
                    self.notice.clear();
                }
            });
        });
        if status.pending {
            ui.label(
                RichText::new("Saved changes are waiting for the tunnel engine.").color(AMBER),
            );
        }
        let search = self.filter.trim().to_lowercase();
        let mut found = false;
        for rule in &status.rules {
            if !search.is_empty()
                && ![&rule.name, &rule.protocol, &rule.endpoint, &rule.ip]
                    .iter()
                    .any(|value| value.to_ascii_lowercase().contains(&search))
                && !rule.local_port.to_string().contains(&search)
            {
                continue;
            }
            found = true;
            self.forward_row(ui, rule);
            ui.add_space(4.0);
        }
        if !found {
            card().show(ui, |ui| {
                if status.rules.is_empty() {
                    ui.heading("No forwards yet");
                    ui.label("Create a forward from scratch or start with a service preset.");
                } else {
                    ui.label("No forwards match your search.");
                    if ui.link("Clear search").clicked() {
                        self.filter.clear();
                    }
                }
            });
        }
    }

    fn forward_row(&mut self, ui: &mut egui::Ui, rule: &Rule) {
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&rule.name).strong().size(17.0));
                let (status, color) = match rule.status.as_str() {
                    "running" => ("Listening", ACCENT),
                    "paused" => ("Paused", MUTED),
                    "applying" => ("Applying changes", AMBER),
                    "engine starting" => ("Engine starting", AMBER),
                    _ if rule.error.is_some() => ("Relay error", AMBER),
                    _ => ("Waiting for relay", AMBER),
                };
                ui.label(RichText::new(status).color(color));
            });
            if let Some(error) = &rule.error {
                ui.label(RichText::new(error).color(AMBER));
            }
            let ip = if rule.ip.contains(':') {
                format!("[{}]", rule.ip)
            } else {
                rule.ip.clone()
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    RichText::new(format!(
                        "{} · {ip}:{}",
                        rule.protocol.to_uppercase(),
                        rule.local_port
                    ))
                    .monospace()
                    .color(MUTED),
                );
                ui.label(RichText::new("→").color(MUTED));
                ui.label(RichText::new(&rule.endpoint).monospace().color(ACCENT));
            });
            ui.add_space(3.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button("Copy address").clicked() {
                    ui.ctx().copy_text(rule.endpoint.clone());
                    self.notice = "Public address copied.".into();
                    self.error = false;
                }
                if ui
                    .add_enabled(self.busy.is_none(), egui::Button::new("Edit"))
                    .clicked()
                {
                    self.editor = Some(ForwardForm::edit(rule));
                    self.notice.clear();
                }
                let is_paused = rule.enabled == Some(false);
                let toggle = if is_paused { "Resume" } else { "Pause" };
                if ui
                    .add_enabled(self.busy.is_none(), egui::Button::new(toggle))
                    .clicked()
                    && let Some(session) = &self.session
                {
                    self.submit(
                        Job::SetEnabled(session.clone(), rule.name.clone(), is_paused),
                        "Updating forward…",
                    );
                }
                if ui
                    .add_enabled(self.busy.is_none(), egui::Button::new("Remove"))
                    .clicked()
                {
                    self.remove = Some(rule.name.clone());
                }
            });
        });
    }

    fn forward_modal(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(form) = self.editor.as_mut() else {
            return;
        };
        let Some(status) = self.status.as_ref() else {
            self.editor = None;
            return;
        };
        let mut save = None;
        let mut cancel = false;
        let busy = self.busy.is_some();
        let response = egui::Modal::new(egui::Id::new("forward editor")).show(ctx, |ui| {
            ui.set_width(440.0);
            ui.heading(if form.original.is_some() {
                "Edit forward"
            } else {
                "New forward"
            });
            if form.original.is_none() {
                ui.menu_button("Use a preset", |ui| {
                    for (label, name, udp, port) in [
                        ("Minecraft Java · TCP 25565", "minecraft-java", false, 25565),
                        (
                            "Minecraft Bedrock · UDP 19132",
                            "minecraft-bedrock",
                            true,
                            19132,
                        ),
                        ("SSH · TCP 22", "ssh", false, 22),
                        ("Development server · TCP 3000", "dev-web", false, 3000),
                    ] {
                        if ui.button(label).clicked() {
                            form.preset(name, udp, port, status);
                            ui.close();
                        }
                    }
                });
            }
            field(ui, "Name", &mut form.name, "minecraft");
            field(ui, "Target IP", &mut form.target_ip, "127.0.0.1");
            ui.columns(2, |cols| {
                field(&mut cols[0], "Target port", &mut form.target_port, "25565");
                field(
                    &mut cols[1],
                    "Public port",
                    &mut form.public_port,
                    &format!("{}–{}", status.ports.start, status.ports.end),
                );
            });
            ui.horizontal(|ui| {
                ui.label("Protocol");
                ui.selectable_value(&mut form.udp, false, "TCP");
                ui.selectable_value(&mut form.udp, true, "UDP");
            });
            if !self.notice.is_empty() && self.error {
                ui.label(RichText::new(&self.notice).color(AMBER));
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, primary("Save forward")).clicked() {
                    save = Some((form.original.clone(), form.spec(&status.ports)));
                }
                cancel = ui.add_enabled(!busy, egui::Button::new("Cancel")).clicked();
                if busy {
                    ui.spinner();
                }
            });
        });
        if !busy && (cancel || response.should_close()) {
            self.editor = None;
        }
        if let Some((original, spec)) = save {
            match spec {
                Ok(spec) => self.submit(
                    Job::SaveForward(session.clone(), original, spec),
                    "Saving forward…",
                ),
                Err(message) => {
                    self.notice = message;
                    self.error = true;
                }
            }
        }
    }

    fn remove_modal(&mut self, ctx: &egui::Context, session: &Session) {
        let Some(name) = self.remove.clone() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("remove forward")).show(ctx, |ui| {
            ui.heading(format!("Remove {name}?"));
            ui.label("Its saved forwarding rule will be removed from this machine.");
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                confirm = ui.button("Remove forward").clicked();
            });
        });
        if cancel || confirm || response.should_close() {
            self.remove = None;
        }
        if confirm {
            self.submit(Job::Remove(session.clone(), name), "Removing forward…");
        }
    }

    fn help(&self, ui: &mut egui::Ui) {
        heading(ui, "Help", "Guides, downloads, and troubleshooting.");
        card().show(ui, |ui| {
            ui.heading("Get started");
            ui.label("Set up a relay on your VPS, import its pairing file, then choose a local service and public port.");
            ui.hyperlink_to("Read the setup guide", "https://forward-it.hackthe.world/#setup");
            ui.hyperlink_to("See desktop downloads", "https://forward-it.hackthe.world/#downloads");
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.heading("A forward is waiting for the relay");
            ui.label("Check that the relay is running, its tunnel port is reachable, and the public port is allowed. Check the target address and local service before sharing an endpoint.");
            ui.hyperlink_to("Troubleshooting FAQ", "https://forward-it.hackthe.world/#faq");
        });
    }
}

fn heading(ui: &mut egui::Ui, title: &str, description: &str) {
    ui.label(RichText::new(title).size(34.0).strong());
    ui.label(RichText::new(description).color(MUTED));
    ui.add_space(14.0);
}

fn metric(ui: &mut egui::Ui, label: &str, value: &str) {
    card().show(ui, |ui| {
        ui.set_min_size(Vec2::new(ui.available_width(), 52.0));
        ui.label(RichText::new(value).size(25.0).strong());
        ui.label(RichText::new(label).color(MUTED));
    });
}

fn uptime(seconds: u64) -> String {
    match seconds {
        0..60 => "<1 min".into(),
        60..3600 => format!("{} min", seconds / 60),
        3600..86400 => format!("{}h {}m", seconds / 3600, seconds % 3600 / 60),
        _ => format!("{}d {}h", seconds / 86400, seconds % 86400 / 3600),
    }
}
