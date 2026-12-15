#![cfg_attr(windows, windows_subsystem = "windows")]

mod backend;
mod platform;
mod relay_view;
mod ssh;
mod theme;
mod views;

use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};

use backend::{AgentSettings, Result, Status, UpdateCheck, UpdateDownload, UpdatePreferences};
use eframe::egui;
use serde_json::{Value, json};

enum Job {
    DiscoverSsh,
    CheckSsh(String),
    ScanSsh(String),
    TrustSsh(ssh::HostKeys),
    InstallSsh(ssh::Setup),
    UpgradeSsh(ssh::Check),
    Pair(PathBuf),
    Start,
    Stop,
    Status,
    CheckUpdate { silent: bool },
    DownloadUpdate { auto_triggered: bool },
    LaunchApplyUpdate(PathBuf),
    InstallDebUpdate(PathBuf),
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
    RelayUpgraded(String),
    Paired,
    Status(Status),
    UpdateChecked { check: UpdateCheck, silent: bool },
    UpdateDownloaded { download: UpdateDownload, auto_triggered: bool },
    UpdateLaunched,
    DebInstalled,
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
        Job::UpgradeSsh(check) => Ok(Change::RelayUpgraded(ssh::upgrade(check)?)),
        Job::CheckUpdate { silent } => Ok(Change::UpdateChecked {
            check: backend::check_update(dir)?,
            silent,
        }),
        Job::DownloadUpdate { auto_triggered } => Ok(Change::UpdateDownloaded {
            download: backend::download_update(dir)?,
            auto_triggered,
        }),
        Job::LaunchApplyUpdate(artifact) => {
            backend::launch_apply_update(dir, &artifact)?;
            Ok(Change::UpdateLaunched)
        }
        Job::InstallDebUpdate(artifact) => {
            backend::install_deb_update(&artifact)?;
            Ok(Change::DebInstalled)
        }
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Overview,
    Forwards,
    Relay,
    Help,
}

impl Page {
    fn title(self) -> &'static str {
        match self {
            Page::Overview => "Overview",
            Page::Forwards => "Applications",
            Page::Relay => "Relay setup",
            Page::Help => "Help",
        }
    }

    fn icon(self) -> theme::Icon {
        match self {
            Page::Overview => theme::Icon::Overview,
            Page::Forwards => theme::Icon::Forwards,
            Page::Relay => theme::Icon::Relay,
            Page::Help => theme::Icon::Help,
        }
    }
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
    dirty: bool,
}

impl Default for ForwardForm {
    fn default() -> Self {
        Self {
            original: None,
            name: String::new(),
            ports: vec![PortForm::default()],
            dirty: false,
        }
    }
}

struct Toast {
    title: String,
    detail: String,
    error: bool,
    created: Instant,
}

struct Desktop {
    agent: Option<AgentSettings>,
    dir: PathBuf,
    job: Sender<Job>,
    results: Receiver<(bool, bool, Result<Change>)>,
    busy: Option<&'static str>,
    polling: bool,
    next_poll: Instant,
    update_prefs: UpdatePreferences,
    update_checking: bool,
    update_applying: Option<String>,
    update_info: Option<UpdateCheck>,
    update_error: Option<String>,
    staged_update: Option<UpdateDownload>,
    auto_update_attempted: Option<String>,
    next_update_check: Instant,
    close_for_update: bool,
    page: Page,
    status: Option<Status>,
    status_error: String,
    toast: Option<Toast>,
    editor: Option<ForwardForm>,
    editor_error: Option<String>,
    pending_select_name: Option<String>,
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
        let update_prefs = backend::load_update_prefs(&dir);
        let (job, queue) = mpsc::channel();
        let (report, results) = mpsc::channel();
        let context = ctx.clone();
        let worker_dir = dir.clone();
        thread::spawn(move || {
            while let Ok(job) = queue.recv() {
                let polling = matches!(job, Job::Status);
                let background_update = matches!(
                    job,
                    Job::CheckUpdate { silent: true }
                        | Job::DownloadUpdate {
                            auto_triggered: true
                        }
                );
                if report
                    .send((polling, background_update, perform(&worker_dir, job)))
                    .is_err()
                {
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
            update_prefs,
            update_checking: false,
            update_applying: None,
            update_info: None,
            update_error: None,
            staged_update: None,
            auto_update_attempted: None,
            next_update_check: Instant::now() + Duration::from_secs(2),
            close_for_update: false,
            page: Page::Overview,
            status: None,
            status_error: String::new(),
            toast: None,
            editor: None,
            editor_error: None,
            pending_select_name: None,
            remove: None,
            filter: String::new(),
            relay_host: String::new(),
            relay_ports: "20000-20100".into(),
            relay_port: "7000".into(),
            ssh: relay_view::SshForm::default(),
        })
    }

    fn set_notice(&mut self, title: impl Into<String>, detail: impl Into<String>) {
        self.toast = Some(Toast {
            title: title.into(),
            detail: detail.into(),
            error: false,
            created: Instant::now(),
        });
    }

    fn set_error(&mut self, message: impl Into<String>) {
        self.toast = Some(Toast {
            title: "Action failed".into(),
            detail: message.into(),
            error: true,
            created: Instant::now(),
        });
    }

    fn submit(&mut self, job: Job, label: &'static str) {
        self.editor_error = None;
        if self.job.send(job).is_ok() {
            self.busy = Some(label);
        }
    }

    fn start_update_check(&mut self, silent: bool) {
        if self.update_checking || self.update_applying.is_some() {
            return;
        }
        if !silent {
            self.update_error = None;
        }
        if self.job.send(Job::CheckUpdate { silent }).is_ok() {
            self.update_checking = true;
            if !silent {
                self.busy = Some("Checking for updates…");
            }
        }
    }

    fn start_update_download(&mut self, version: String, auto_triggered: bool) {
        if self.update_applying.is_some() {
            return;
        }
        self.update_error = None;
        if self
            .job
            .send(Job::DownloadUpdate { auto_triggered })
            .is_ok()
        {
            self.update_applying = Some(format!("Downloading v{version}…"));
            if !auto_triggered {
                self.busy = Some("Downloading and verifying update…");
            }
        }
    }

    fn collect(&mut self, ctx: &egui::Context) {
        while let Ok((poll, bg_update, result)) = self.results.try_recv() {
            if poll {
                self.polling = false;
                if self.agent.is_some() {
                    match result {
                        Ok(Change::Status(status)) => {
                            self.status = Some(status);
                            self.status_error.clear();
                            self.sync_editor_with_status();
                        }
                        Err(err) => {
                            self.status = None;
                            self.status_error = err.to_string();
                        }
                        _ => {}
                    }
                }
                continue;
            }
            if !bg_update {
                self.busy = None;
            }
            self.next_poll = Instant::now();
            match result {
                Ok(Change::SshHosts(hosts)) => {
                    self.ssh.searched = true;
                    self.ssh.hosts = hosts;
                    if self.ssh.hosts.is_empty() {
                        self.set_notice(
                            "No SSH aliases found",
                            "Enter user@hostname manually below.",
                        );
                    } else {
                        self.set_notice(
                            format!("Found {} SSH host(s)", self.ssh.hosts.len()),
                            "Choose a host below, then check its connection.",
                        );
                    }
                }
                Ok(Change::SshChecked(check)) => {
                    if self.relay_host.trim().is_empty() {
                        self.relay_host = check.host.hostname.clone();
                    }
                    let summary = format!(
                        "{}@{} · Linux {}",
                        check.host.user, check.host.hostname, check.arch
                    );
                    self.ssh.checked = Some(check);
                    self.set_notice("Server requirements checked", summary);
                }
                Ok(Change::SshKeys(keys)) => self.ssh.keys = Some(keys),
                Ok(Change::SshTrusted) => self.submit(
                    Job::CheckSsh(self.ssh.target.trim().into()),
                    "Checking SSH connection…",
                ),
                Ok(Change::RelayInstalled(pairing)) => {
                    self.ssh.installed = Some(pairing.clone());
                    self.ssh.checked = None;
                    self.set_notice(
                        "Relay installed",
                        format!("Pairing desktop · {}", pairing.display()),
                    );
                    self.submit(Job::Pair(pairing), "Pairing this desktop…");
                }
                Ok(Change::RelayUpgraded(summary)) => {
                    self.ssh.checked = None;
                    self.set_notice("Relay upgraded", summary);
                }
                Ok(Change::Paired) => match backend::settings(&self.dir) {
                    Ok(settings) => {
                        self.agent = settings;
                        self.submit(Job::Start, "Starting the service…");
                    }
                    Err(err) => self.set_error(err.to_string()),
                },
                Ok(Change::UpdateChecked { check, silent }) => {
                    self.update_checking = false;
                    self.update_error = None;
                    self.next_update_check = Instant::now() + Duration::from_secs(30 * 60);
                    let newer = check.update_available;
                    let latest = check.latest_version.clone();
                    let can_auto = check.can_auto_apply;
                    self.update_info = Some(check);
                    if newer {
                        let should_auto = self.update_prefs.auto_update
                            && can_auto
                            && self.auto_update_attempted.as_deref() != Some(latest.as_str());
                        if should_auto {
                            self.auto_update_attempted = Some(latest.clone());
                            self.start_update_download(latest, true);
                        } else if !silent {
                            self.set_notice(
                                format!("Update v{latest} available"),
                                "Install from Overview.",
                            );
                        }
                    } else if !silent {
                        self.set_notice(
                            "Forward It is up to date",
                            format!("Running v{}", env!("CARGO_PKG_VERSION")),
                        );
                    }
                }
                Ok(Change::UpdateDownloaded {
                    download,
                    auto_triggered,
                }) => {
                    let version = download.check.latest_version.clone();
                    let can_auto = download.check.can_auto_apply;
                    let artifact = PathBuf::from(&download.artifact_path);
                    self.staged_update = Some(download);
                    if can_auto {
                        self.update_applying = Some(format!("Installing v{version}…"));
                        let _ = self.job.send(Job::LaunchApplyUpdate(artifact));
                    } else {
                        self.update_applying = None;
                        if !auto_triggered {
                            self.set_notice(
                                format!("Verified v{version} package"),
                                "Use Install update in Overview to apply.",
                            );
                        }
                    }
                }
                Ok(Change::UpdateLaunched) => {
                    self.update_applying = Some("Restarting into updated Forward It…".into());
                    self.close_for_update = true;
                }
                Ok(Change::DebInstalled) => {
                    self.update_applying = None;
                    self.staged_update = None;
                    self.set_notice(
                        "Package updated",
                        "Restart Forward It to open the new version.",
                    );
                }
                Ok(Change::Notice(msg)) => {
                    self.set_notice(msg, "");
                    if let Some(form) = self.editor.as_mut() {
                        form.dirty = false;
                    }
                }
                Ok(Change::ForwardSaved) => {
                    let saved_name = self.editor.as_ref().map(|f| f.name.trim().to_owned());
                    if self.editor.as_ref().is_some_and(|f| f.original.is_none()) {
                        self.pending_select_name = saved_name.clone();
                        self.editor = None;
                    } else if let Some(form) = self.editor.as_mut() {
                        form.dirty = false;
                    }
                    self.editor_error = None;
                    self.set_notice("Application saved", saved_name.unwrap_or_default());
                }
                Ok(Change::Status(_)) => {}
                Err(err) => {
                    let msg = err.to_string();
                    if bg_update {
                        self.update_checking = false;
                        self.update_applying = None;
                        self.update_error = Some(msg);
                        self.next_update_check = Instant::now() + Duration::from_secs(30 * 60);
                    } else {
                        if self.update_checking || self.update_applying.is_some() {
                            self.update_checking = false;
                            self.update_applying = None;
                            self.update_error = Some(msg.clone());
                        }
                        if self.page == Page::Forwards && self.editor.is_some() {
                            self.editor_error = Some(msg.clone());
                        }
                        self.set_error(msg);
                    }
                }
            }
        }

        if self.close_for_update {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        // Background automatic update check on launch & every 30 minutes
        if !self.update_checking
            && self.update_applying.is_none()
            && Instant::now() >= self.next_update_check
        {
            self.start_update_check(true);
            self.next_update_check = Instant::now() + Duration::from_secs(30 * 60);
        }

        // Auto-dismiss non-error toasts after 4.5 seconds
        if let Some(toast) = &self.toast
            && !toast.error
        {
            if toast.created.elapsed() >= Duration::from_millis(4500) {
                self.toast = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(250));
            }
        }

        if self.agent.is_some() {
            if self.busy.is_none() && !self.polling && Instant::now() >= self.next_poll {
                self.polling = self.job.send(Job::Status).is_ok();
                self.next_poll = Instant::now() + Duration::from_secs(3);
            }
            ctx.request_repaint_after(Duration::from_millis(300));
        } else {
            ctx.request_repaint_after(Duration::from_secs(1));
        }
    }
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
        .with_inner_size([1080.0, 700.0])
        .with_min_inner_size([780.0, 520.0])
        .with_icon(Arc::new(theme::window_icon()));
    eframe::run_native(
        "Forward It",
        eframe::NativeOptions {
            viewport,
            ..Default::default()
        },
        Box::new(|cc| {
            theme::apply(&cc.egui_ctx);
            Ok(Box::new(Desktop::new(&cc.egui_ctx)?))
        }),
    )
}
