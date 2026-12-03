#![cfg_attr(windows, windows_subsystem = "windows")]

mod backend;
mod platform;

use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use backend::{AgentSettings, Clerk, Result, Session, Status};
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, Stroke, TextEdit, Vec2};
use serde_json::{Value, json};

const ACCENT: Color32 = Color32::from_rgb(150, 230, 204);
const MUTED: Color32 = Color32::from_rgb(156, 175, 186);
const BACKGROUND: Color32 = Color32::from_rgb(18, 26, 35);
const SURFACE: Color32 = Color32::from_rgb(25, 37, 48);
const LINE: Color32 = Color32::from_rgb(45, 62, 73);

enum Job {
    Login(Clerk, Option<String>),
    Pair(Clerk, Session, Option<PathBuf>),
    Start,
    Stop,
    Status(Session),
    Add(Session, Value),
    Remove(Session, String),
    Export(PathBuf, String, bool, String, String),
}

enum Change {
    SignedIn(Session),
    Paired,
    Status(Status),
    Notice(String),
}

fn perform(dir: &std::path::Path, job: Job) -> Result<Change> {
    match job {
        Job::Login(clerk, owner) => {
            let session = backend::login(&clerk)?;
            if owner.is_some_and(|owner| owner != session.subject) {
                return Err("Sign in with the Clerk account that paired this agent.".into());
            }
            Ok(Change::SignedIn(session))
        }
        Job::Pair(clerk, session, pairing) => {
            if pairing.is_none() && dir.join("control.json").exists() {
                platform::stop(dir)?;
            }
            backend::enroll(dir, &clerk, &session, pairing.as_deref())?;
            Ok(Change::Paired)
        }
        Job::Start => {
            platform::start(dir)?;
            Ok(Change::Notice("Forward It service started.".into()))
        }
        Job::Stop => {
            platform::stop(dir)?;
            Ok(Change::Notice("Forward It service stopped.".into()))
        }
        Job::Status(session) => Ok(Change::Status(backend::status(dir, &session)?)),
        Job::Add(session, spec) => {
            backend::json_request(dir, "add", &session, "rule", spec)?;
            Ok(Change::Notice("Forward added.".into()))
        }
        Job::Remove(session, name) => {
            backend::json_request(dir, "remove", &session, "name", json!(name))?;
            Ok(Change::Notice("Forward removed.".into()))
        }
        Job::Export(path, host, dual, port, range) => {
            backend::relay_export(
                &path,
                &host,
                if dual { "::" } else { "0.0.0.0" },
                &port,
                &range,
            )?;
            Ok(Change::Notice(format!(
                "Relay files saved to {}",
                path.display()
            )))
        }
    }
}

struct ForwardForm {
    name: String,
    udp: bool,
    target_ip: String,
    target_port: String,
    public_port: String,
}

impl Default for ForwardForm {
    fn default() -> Self {
        Self {
            name: String::new(),
            udp: false,
            target_ip: "127.0.0.1".into(),
            target_port: String::new(),
            public_port: String::new(),
        }
    }
}

struct Desktop {
    agent: Option<AgentSettings>,
    dir: PathBuf,
    clerk: Clerk,
    session: Option<Session>,
    job: Sender<Job>,
    results: Receiver<(bool, Result<Change>)>,
    busy: Option<&'static str>,
    polling: bool,
    next_poll: Instant,
    relay_tab: bool,
    status: Option<Status>,
    status_error: String,
    notice: String,
    error: bool,
    form: ForwardForm,
    relay_host: String,
    relay_ports: String,
    relay_port: String,
    dual: bool,
}

impl Desktop {
    fn new(ctx: &egui::Context) -> Result<Self> {
        let dir = backend::agent_dir()?;
        let agent = backend::settings(&dir)?;
        let clerk = agent
            .as_ref()
            .and_then(|settings| settings.clerk.as_ref())
            .map_or_else(Clerk::default, |owner| owner.clerk.clone());
        let (job, queue) = mpsc::channel();
        let (report, results) = mpsc::channel();
        let context = ctx.clone();
        let worker_dir = dir.clone();
        thread::spawn(move || {
            while let Ok(job) = queue.recv() {
                let polling = matches!(job, Job::Status(_));
                if report.send((polling, perform(&worker_dir, job))).is_err() {
                    break;
                }
                context.request_repaint();
            }
        });
        Ok(Self {
            agent,
            dir,
            clerk,
            session: None,
            job,
            results,
            busy: None,
            polling: false,
            next_poll: Instant::now(),
            relay_tab: false,
            status: None,
            status_error: String::new(),
            notice: String::new(),
            error: false,
            form: ForwardForm::default(),
            relay_host: String::new(),
            relay_ports: "20000-20100".into(),
            relay_port: "7000".into(),
            dual: true,
        })
    }

    fn submit(&mut self, job: Job, label: &'static str) {
        self.notice.clear();
        self.error = false;
        if self.job.send(job).is_ok() {
            self.busy = Some(label);
        }
    }

    fn collect(&mut self, ctx: &egui::Context) {
        while let Ok((poll, result)) = self.results.try_recv() {
            if poll {
                self.polling = false;
                if self.session.is_some() {
                    match result {
                        Ok(Change::Status(status)) => self.status = Some(status),
                        Err(err) => {
                            self.status = None;
                            self.status_error = err.to_string();
                            if self.status_error.contains("Clerk sign-in expired") {
                                self.session = None;
                                self.notice = "Your Clerk session expired. Sign in again.".into();
                                self.error = true;
                            }
                        }
                        _ => {}
                    }
                }
                continue;
            }
            self.busy = None;
            self.next_poll = Instant::now();
            match result {
                Ok(Change::SignedIn(session)) => self.session = Some(session),
                Ok(Change::Paired) => match backend::settings(&self.dir) {
                    Ok(settings) => {
                        self.agent = settings;
                        self.submit(Job::Start, "Starting the service…");
                    }
                    Err(err) => {
                        self.notice = err.to_string();
                        self.error = true;
                    }
                },
                Ok(Change::Notice(msg)) => self.notice = msg,
                Ok(Change::Status(_)) => {}
                Err(err) => {
                    self.notice = err.to_string();
                    self.error = true;
                }
            }
        }
        if self
            .agent
            .as_ref()
            .is_some_and(|settings| settings.clerk.is_some())
            && let Some(session) = &self.session
        {
            if self.busy.is_none() && !self.polling && Instant::now() >= self.next_poll {
                self.polling = self.job.send(Job::Status(session.clone())).is_ok();
                self.next_poll = Instant::now() + Duration::from_secs(3);
            }
            ctx.request_repaint_after(Duration::from_millis(300));
        }
    }

    fn sign_in(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.heading("Sign in");
            ui.label("Use Google, GitHub, or another sign-in method from your Clerk account.");
            ui.add_space(10.0);
            if ui
                .add_enabled(self.busy.is_none(), primary("Sign in with Clerk"))
                .clicked()
            {
                let owner = self
                    .agent
                    .as_ref()
                    .and_then(|settings| settings.clerk.as_ref())
                    .map(|owner| owner.subject.clone());
                self.submit(
                    Job::Login(self.clerk.clone(), owner),
                    "Complete sign-in in your browser…",
                );
            }
            if self
                .agent
                .as_ref()
                .is_none_or(|settings| settings.clerk.is_none())
            {
                ui.add_space(6.0);
                ui.collapsing("Clerk configuration", |ui| {
                    field(
                        ui,
                        "Discovery URL",
                        &mut self.clerk.discovery_url,
                        "https://…",
                    );
                    field(ui, "Public client ID", &mut self.clerk.client_id, "");
                });
            }
        });
    }

    fn forwarding(&mut self, ui: &mut egui::Ui, session: &Session) {
        let paired = self
            .agent
            .as_ref()
            .is_some_and(|settings| settings.clerk.is_some());
        if !paired {
            let migrating = self.agent.is_some();
            card().show(ui, |ui| {
                ui.heading(if migrating {
                    "Link your existing agent"
                } else {
                    "Pair this machine"
                });
                ui.label(if migrating {
                    "Link this Clerk account to the agent and its saved forwards."
                } else {
                    "Import the pairing file from the relay that will receive public traffic."
                });
                ui.add_space(10.0);
                let button = if migrating {
                    "Link existing agent"
                } else {
                    "Import pairing file…"
                };
                if ui
                    .add_enabled(self.busy.is_none(), primary(button))
                    .clicked()
                {
                    let path = if migrating {
                        None
                    } else {
                        rfd::FileDialog::new()
                            .add_filter("Relay pairing file", &["json"])
                            .pick_file()
                    };
                    if migrating || path.is_some() {
                        self.submit(
                            Job::Pair(self.clerk.clone(), session.clone(), path),
                            "Setting up this agent…",
                        );
                    }
                }
            });
            return;
        }
        let status = self.status.clone();
        card().show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.heading("Background service");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if status.is_some() {
                        "Stop service"
                    } else {
                        "Start service"
                    };
                    if ui
                        .add_enabled(self.busy.is_none(), egui::Button::new(label))
                        .clicked()
                    {
                        if status.is_some() {
                            self.submit(Job::Stop, "Stopping the service…");
                        } else {
                            self.submit(Job::Start, "Starting the service…");
                        }
                    }
                });
            });
            if let Some(status) = &status {
                ui.label(RichText::new(format!("Running · {}", status.relay)).color(ACCENT));
            } else {
                let label = if self.status_error.is_empty() {
                    "Checking service…"
                } else {
                    &self.status_error
                };
                ui.label(RichText::new(label).color(MUTED));
            }
        });
        let Some(status) = status else {
            return;
        };
        ui.add_space(16.0);
        ui.heading("Public forwards");
        ui.add_space(6.0);
        if status.rules.is_empty() {
            ui.label(RichText::new("No services are forwarded.").color(MUTED));
        }
        for rule in &status.rules {
            card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&rule.name).strong());
                        let target = if rule.ip.contains(':') {
                            format!("[{}]", rule.ip)
                        } else {
                            rule.ip.clone()
                        };
                        ui.label(
                            RichText::new(format!(
                                "{} · {target}:{}",
                                rule.protocol.to_uppercase(),
                                rule.local_port
                            ))
                            .color(MUTED),
                        );
                        ui.label(
                            RichText::new(rule.error.as_deref().unwrap_or(
                                if rule.status == "running" {
                                    "Listening"
                                } else {
                                    &rule.status
                                },
                            ))
                            .color(if rule.status == "running" {
                                ACCENT
                            } else {
                                MUTED
                            }),
                        );
                    });
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add_enabled(self.busy.is_none(), egui::Button::new("Remove"))
                            .clicked()
                        {
                            self.submit(
                                Job::Remove(session.clone(), rule.name.clone()),
                                "Removing forward…",
                            );
                        }
                        if ui
                            .button("Copy")
                            .on_hover_text("Copy public address")
                            .clicked()
                        {
                            ui.ctx().copy_text(rule.endpoint.clone());
                            self.notice = "Public address copied.".into();
                            self.error = false;
                        }
                        ui.label(RichText::new(&rule.endpoint).monospace().color(ACCENT));
                    });
                });
            });
            ui.add_space(6.0);
        }
        if status.pending {
            ui.label("Saved changes are waiting for the tunnel to apply them.");
        }
        ui.add_space(12.0);
        card().show(ui, |ui| {
            ui.heading("Add a forward");
            ui.columns(2, |cols| {
                field(&mut cols[0], "Name", &mut self.form.name, "minecraft");
                field(&mut cols[1], "Target IP", &mut self.form.target_ip, "");
                field(
                    &mut cols[0],
                    "Target port",
                    &mut self.form.target_port,
                    "25565",
                );
                field(
                    &mut cols[1],
                    "Public port",
                    &mut self.form.public_port,
                    &format!("{}–{}", status.ports.start, status.ports.end),
                );
            });
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.form.udp, false, "TCP");
                ui.selectable_value(&mut self.form.udp, true, "UDP");
                if ui
                    .add_enabled(self.busy.is_none(), primary("Add forward"))
                    .clicked()
                {
                    match (
                        self.form.target_port.trim().parse::<u16>(),
                        self.form.public_port.trim().parse::<u16>(),
                    ) {
                        (Ok(local), Ok(public))
                            if local > 0
                                && (status.ports.start..=status.ports.end).contains(&public) =>
                        {
                            let spec = json!({
                                "name": self.form.name.trim(),
                                "type": if self.form.udp { "udp" } else { "tcp" },
                                "localIP": self.form.target_ip.trim(),
                                "localPort": local,
                                "remotePort": public,
                            });
                            self.submit(Job::Add(session.clone(), spec), "Adding forward…");
                        }
                        _ => {
                            self.notice = format!(
                                "Enter a target port and a public port in {}–{}.",
                                status.ports.start, status.ports.end
                            );
                            self.error = true;
                        }
                    }
                }
            });
        });
    }

    fn relay(&mut self, ui: &mut egui::Ui) {
        card().show(ui, |ui| {
            ui.heading("Create a relay");
            ui.label(
                "Export the relay configuration and pairing file for a Linux VPS you control.",
            );
            field(
                ui,
                "Public hostname or IP",
                &mut self.relay_host,
                "relay.example.com",
            );
            ui.columns(2, |cols| {
                field(&mut cols[0], "Agent tunnel port", &mut self.relay_port, "");
                field(
                    &mut cols[1],
                    "Allowed forwarding ports",
                    &mut self.relay_ports,
                    "",
                );
            });
            ui.checkbox(&mut self.dual, "Listen on IPv4 and IPv6");
            ui.add_space(8.0);
            if ui
                .add_enabled(self.busy.is_none(), primary("Export relay files…"))
                .clicked()
                && let Some(parent) = rfd::FileDialog::new().pick_folder()
            {
                self.submit(
                    Job::Export(
                        parent.join("forward-it-relay"),
                        self.relay_host.trim().into(),
                        self.dual,
                        self.relay_port.trim().into(),
                        self.relay_ports.trim().into(),
                    ),
                    "Creating relay files…",
                );
            }
        });
    }
}

fn field(ui: &mut egui::Ui, label: &str, value: &mut String, hint: &str) {
    ui.label(RichText::new(label).color(MUTED));
    ui.add(
        TextEdit::singleline(value)
            .hint_text(hint)
            .desired_width(f32::INFINITY),
    );
}

fn primary(text: &str) -> egui::Button<'_> {
    egui::Button::new(RichText::new(text).strong().color(BACKGROUND)).fill(ACCENT)
}

fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(9)
        .inner_margin(Margin::same(15))
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.collect(ctx);
        egui::CentralPanel::default()
            .frame(Frame::new().fill(BACKGROUND).inner_margin(Margin::same(22)))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Forward It").size(30.0).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if self.session.is_some()
                            && ui
                                .add_enabled(self.busy.is_none(), egui::Button::new("Sign out"))
                                .clicked()
                        {
                            self.session = None;
                            self.status = None;
                            self.notice.clear();
                        }
                    });
                });
                ui.add_space(12.0);
                if self.session.is_some() {
                    ui.horizontal(|ui| {
                        ui.selectable_value(&mut self.relay_tab, false, "Forwards");
                        ui.selectable_value(&mut self.relay_tab, true, "Relay setup");
                    });
                    ui.add_space(10.0);
                }
                if let Some(busy) = self.busy {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(busy);
                    });
                }
                if !self.notice.is_empty() {
                    ui.label(RichText::new(&self.notice).color(if self.error {
                        Color32::LIGHT_RED
                    } else {
                        ACCENT
                    }));
                    ui.add_space(8.0);
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.session.clone() {
                        None => self.sign_in(ui),
                        Some(_) if self.relay_tab => self.relay(ui),
                        Some(session) => self.forwarding(ui, &session),
                    });
            });
    }
}

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("space.inds.ForwardIt")
        .with_inner_size([780.0, 610.0])
        .with_min_inner_size([620.0, 480.0]);
    eframe::run_native(
        "Forward It",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.override_text_color = Some(Color32::from_rgb(229, 239, 242));
            visuals.widgets.inactive.bg_fill = SURFACE;
            visuals.widgets.hovered.bg_fill = LINE;
            visuals.selection.bg_fill = Color32::from_rgb(49, 96, 99);
            cc.egui_ctx.set_visuals(visuals);
            cc.egui_ctx
                .style_mut(|style| style.spacing.item_spacing = Vec2::new(9.0, 8.0));
            Ok(Box::new(Desktop::new(&cc.egui_ctx)?))
        }),
    )
}
