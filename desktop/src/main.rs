#![cfg_attr(windows, windows_subsystem = "windows")]

mod backend;
mod platform;
mod relay_view;
mod ssh;
mod views;

use std::{
    path::PathBuf,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use backend::{AgentSettings, Result, Status};
use eframe::egui::{self, Color32, Frame, Margin, RichText, Stroke, TextEdit, Vec2};
use serde_json::{Value, json};

const BACKGROUND: Color32 = Color32::from_rgb(17, 20, 24);
const SURFACE: Color32 = Color32::from_rgb(27, 31, 37);
const RAISED: Color32 = Color32::from_rgb(36, 42, 49);
const CONTROL: Color32 = Color32::from_rgb(52, 62, 71);
const HOVER: Color32 = Color32::from_rgb(65, 76, 86);
const LINE: Color32 = Color32::from_rgb(53, 60, 68);
const TEXT: Color32 = Color32::from_rgb(216, 220, 224);
const MUTED: Color32 = Color32::from_rgb(163, 171, 179);
const ACCENT: Color32 = Color32::from_rgb(176, 190, 201);
const FOCUS: Color32 = Color32::from_rgb(137, 152, 164);
const WARNING: Color32 = Color32::from_rgb(201, 165, 165);

enum Job {
    DiscoverSsh,
    CheckSsh(String),
    ScanSsh(String),
    TrustSsh(ssh::HostKeys),
    InstallSsh(ssh::Setup),
    Pair(PathBuf),
    Start,
    Stop,
    Status,
    SaveForward(Option<String>, Value),
    SetEnabled(String, bool),
    Remove(String),
    Export(PathBuf, String, String, String),
}

enum Change {
    SshHosts(Vec<String>),
    SshChecked(ssh::Check),
    SshKeys(ssh::HostKeys),
    SshTrusted,
    RelayInstalled(PathBuf),
    Paired,
    Status(Status),
    ForwardSaved,
    Notice(String),
}

fn perform(dir: &std::path::Path, job: Job) -> Result<Change> {
    match job {
        Job::DiscoverSsh => Ok(Change::SshHosts(ssh::discover()?)),
        Job::CheckSsh(target) => Ok(Change::SshChecked(ssh::check(&target)?)),
        Job::ScanSsh(target) => Ok(Change::SshKeys(ssh::scan(&target)?)),
        Job::TrustSsh(keys) => {
            ssh::trust(keys)?;
            Ok(Change::SshTrusted)
        }
        Job::InstallSsh(setup) => Ok(Change::RelayInstalled(ssh::install(setup)?)),
        Job::Pair(pairing) => {
            if dir.join("control.json").exists() {
                platform::stop(dir)?;
            }
            backend::pair(dir, &pairing)?;
            Ok(Change::Paired)
        }
        Job::Start => {
            if dir.join("control.json").exists() {
                platform::stop(dir)?;
            }
            platform::start(dir)?;
            Ok(Change::Notice("Forward It service started.".into()))
        }
        Job::Stop => {
            platform::stop(dir)?;
            Ok(Change::Notice("Forward It service stopped.".into()))
        }
        Job::Status => Ok(Change::Status(backend::status(dir)?)),
        Job::SaveForward(original, rule) => {
            let _ = original;
            backend::json_request(dir, "save-application", json!({ "application": rule }))?;
            Ok(Change::ForwardSaved)
        }
        Job::SetEnabled(name, enabled) => {
            backend::json_request(
                dir,
                "enable-application",
                json!({ "name": name, "enabled": enabled }),
            )?;
            Ok(Change::Notice(
                if enabled {
                    "Application enabled."
                } else {
                    "Application paused."
                }
                .into(),
            ))
        }
        Job::Remove(name) => {
            backend::json_request(dir, "remove-application", json!({ "name": name }))?;
            Ok(Change::Notice("Application removed.".into()))
        }
        Job::Export(path, host, port, range) => {
            backend::relay_export(&path, &host, "::", &port, &range)?;
            Ok(Change::Notice(format!(
                "Relay files saved to {}",
                path.display()
            )))
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Page {
    Overview,
    Forwards,
    Relay,
    Help,
}

#[derive(Clone)]
struct PortForm {
    protocol: String,
    target_ip: String,
    target_port: String,
    public_port: String,
    enabled: Option<bool>,
}

impl Default for PortForm {
    fn default() -> Self {
        Self {
            protocol: "tcp".into(),
            target_ip: "127.0.0.1".into(),
            target_port: String::new(),
            public_port: String::new(),
            enabled: None,
        }
    }
}

struct ForwardForm {
    original: Option<String>,
    name: String,
    ports: Vec<PortForm>,
}

impl Default for ForwardForm {
    fn default() -> Self {
        Self {
            original: None,
            name: String::new(),
            ports: vec![PortForm::default()],
        }
    }
}

struct Desktop {
    agent: Option<AgentSettings>,
    dir: PathBuf,
    job: Sender<Job>,
    results: Receiver<(bool, Result<Change>)>,
    busy: Option<&'static str>,
    polling: bool,
    next_poll: Instant,
    page: Page,
    status: Option<Status>,
    status_error: String,
    notice: String,
    error: bool,
    editor: Option<ForwardForm>,
    remove: Option<String>,
    filter: String,
    relay_host: String,
    relay_ports: String,
    relay_port: String,
    ssh: relay_view::SshForm,
}

impl Desktop {
    fn new(ctx: &egui::Context) -> Result<Self> {
        let dir = backend::agent_dir()?;
        let agent = backend::settings(&dir)?;
        let (job, queue) = mpsc::channel();
        let (report, results) = mpsc::channel();
        let context = ctx.clone();
        let worker_dir = dir.clone();
        thread::spawn(move || {
            while let Ok(job) = queue.recv() {
                let polling = matches!(job, Job::Status);
                if report.send((polling, perform(&worker_dir, job))).is_err() {
                    break;
                }
                context.request_repaint();
            }
        });
        Ok(Self {
            agent,
            dir,
            job,
            results,
            busy: None,
            polling: false,
            next_poll: Instant::now(),
            page: Page::Overview,
            status: None,
            status_error: String::new(),
            notice: String::new(),
            error: false,
            editor: None,
            remove: None,
            filter: String::new(),
            relay_host: String::new(),
            relay_ports: "20000-20100".into(),
            relay_port: "7000".into(),
            ssh: relay_view::SshForm::default(),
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
                if self.agent.is_some() {
                    match result {
                        Ok(Change::Status(status)) => self.status = Some(status),
                        Err(err) => {
                            self.status = None;
                            self.status_error = err.to_string();
                        }
                        _ => {}
                    }
                }
                continue;
            }
            self.busy = None;
            self.next_poll = Instant::now();
            match result {
                Ok(Change::SshHosts(hosts)) => {
                    self.ssh.searched = true;
                    self.ssh.hosts = hosts;
                    self.notice = if self.ssh.hosts.is_empty() {
                        "No explicit SSH aliases found. Enter user@hostname below.".into()
                    } else {
                        "Choose an SSH host, then check its connection.".into()
                    };
                }
                Ok(Change::SshChecked(check)) => {
                    if self.relay_host.trim().is_empty() {
                        self.relay_host = check.host.hostname.clone();
                    }
                    self.ssh.checked = Some(check);
                    self.notice =
                        "SSH and server requirements checked. Review the installation below."
                            .into();
                }
                Ok(Change::SshKeys(keys)) => self.ssh.keys = Some(keys),
                Ok(Change::SshTrusted) => self.submit(
                    Job::CheckSsh(self.ssh.target.trim().into()),
                    "Checking SSH connection…",
                ),
                Ok(Change::RelayInstalled(pairing)) => {
                    self.ssh.installed = Some(pairing.clone());
                    self.ssh.checked = None;
                    self.notice = format!(
                        "Relay installed. Pairing this desktop. Recovery file: {}",
                        pairing.display()
                    );
                    self.submit(Job::Pair(pairing), "Pairing this desktop…");
                }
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
                Ok(Change::ForwardSaved) => {
                    self.editor = None;
                    self.notice = "Application saved.".into();
                }
                Ok(Change::Status(_)) => {}
                Err(err) => {
                    self.notice = err.to_string();
                    self.error = true;
                }
            }
        }
        if self.agent.is_some() {
            if self.busy.is_none() && !self.polling && Instant::now() >= self.next_poll {
                self.polling = self.job.send(Job::Status).is_ok();
                self.next_poll = Instant::now() + Duration::from_secs(3);
            }
            ctx.request_repaint_after(Duration::from_millis(300));
        }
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
    egui::Button::new(RichText::new(text).strong()).fill(CONTROL)
}

fn card() -> Frame {
    Frame::new()
        .fill(SURFACE)
        .stroke(Stroke::new(1.0_f32, LINE))
        .corner_radius(9)
        .inner_margin(Margin::same(15))
}

impl eframe::App for Desktop {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.collect(ctx);
        self.workspace(ctx);
    }
}

fn main() -> eframe::Result {
    let viewport = egui::ViewportBuilder::default()
        .with_app_id("space.inds.ForwardIt")
        .with_inner_size([1020.0, 690.0])
        .with_min_inner_size([760.0, 500.0]);
    eframe::run_native(
        "Forward It",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            let mut visuals = egui::Visuals::dark();
            visuals.override_text_color = Some(TEXT);
            visuals.weak_text_color = Some(MUTED);
            visuals.hyperlink_color = ACCENT;
            visuals.warn_fg_color = WARNING;
            visuals.error_fg_color = WARNING;
            visuals.panel_fill = BACKGROUND;
            visuals.window_fill = SURFACE;
            visuals.window_stroke = Stroke::new(1.0_f32, LINE);
            visuals.extreme_bg_color = BACKGROUND;
            visuals.faint_bg_color = SURFACE;
            visuals.code_bg_color = RAISED;
            visuals.selection.bg_fill = CONTROL;
            visuals.selection.stroke = Stroke::new(1.0_f32, FOCUS);
            for (widget, fill) in [
                (&mut visuals.widgets.noninteractive, SURFACE),
                (&mut visuals.widgets.inactive, RAISED),
                (&mut visuals.widgets.hovered, HOVER),
                (&mut visuals.widgets.active, HOVER),
                (&mut visuals.widgets.open, CONTROL),
            ] {
                widget.bg_fill = fill;
                widget.weak_bg_fill = fill;
            }
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            cc.egui_ctx.set_visuals(visuals);
            cc.egui_ctx.style_mut(|style| {
                style.spacing.item_spacing = Vec2::new(10.0, 9.0);
                style.spacing.interact_size.y = 27.0;
                style.spacing.button_padding = Vec2::new(9.0, 5.0);
            });
            Ok(Box::new(Desktop::new(&cc.egui_ctx)?))
        }),
    )
}
