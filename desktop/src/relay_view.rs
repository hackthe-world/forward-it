use std::path::PathBuf;

use crate::{Desktop, Job, MUTED, WARNING, card, field, primary, ssh};
use eframe::egui::{self, RichText};

#[derive(Default)]
pub(super) struct SshForm {
    pub hosts: Vec<String>,
    pub target: String,
    pub searched: bool,
    pub checked: Option<ssh::Check>,
    pub keys: Option<ssh::HostKeys>,
    pub installed: Option<PathBuf>,
    replace: bool,
    approved: bool,
}

impl Desktop {
    pub(super) fn relay(&mut self, ui: &mut egui::Ui) {
        let busy = self.busy.is_some();
        ui.add_enabled_ui(!busy, |ui| {
            card().show(ui, |ui| {
                ui.heading("1. Choose your server");
                ui.label("Use an existing SSH connection to install a relay on a Linux server you control.");
                ui.label(RichText::new("Uses your OpenSSH keys, agent, and config. Automatic setup needs root or passwordless sudo.").color(MUTED));
                if ui.button(if self.ssh.searched { "Refresh SSH hosts" } else { "Discover SSH hosts" }).clicked() {
                    self.submit(Job::DiscoverSsh, "Reading SSH host aliases…");
                }
                let old = self.ssh.target.clone();
                if !self.ssh.hosts.is_empty() {
                    egui::ComboBox::from_id_salt("ssh-host")
                        .selected_text(if self.ssh.target.is_empty() { "Choose a saved SSH host" } else { &self.ssh.target })
                        .show_ui(ui, |ui| {
                            for host in &self.ssh.hosts {
                                ui.selectable_value(&mut self.ssh.target, host.clone(), host);
                            }
                        });
                }
                field(ui, "SSH alias or user@hostname", &mut self.ssh.target, "root@203.0.113.10");
                if self.ssh.target != old {
                    self.ssh.checked = None;
                    self.ssh.keys = None;
                    self.ssh.approved = false;
                    self.ssh.replace = false;
                }
                ui.horizontal_wrapped(|ui| {
                    if ui.add_enabled(!self.ssh.target.trim().is_empty(), primary("Check connection")).clicked() {
                        self.ssh.checked = None;
                        self.ssh.approved = false;
                        self.submit(Job::CheckSsh(self.ssh.target.trim().into()), "Checking SSH connection…");
                    }
                    if ui.add_enabled(!self.ssh.target.trim().is_empty(), egui::Button::new("Verify a new host key…")).clicked() {
                        self.submit(Job::ScanSsh(self.ssh.target.trim().into()), "Reading SSH host fingerprint…");
                    }
                });
                ui.label(RichText::new("Discovery reads explicit aliases from SSH config and Include files. It does not scan your network or connect to hosts until you choose one.").small().color(MUTED));
            });
            ui.add_space(10.0);
            card().show(ui, |ui| {
                ui.heading("2. Configure the relay");
                ui.label("Use a public IP or DNS name that this desktop can reach.");
                let old = (self.relay_host.clone(), self.relay_port.clone(), self.relay_ports.clone());
                field(ui, "Public hostname or IP", &mut self.relay_host, "relay.example.com");
                ui.columns(2, |cols| {
                    field(&mut cols[0], "Agent tunnel port · TCP", &mut self.relay_port, "7000");
                    field(&mut cols[1], "Allowed public ports · TCP + UDP", &mut self.relay_ports, "20000-20100");
                });
                ui.label("IPv4 + IPv6 · required for tunnel connections and TCP/UDP forwards");
                if old != (self.relay_host.clone(), self.relay_port.clone(), self.relay_ports.clone()) {
                    self.ssh.approved = false;
                }
            });
            ui.add_space(10.0);
            if let Some(check) = self.ssh.checked.clone() {
                card().show(ui, |ui| {
                    ui.heading("3. Review and install");
                    ui.label(RichText::new(format!("{}@{} · SSH {} · Linux {}", check.host.user, check.host.hostname, check.host.port, check.arch)).monospace());
                    ui.label("Installs the bundled relay binaries in /opt/forward-it, creates the forward-it service account, writes private configuration in /var/lib/forward-it/relay, and enables the systemd service.");
                    ui.label(format!("Public endpoint: {}:{} · forwarding ports {}", self.relay_host.trim(), self.relay_port.trim(), self.relay_ports.trim()));
                    ui.label("This desktop will pair automatically and start its background service. A private recovery copy stays on this desktop.");
                    ui.label(RichText::new("Open the tunnel TCP port and the public TCP/UDP range in your server and provider firewalls. Automatic setup leaves firewall rules under your control.").color(MUTED));
                    if check.existing {
                        ui.label(RichText::new("An existing Forward It relay was found. Replacing its certificate and token disconnects other paired machines until they are re-paired.").color(WARNING));
                        ui.checkbox(&mut self.ssh.replace, "Replace this relay’s existing configuration");
                    }
                    if self.agent.is_some() {
                        ui.label("This machine’s relay pairing will be updated. Saved forwards must fit the new port range.");
                    }
                    ui.checkbox(&mut self.ssh.approved, "I approve these changes on the selected server and this desktop");
                    let allowed = self.ssh.approved && (!check.existing || self.ssh.replace) && !self.relay_host.trim().is_empty();
                    if ui.add_enabled(allowed, primary("Install relay and connect this desktop")).clicked() {
                        self.submit(Job::InstallSsh(ssh::Setup {
                            check, public_host: self.relay_host.trim().into(),
                            tunnel: self.relay_port.trim().into(), ports: self.relay_ports.trim().into(),
                            replace: self.ssh.replace,
                        }), "Installing relay over SSH…");
                    }
                });
                ui.add_space(10.0);
            }
            if let Some(pairing) = self.ssh.installed.clone() {
                card().show(ui, |ui| {
                    ui.heading("Relay installation completed");
                    ui.label(format!("Private pairing file: {}", pairing.display()));
                    ui.label("If local service setup failed, retry pairing here. Use the same private pairing file to connect another machine.");
                    if ui.button("Pair this desktop again").clicked() {
                        self.submit(Job::Pair(pairing), "Pairing this desktop…");
                    }
                });
                ui.add_space(10.0);
            }
            ui.collapsing("Manual setup · export relay files", |ui| {
                ui.label("Export the settings above and run install-relay.sh yourself on the server.");
                ui.hyperlink_to("VPS installation guide", "https://forward-it.hackthe.world/setup/");
                if ui.button("Export relay files…").clicked()
                    && let Some(parent) = rfd::FileDialog::new().pick_folder()
                {
                    self.submit(Job::Export(parent.join("forward-it-relay"), self.relay_host.trim().into(), self.relay_port.trim().into(), self.relay_ports.trim().into()), "Creating relay files…");
                }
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
        let response = egui::Modal::new(egui::Id::new("SSH host key")).show(ctx, |ui| {
            ui.set_max_width(540.0);
            ui.heading("Verify this server’s SSH key");
            ui.label(format!("{}:{}", keys.host.hostname, keys.host.port));
            ui.label(RichText::new(&keys.fingerprints).monospace());
            ui.label("Compare this SHA256 fingerprint with your server provider’s console or another trusted source. A key scan alone cannot prove that this is your server.");
            ui.horizontal(|ui| {
                cancel = ui.button("Cancel").clicked();
                trust = ui.add_enabled(self.busy.is_none(), primary("Fingerprint matches · trust this host")).clicked();
            });
        });
        if trust && let Some(keys) = self.ssh.keys.take() {
            self.submit(Job::TrustSsh(keys), "Saving the verified SSH host key…");
        } else if cancel || response.should_close() {
            self.ssh.keys = None;
        }
    }
}
