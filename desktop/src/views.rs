use super::{
    ACCENT, BACKGROUND, Desktop, ForwardForm, Job, MUTED, Page, PortForm, SURFACE, WARNING, card,
    field, primary,
};
use crate::backend::{Ports, Rule, Status};
use eframe::egui::{self, Align, Frame, Layout, Margin, RichText, Vec2};
use serde_json::{Value, json};

impl ForwardForm {
    fn edit(rules: &[Rule]) -> Self {
        let first = &rules[0];
        Self {
            original: Some(first.application_id().into()),
            name: first.application_name().into(),
            ports: rules
                .iter()
                .map(|rule| PortForm {
                    protocol: rule.protocol.clone(),
                    target_ip: rule.ip.clone(),
                    target_port: rule.local_port.to_string(),
                    public_port: rule.public_port.to_string(),
                    enabled: rule.enabled,
                })
                .collect(),
        }
    }

    fn spec(&self, ports: &Ports) -> Result<Value, String> {
        let name = self.name.trim();
        if name.is_empty() {
            return Err("Enter a name for this application.".into());
        }
        let mut mappings = Vec::new();
        for (index, row) in self.ports.iter().enumerate() {
            let local = row
                .target_port
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|p| *p > 0);
            let public = row
                .public_port
                .trim()
                .parse::<u16>()
                .ok()
                .filter(|p| (ports.start..=ports.end).contains(p));
            let (Some(local), Some(public)) = (local, public) else {
                return Err(format!(
                    "Mapping {} needs a target port and a public port in {}–{}.",
                    index + 1,
                    ports.start,
                    ports.end
                ));
            };
            let protocols: &[&str] = if row.protocol == "both" {
                &["tcp", "udp"]
            } else {
                &[row.protocol.as_str()]
            };
            for protocol in protocols {
                mappings.push(json!({"type": protocol, "localIP": row.target_ip.trim(), "localPort": local, "remotePort": public, "enabled": row.enabled }));
            }
        }
        Ok(
            json!({ "id": self.original.clone().unwrap_or_default(), "name": name, "ports": mappings }),
        )
    }

    fn preset(&mut self, name: &str, udp: bool, targets: &[u16], status: &Status) {
        self.name = name.into();
        self.ports.clear();
        let protocol = if udp { "udp" } else { "tcp" };
        for target in targets {
            let available = |port: u16| {
                !status
                    .rules
                    .iter()
                    .any(|r| r.protocol == protocol && r.public_port == port)
                    && !self.ports.iter().any(|r| r.public_port == port.to_string())
            };
            let allowed = status.ports.start..=status.ports.end;
            let suggested = if allowed.contains(target) && available(*target) {
                Some(*target)
            } else {
                allowed.into_iter().find(|port| available(*port))
            };
            self.ports.push(PortForm {
                protocol: protocol.into(),
                target_port: target.to_string(),
                public_port: suggested.map(|p| p.to_string()).unwrap_or_default(),
                ..Default::default()
            });
        }
    }
}

impl Desktop {
    pub(super) fn workspace(&mut self, ctx: &egui::Context) {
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
                    (Page::Forwards, "Applications"),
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
            });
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
                                WARNING
                            } else {
                                ACCENT
                            }));
                        }
                        match self.page {
                            Page::Overview => self.overview(ui),
                            Page::Forwards => self.forwards(ui),
                            Page::Relay => {
                                heading(
                                    ui,
                                    "Relay setup",
                                    "Install over SSH, or export files for manual setup.",
                                );
                                self.relay(ui);
                            }
                            Page::Help => self.help(ui),
                        }
                    });
            });
        self.forward_modal(ctx);
        self.remove_modal(ctx);
    }

    fn overview(&mut self, ui: &mut egui::Ui) {
        heading(
            ui,
            "Overview",
            "The agent starts at sign-in and keeps forwarding when you close the app.",
        );
        if self.agent.is_none() {
            card().show(ui, |ui| {
                ui.heading("Connect this machine to your relay");
                ui.label("Set up a Linux VPS over SSH, or import pairing.json from an existing relay.");
                ui.add_space(8.0);
                if ui.add_enabled(self.busy.is_none(), primary("Import pairing file…")).clicked()
                    && let Some(file) = rfd::FileDialog::new()
                        .add_filter("Relay pairing file", &["json"]).pick_file()
                {
                    self.submit(Job::Pair(file), "Pairing this machine…");
                }
                ui.add_space(8.0);
                if ui.link("Set up a relay over SSH").clicked() {
                    self.page = Page::Relay;
                }
                ui.hyperlink_to("VPS installation guide", "https://forward-it.hackthe.world/setup/");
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
                    ui.label(RichText::new(&self.status_error).color(WARNING));
                }
            }
            ui.add_space(8.0);
            if ui
                .add_enabled(
                    self.busy.is_none(),
                    egui::Button::new("Update relay pairing…"),
                )
                .clicked()
                && let Some(file) = rfd::FileDialog::new()
                    .add_filter("Relay pairing file", &["json"])
                    .pick_file()
            {
                self.submit(Job::Pair(file), "Updating relay pairing…");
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
            metric(&mut cols[0], "Listening ports", &listening.to_string());
            metric(&mut cols[1], "Paused ports", &paused.to_string());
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
            if ui.button("Manage applications").clicked() {
                self.page = Page::Forwards;
            }
        });
    }

    fn forwards(&mut self, ui: &mut egui::Ui) {
        heading(
            ui,
            "Applications",
            "Manage applications with one or more TCP and UDP port mappings.",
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
                    .add_enabled(self.busy.is_none(), primary("New application"))
                    .clicked()
                {
                    self.editor = Some(ForwardForm::default());
                    self.notice.clear();
                }
            });
        });
        if status.pending {
            ui.label(
                RichText::new("Saved changes are waiting for the tunnel engine.").color(WARNING),
            );
        }
        let search = self.filter.trim().to_lowercase();
        let mut found = false;
        let mut groups: Vec<Vec<Rule>> = Vec::new();
        for rule in &status.rules {
            if let Some(group) = groups
                .iter_mut()
                .find(|group| group[0].application_id() == rule.application_id())
            {
                group.push(rule.clone());
            } else {
                groups.push(vec![rule.clone()]);
            }
        }
        for rules in groups {
            if !search.is_empty()
                && !rules.iter().any(|rule| {
                    [
                        rule.application_name(),
                        rule.protocol.as_str(),
                        rule.endpoint.as_str(),
                        rule.ip.as_str(),
                    ]
                    .iter()
                    .any(|value| value.to_lowercase().contains(&search))
                        || rule.local_port.to_string().contains(&search)
                })
            {
                continue;
            }
            found = true;
            self.application_row(ui, &rules);
            ui.add_space(4.0);
        }
        if !found {
            card().show(ui, |ui| {
                if status.rules.is_empty() {
                    ui.heading("No applications yet");
                    ui.label("Add an application, then add every port it needs.");
                } else {
                    ui.label("No applications match your search.");
                    if ui.link("Clear search").clicked() {
                        self.filter.clear();
                    }
                }
            });
        }
    }

    fn application_row(&mut self, ui: &mut egui::Ui, rules: &[Rule]) {
        let first = &rules[0];
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(first.application_name()).strong().size(17.0));
                ui.label(RichText::new(format!("{} port mappings", rules.len())).color(MUTED));
            });
            for rule in rules {
                let ip = if rule.ip.contains(':') {
                    format!("[{}]", rule.ip)
                } else {
                    rule.ip.clone()
                };
                ui.horizontal_wrapped(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "{} · {ip}:{} → {}",
                            rule.protocol.to_uppercase(),
                            rule.local_port,
                            rule.endpoint
                        ))
                        .monospace(),
                    );
                    ui.label(RichText::new(&rule.status).color(if rule.error.is_some() {
                        WARNING
                    } else {
                        MUTED
                    }));
                    if ui
                        .small_button("Copy")
                        .on_hover_text("Copy this public address")
                        .clicked()
                    {
                        ui.ctx().copy_text(rule.endpoint.clone());
                        self.notice = "Public address copied.".into();
                        self.error = false;
                    }
                });
                if let Some(error) = &rule.error {
                    ui.label(RichText::new(error).color(WARNING));
                }
            }
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_enabled(self.busy.is_none(), egui::Button::new("Edit application"))
                    .clicked()
                {
                    self.editor = Some(ForwardForm::edit(rules));
                    self.notice.clear();
                }
                let paused = rules.iter().all(|rule| rule.enabled == Some(false));
                if ui
                    .add_enabled(
                        self.busy.is_none(),
                        egui::Button::new(if paused { "Resume all" } else { "Pause all" }),
                    )
                    .clicked()
                {
                    self.submit(
                        Job::SetEnabled(first.application_id().into(), paused),
                        "Updating application…",
                    );
                }
                if ui
                    .add_enabled(self.busy.is_none(), egui::Button::new("Remove application"))
                    .clicked()
                {
                    self.remove = Some(first.application_id().into());
                }
            });
        });
    }

    fn forward_modal(&mut self, ctx: &egui::Context) {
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
                "Edit application"
            } else {
                "New application"
            });
            if form.original.is_none() {
                ui.menu_button("Use a preset", |ui| {
                    for (label, name, udp, ports) in [
                        (
                            "Minecraft Java · TCP 25565",
                            "Minecraft Java",
                            false,
                            &[25565][..],
                        ),
                        (
                            "Minecraft Bedrock · UDP 19132",
                            "Minecraft Bedrock",
                            true,
                            &[19132][..],
                        ),
                        (
                            "Valheim · UDP 2456–2458",
                            "Valheim",
                            true,
                            &[2456, 2457, 2458][..],
                        ),
                        ("SSH · TCP 22", "SSH", false, &[22][..]),
                        (
                            "Development server · TCP 3000",
                            "Development server",
                            false,
                            &[3000][..],
                        ),
                    ] {
                        if ui.button(label).clicked() {
                            form.preset(name, udp, ports, status);
                            ui.close();
                        }
                    }
                });
            }
            field(ui, "Application name", &mut form.name, "My server");
            let mut remove = None;
            let removable = form.ports.len() > 1;
            egui::ScrollArea::vertical()
                .max_height(330.0)
                .show(ui, |ui| {
                    for (index, row) in form.ports.iter_mut().enumerate() {
                        ui.push_id(index, |ui| {
                            card().show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.strong(format!("Port mapping {}", index + 1));
                                    if ui
                                        .add_enabled(
                                            removable && !busy,
                                            egui::Button::new("Remove"),
                                        )
                                        .clicked()
                                    {
                                        remove = Some(index);
                                    }
                                });
                                field(
                                    ui,
                                    "Target IP · IPv4 or IPv6",
                                    &mut row.target_ip,
                                    "127.0.0.1 or ::1",
                                );
                                ui.columns(2, |cols| {
                                    field(
                                        &mut cols[0],
                                        "Target port",
                                        &mut row.target_port,
                                        "25565",
                                    );
                                    field(
                                        &mut cols[1],
                                        "Public port",
                                        &mut row.public_port,
                                        &format!("{}–{}", status.ports.start, status.ports.end),
                                    );
                                });
                                ui.horizontal(|ui| {
                                    ui.selectable_value(&mut row.protocol, "tcp".into(), "TCP");
                                    ui.selectable_value(&mut row.protocol, "udp".into(), "UDP");
                                    ui.selectable_value(
                                        &mut row.protocol,
                                        "both".into(),
                                        "TCP + UDP",
                                    );
                                });
                            });
                        });
                    }
                });
            if let Some(index) = remove {
                form.ports.remove(index);
            }
            if ui
                .add_enabled(
                    !busy && form.ports.len() < 64,
                    egui::Button::new("Add port mapping"),
                )
                .clicked()
            {
                form.ports.push(PortForm::default());
            }
            ui.label(
                RichText::new(
                    "Every public mapping accepts IPv4 and IPv6. All mappings are saved together.",
                )
                .small()
                .color(MUTED),
            );
            if !self.notice.is_empty() && self.error {
                ui.label(RichText::new(&self.notice).color(WARNING));
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!busy, primary("Save application")).clicked() {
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
                Ok(spec) => self.submit(Job::SaveForward(original, spec), "Saving application…"),
                Err(message) => {
                    self.notice = message;
                    self.error = true;
                }
            }
        }
    }

    fn remove_modal(&mut self, ctx: &egui::Context) {
        let Some(name) = self.remove.clone() else {
            return;
        };
        let mut confirm = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("remove forward")).show(ctx, |ui| {
            let label = self
                .status
                .as_ref()
                .and_then(|status| {
                    status
                        .rules
                        .iter()
                        .find(|rule| rule.application_id() == name)
                })
                .map(|rule| rule.application_name())
                .unwrap_or("application");
            ui.heading(format!("Remove {label}?"));
            ui.label(
                "All of this application’s saved port mappings will be removed from this machine.",
            );
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                confirm = ui.button("Remove application").clicked();
            });
        });
        if cancel || confirm || response.should_close() {
            self.remove = None;
        }
        if confirm {
            self.submit(Job::Remove(name), "Removing application…");
        }
    }

    fn help(&self, ui: &mut egui::Ui) {
        heading(ui, "Help", "Guides, downloads, and troubleshooting.");
        card().show(ui, |ui| {
            ui.heading("Get started");
            ui.label("Install a relay over SSH or import its pairing file, then add an application with the TCP and UDP ports it needs.");
            ui.hyperlink_to("Read the setup guide", "https://forward-it.hackthe.world/setup/");
            ui.hyperlink_to("See desktop downloads", "https://forward-it.hackthe.world/download/");
        });
        ui.add_space(8.0);
        card().show(ui, |ui| {
            ui.heading("A forward is waiting for the relay");
            ui.label("Check that the relay is running, its tunnel port is reachable, and the public port is allowed. Check the target address and local service before sharing an endpoint.");
            ui.hyperlink_to("Troubleshooting FAQ", "https://forward-it.hackthe.world/help/");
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

#[cfg(test)]
mod application_tests {
    use super::*;

    #[test]
    fn mixed_protocol_application_expands_both_and_preserves_identity() {
        let form = ForwardForm {
            original: Some("app-existing".into()),
            name: "Game server".into(),
            ports: vec![
                PortForm {
                    protocol: "both".into(),
                    target_ip: "::1".into(),
                    target_port: "7777".into(),
                    public_port: "20000".into(),
                    enabled: Some(false),
                },
                PortForm {
                    protocol: "udp".into(),
                    target_ip: "127.0.0.1".into(),
                    target_port: "7778".into(),
                    public_port: "20001".into(),
                    enabled: None,
                },
            ],
        };
        let spec = form
            .spec(&Ports {
                start: 20000,
                end: 20100,
            })
            .unwrap();
        assert_eq!(spec["id"], "app-existing");
        let ports = spec["ports"].as_array().unwrap();
        assert_eq!(ports.len(), 3);
        assert_eq!(ports[0]["type"], "tcp");
        assert_eq!(ports[1]["type"], "udp");
        assert_eq!(ports[0]["localIP"], "::1");
        assert_eq!(ports[0]["enabled"], false);
        assert_eq!(ports[2]["remotePort"], 20001);
    }
}
