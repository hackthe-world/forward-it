use std::path::PathBuf;

use crate::{
    Desktop, Job, ssh,
    theme::{self, ChipTone, StyledButton},
};
use eframe::egui::{self, Align, Layout, RichText};

#[derive(Default)]
pub(super) struct SshForm {
    pub settings: crate::ssh_settings::Settings,
    public: String,
    message: String,
    pub hosts: Vec<String>,
    pub target: String,
    pub searched: bool,
    pub checked: Option<ssh::Check>,
    pub keys: Option<ssh::HostKeys>,
    pub installed: Option<PathBuf>,
    replace: bool,
    approved: bool,
}

impl SshForm {
    pub fn load() -> Self {
        match crate::ssh_settings::Settings::load() {
            Ok(settings) => Self {
                settings,
                ..Default::default()
            },
            Err(e) => Self {
                message: format!("Could not load SSH settings: {e}"),
                ..Default::default()
            },
        }
    }
    fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        use crate::ssh_settings::Auth;
        let old = self.settings.clone();
        let s = &mut self.settings;
        ui.horizontal_wrapped(|ui| {
            ui.label("SSH client");
            ui.selectable_value(&mut s.system, false, "Built-in");
            ui.selectable_value(&mut s.system, true, "System ssh");
        });
        if s.system {
            ui.label("Uses OpenSSH config, aliases and jump hosts.");
        } else {
            ui.horizontal_wrapped(|ui| {
                ui.label("Port");
                ui.add(egui::DragValue::new(&mut s.port).range(1..=65535));
                ui.selectable_value(&mut s.auth, Auth::App, "Forward It key");
                ui.selectable_value(&mut s.auth, Auth::File, "Identity file");
                ui.selectable_value(&mut s.auth, Auth::Agent, "SSH agent");
            });
            match s.auth {
                Auth::File => {
                    if ui.button("Choose identity file…").clicked()
                        && let Some(path) = picker()
                    {
                        s.identity = path;
                    }
                    ui.label(s.identity.display().to_string());
                }
                Auth::Agent => {
                    ui.label("Uses SSH_AUTH_SOCK from the desktop environment.");
                }
                Auth::App => {
                    ui.label("Add the public key to the server’s ~/.ssh/authorized_keys. Existing app keys cannot be overwritten.");
                    ui.horizontal_wrapped(|ui| {
                        let result = if ui.button("Show public key").clicked() {
                            Some(ssh::key("public", None))
                        } else if ui.button("Generate Ed25519").clicked() {
                            Some(ssh::key("generate", None))
                        } else if ui.button("Import private key…").clicked() {
                            picker().map(|p| ssh::key("import", Some(&p)))
                        } else {
                            None
                        };
                        if let Some(result) = result {
                            match result {
                                Ok(key) => {
                                    self.public = key;
                                    self.message.clear()
                                }
                                Err(e) => self.message = e.to_string(),
                            }
                        }
                        if !self.public.is_empty() && ui.button("Copy public key").clicked() {
                            ui.ctx().copy_text(self.public.clone());
                        }
                    });
                    if !self.public.is_empty() {
                        ui.monospace(&self.public);
                    }
                }
            }
        }
        let changed = old != *s;
        if changed {
            self.message = s
                .save()
                .err()
                .map(|e| format!("Could not save SSH settings: {e}"))
                .unwrap_or_default();
        }
        if !self.message.is_empty() {
            ui.label(&self.message);
        }
        changed
    }
}
fn picker() -> Option<PathBuf> {
    let mut dialog = rfd::FileDialog::new();
    if let Some(home) = dirs::home_dir() {
        dialog = dialog.set_directory(home.join(".ssh"));
    }
    dialog.pick_file()
}
impl Desktop {
    pub(super) fn relay(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            // Step 1: Choose your server
            theme::card_frame().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                theme::step_heading(ui, 1, "Choose your server");
                ui.label(
                    RichText::new(
                        "Use an existing SSH connection to install a relay on a Linux server you control.",
                    )
                    .size(13.5)
                    .color(theme::INK),
                );
                ui.label(
                    RichText::new(
                        "Automatic setup needs root or passwordless sudo.",
                    )
                    .size(12.5)
                    .color(theme::MUTED),
                );

                let old = self.ssh.target.clone();
                let changed = self.ssh.controls(ui);
                if self.ssh.settings.system {
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui
                            .add(StyledButton::secondary(if self.ssh.searched {
                                "Refresh SSH hosts"
                            } else {
                                "Discover SSH hosts"
                            }))
                            .clicked()
                        {
                            self.submit(Job::DiscoverSsh, "Reading SSH host aliases…");
                        }
                        if !self.ssh.hosts.is_empty() {
                            egui::ComboBox::from_id_salt("ssh-host")
                                .width(240.0)
                                .selected_text(if self.ssh.target.is_empty() {
                                    "Choose a saved SSH host"
                                } else {
                                    &self.ssh.target
                                })
                                .show_ui(ui, |ui| {
                                    for host in &self.ssh.hosts {
                                        ui.selectable_value(&mut self.ssh.target, host.clone(), host);
                                    }
                                });
                        }
                    });
                }
                theme::mono_field(
                    ui,
                    if self.ssh.settings.system { "SSH alias or user@hostname" } else { "user@hostname" },
                    &mut self.ssh.target,
                    "root@203.0.113.10",
                    None,
                );
                if changed || self.ssh.target != old {
                    self.ssh.checked = None;
                    self.ssh.keys = None;
                    self.ssh.approved = false;
                    self.ssh.replace = false;
                }

                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    let has_target = !self.ssh.target.trim().is_empty();
                    if ui
                        .add_enabled(has_target, StyledButton::primary("Check connection"))
                        .clicked()
                    {
                        self.ssh.checked = None;
                        self.ssh.approved = false;
                        self.submit(
                            Job::CheckSsh(self.ssh.target.trim().into(), self.ssh.settings.clone()),
                            "Checking SSH connection…",
                        );
                    }
                    if ui
                        .add_enabled(
                            has_target,
                            StyledButton::secondary("Verify a new host key…"),
                        )
                        .clicked()
                    {
                        self.submit(
                            Job::ScanSsh(self.ssh.target.trim().into(), self.ssh.settings.clone()),
                            "Reading SSH host fingerprint…",
                        );
                    }
                });
                if self.ssh.settings.system {
                    ui.label(
                        RichText::new(
                            "Discovery reads explicit aliases from SSH config and Include files. It does not scan your network or connect to hosts until you choose one.",
                        )
                        .size(11.5)
                        .color(theme::SOFT),
                    );
                }
            });

            ui.add_space(12.0);

            // Step 2: Configure the relay
            theme::card_frame().show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 10.0;
                theme::step_heading(ui, 2, "Configure the relay");
                ui.label(
                    RichText::new("Use a public IP or DNS name that this desktop can reach.")
                        .size(13.0)
                        .color(theme::MUTED),
                );

                let old = (
                    self.relay_host.clone(),
                    self.relay_port.clone(),
                    self.relay_ports.clone(),
                );
                theme::mono_field(
                    ui,
                    "Public hostname or IP",
                    &mut self.relay_host,
                    "relay.example.com",
                    None,
                );
                ui.columns(2, |cols| {
                    cols[0].vertical(|ui| {
                        theme::mono_field(
                            ui,
                            "Agent tunnel port · TCP",
                            &mut self.relay_port,
                            "7000",
                            None,
                        );
                    });
                    cols[1].vertical(|ui| {
                        theme::mono_field(
                            ui,
                            "Allowed public ports · TCP + UDP",
                            &mut self.relay_ports,
                            "20000-20100",
                            None,
                        );
                    });
                });

                ui.add_space(2.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    theme::status_chip(ui, "IPv4 + IPv6", ChipTone::Accent);
                    ui.label(
                        RichText::new(
                            "Dual-stack is always required for tunnel connections and TCP/UDP forwards.",
                        )
                        .size(12.0)
                        .color(theme::MUTED),
                    );
                });

                if old
                    != (
                        self.relay_host.clone(),
                        self.relay_port.clone(),
                        self.relay_ports.clone(),
                    )
                {
                    self.ssh.approved = false;
                }
            });

            ui.add_space(12.0);

            // Step 3: Review and install (once checked)
            if let Some(check) = self.ssh.checked.clone() {
                theme::card_frame().show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 10.0;
                    theme::step_heading(ui, 3, "Review and install");

                    theme::subcard_frame().show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 6.0;
                        theme::spec_row(
                            ui,
                            "Server",
                            &format!(
                                "{}@{} · SSH {}",
                                check.host.user, check.host.hostname, check.host.port
                            ),
                            true,
                        );
                        theme::hairline(ui);
                        theme::spec_row(ui, "Architecture", &format!("Linux {}", check.arch), true);
                        theme::hairline(ui);
                        theme::spec_row(
                            ui,
                            "Relay status",
                            &if check.existing {
                                match check.version.as_deref() {
                                    Some(ver) => format!("Installed ({ver})"),
                                    None => "Existing installation detected".into(),
                                }
                            } else {
                                "Fresh installation".into()
                            },
                            true,
                        );
                        theme::hairline(ui);
                        theme::spec_row(
                            ui,
                            "Public endpoint",
                            &format!("{}:{}", self.relay_host.trim(), self.relay_port.trim()),
                            true,
                        );
                        theme::hairline(ui);
                        theme::spec_row(
                            ui,
                            "Forwarding ports",
                            &format!("{} (TCP + UDP, IPv4 + IPv6)", self.relay_ports.trim()),
                            true,
                        );
                    });

                    ui.label(
                        RichText::new(
                            "Installs the bundled relay binaries in /opt/forward-it, creates the forward-it service account, writes private configuration in /var/lib/forward-it/relay, and enables the systemd service.",
                        )
                        .size(13.0)
                        .color(theme::INK),
                    );
                    ui.label(
                        RichText::new(
                            "This desktop will pair automatically and start its background service. A private recovery copy stays on this desktop.",
                        )
                        .size(12.5)
                        .color(theme::MUTED),
                    );
                    ui.label(
                        RichText::new(
                            "Open the tunnel TCP port and the public TCP/UDP range in your server and provider firewalls. Automatic setup leaves firewall rules under your control.",
                        )
                        .size(12.0)
                        .color(theme::SOFT),
                    );

                    if check.existing {
                        theme::share_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.spacing_mut().item_spacing.y = 6.0;
                            ui.label(theme::text_medium(
                                format!(
                                    "Upgrade existing relay to v{} (keep pairing & keys)",
                                    env!("CARGO_PKG_VERSION")
                                ),
                                14.0,
                                theme::STRONG,
                            ));
                            ui.label(
                                RichText::new(
                                    "Updates /opt/forward-it binaries while preserving existing TLS certificates, token, and all paired machines.",
                                )
                                .size(12.5)
                                .color(theme::MUTED),
                            );
                            if ui
                                .add_enabled(
                                    self.ssh.approved,
                                    StyledButton::primary("Upgrade relay binaries"),
                                )
                                .clicked()
                            {
                                self.submit(
                                    Job::UpgradeSsh(check.clone()),
                                    "Upgrading relay binaries over SSH…",
                                );
                            }
                        });
                        theme::warn_frame().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new(
                                    "Or replace configuration: rotating the relay’s certificate and token disconnects other paired machines until they are re-paired.",
                                )
                                .size(12.5)
                                .color(theme::WARN),
                            );
                            ui.add_space(6.0);
                            ui.checkbox(
                                &mut self.ssh.replace,
                                "Replace this relay’s existing configuration",
                            );
                        });
                    }

                    if self.agent.is_some() {
                        ui.label(
                            RichText::new(
                                "This machine’s relay pairing will be updated. Saved forwards must fit the new port range.",
                            )
                            .size(12.5)
                            .color(theme::ACCENT_TEXT),
                        );
                    }

                    ui.checkbox(
                        &mut self.ssh.approved,
                        "I approve these changes on the selected server and this desktop",
                    );
                    let allowed = self.ssh.approved
                        && (!check.existing || self.ssh.replace)
                        && !self.relay_host.trim().is_empty();
                    if ui
                        .add_enabled(
                            allowed,
                            StyledButton::primary("Install relay and connect this desktop"),
                        )
                        .clicked()
                    {
                        self.submit(
                            Job::InstallSsh(ssh::Setup {
                                check,
                                public_host: self.relay_host.trim().into(),
                                tunnel: self.relay_port.trim().into(),
                                ports: self.relay_ports.trim().into(),
                                replace: self.ssh.replace,
                            }),
                            "Installing relay over SSH…",
                        );
                    }
                });
                ui.add_space(12.0);
            }

            if let Some(pairing) = self.ssh.installed.clone() {
                theme::sage_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.label(theme::text_medium(
                        "Relay installation completed",
                        15.0,
                        theme::SAGE,
                    ));
                    ui.label(theme::text_mono(
                        format!("Private pairing file: {}", pairing.display()),
                        12.0,
                        theme::INK,
                    ));
                    ui.label(
                        RichText::new(
                            "If local service setup failed, retry pairing here. Use the same private pairing file to connect another machine.",
                        )
                        .size(12.5)
                        .color(theme::MUTED),
                    );
                    if ui
                        .add(StyledButton::secondary("Pair this desktop again").small())
                        .clicked()
                    {
                        self.submit(Job::Pair(pairing), "Pairing this desktop…");
                    }
                });
                ui.add_space(12.0);
            }

            // Manual setup: direct terminal ssh command or file export
            theme::card_frame().show(ui, |ui| {
                egui::CollapsingHeader::new(theme::text_medium(
                    "Manual setup · run ssh in your terminal or export files",
                    14.0,
                    theme::INK,
                ))
                .default_open(false)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    ui.add_space(6.0);

                    let ssh_target = self.ssh.target.trim();
                    let relay_host = if self.relay_host.trim().is_empty() {
                        ssh_target
                            .split_once('@')
                            .map(|(_, h)| h)
                            .unwrap_or(ssh_target)
                    } else {
                        self.relay_host.trim()
                    };
                    let install_cmd = ssh::terminal_install_command(
                        ssh_target,
                        relay_host,
                        self.relay_port.trim(),
                        self.relay_ports.trim(),
                        &self.ssh.settings,
                    );
                    let fetch_cmd =
                        ssh::terminal_fetch_pairing_command(ssh_target, &self.ssh.settings);

                    ui.label(theme::text_medium(
                        "Run ssh directly in your terminal",
                        13.5,
                        theme::STRONG,
                    ));
                    ui.label(
                        RichText::new(
                            "For password logins, encrypted SSH keys, interactive sudo, or custom terminal SSH workflows, run this command yourself, then fetch ~/pairing.json and import it in Overview.",
                        )
                        .size(12.5)
                        .color(theme::MUTED),
                    );
                    theme::code_frame().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(theme::text_mono(&install_cmd, 11.5, theme::INK))
                                .wrap(),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        if ui
                            .add(StyledButton::ink("Copy ssh install command").small())
                            .clicked()
                        {
                            ui.ctx().copy_text(install_cmd.clone());
                            self.set_notice(
                                "SSH command copied",
                                "Run it in your terminal, then fetch ~/pairing.json and import it in Overview.",
                            );
                        }
                        if ui
                            .add(StyledButton::secondary("Copy pairing fetch (scp)").small())
                            .clicked()
                        {
                            ui.ctx().copy_text(fetch_cmd.clone());
                            self.set_notice(
                                "Pairing fetch command copied",
                                "Run this after install finishes, then import ./pairing.json in Overview.",
                            );
                        }
                    });

                    ui.add_space(4.0);
                    theme::hairline(ui);
                    ui.add_space(4.0);

                    ui.label(theme::text_medium(
                        "Or export relay files",
                        13.5,
                        theme::STRONG,
                    ));
                    ui.label(
                        RichText::new(
                            "Export the settings above into a forward-it-relay/ folder and run install-relay.sh yourself on the server.",
                        )
                        .size(12.5)
                        .color(theme::MUTED),
                    );
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        if ui
                            .add(StyledButton::secondary("Export relay files…"))
                            .clicked()
                            && let Some(parent) = rfd::FileDialog::new().pick_folder()
                        {
                            self.submit(
                                Job::Export(
                                    parent.join("forward-it-relay"),
                                    self.relay_host.trim().into(),
                                    self.relay_port.trim().into(),
                                    self.relay_ports.trim().into(),
                                ),
                                "Creating relay files…",
                            );
                        }
                        ui.hyperlink_to(
                            theme::text_medium("VPS installation guide ↗", 13.0, theme::ACCENT),
                            "https://forward-it.hackthe.world/setup/",
                        );
                    });
                });
            });
        });

        self.ssh_key_dialog(ui.ctx());
    }

    fn ssh_key_dialog(&mut self, ctx: &egui::Context) {
        let Some(keys) = &self.ssh.keys else {
            return;
        };
        let mut trust = false;
        let mut cancel = false;
        let response = egui::Modal::new(egui::Id::new("SSH host key"))
            .frame(theme::modal_frame())
            .show(ctx, |ui| {
                ui.set_width(500.0);
                ui.spacing_mut().item_spacing.y = 10.0;
                ui.label(theme::text_medium(
                    "Verify this server’s SSH key",
                    17.0,
                    theme::STRONG,
                ));
                ui.label(theme::text_mono(
                    format!("{}:{}", keys.host.hostname, keys.host.port),
                    13.0,
                    theme::ACCENT_TEXT,
                ));

                theme::code_frame().show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(theme::text_mono(keys.fingerprints.trim(), 12.0, theme::INK));
                });

                ui.label(
                    RichText::new(
                        "Compare this SHA256 fingerprint with your server provider’s console or another trusted source. A key scan alone cannot prove that this is your server.",
                    )
                    .size(12.5)
                    .color(theme::MUTED),
                );
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    trust = ui
                        .add_enabled(
                            self.busy.is_none(),
                            StyledButton::primary("Fingerprint matches · trust this host"),
                        )
                        .clicked();
                    cancel = ui.add(StyledButton::secondary("Cancel")).clicked();
                });
            });
        if trust && let Some(keys) = self.ssh.keys.take() {
            self.submit(Job::TrustSsh(keys), "Saving the verified SSH host key…");
        } else if cancel || response.should_close() {
            self.ssh.keys = None;
        }
    }
}
