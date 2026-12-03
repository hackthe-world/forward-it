use std::{
    error::Error,
    fs::File,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    time::Duration,
};

use base64::{Engine, engine::general_purpose::STANDARD};
use clap::{Args, Parser, Subcommand, ValueEnum};
use serde::{Deserialize, Serialize};

type Result<T> = std::result::Result<T, Box<dyn Error>>;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    #[command(subcommand)]
    command: Role,
}

#[derive(Subcommand)]
enum Role {
    /// Set up or run the public VPS relay.
    Relay {
        #[command(subcommand)]
        command: RelayCommand,
    },
    /// Pair, run, or manage the agent next to your services.
    Agent {
        #[command(subcommand)]
        command: AgentCommand,
    },
}

#[derive(Subcommand)]
enum RelayCommand {
    /// Generate the relay's credentials and pairing file.
    Init {
        #[command(flatten)]
        state: RelayState,
        /// Public DNS name or IP address.
        #[arg(long)]
        host: String,
        /// IP address to bind on the VPS.
        #[arg(long, default_value = "::")]
        bind: String,
        /// TCP port used by the outbound agent connection.
        #[arg(long, default_value_t = 7000)]
        tunnel_port: u16,
        /// Allowed public port or inclusive range.
        #[arg(long, default_value = "20000-20100")]
        ports: String,
    },
    /// Run the relay in the foreground.
    Run(RelayState),
}

#[derive(Args)]
struct RelayState {
    #[arg(long, default_value = "relay-data")]
    dir: PathBuf,
}

#[derive(Subcommand)]
enum AgentCommand {
    /// Import a private pairing file from the relay.
    Init {
        #[command(flatten)]
        state: AgentState,
        #[arg(long)]
        pairing: PathBuf,
        #[arg(long, default_value_t = 7440)]
        ui_port: u16,
    },
    /// Run the agent and local web UI in the foreground.
    Run(AgentState),
    /// Print the local web UI password for your agent.
    Password(AgentState),
    /// Show configured forwards and their status.
    List(AgentState),
    /// Expose a local service through the relay.
    Add {
        #[command(flatten)]
        state: AgentState,
        name: String,
        #[arg(long, value_enum)]
        protocol: Protocol,
        #[arg(long, default_value = "127.0.0.1")]
        local_ip: String,
        #[arg(long)]
        local_port: u16,
        #[arg(long)]
        public_port: u16,
    },
    /// Remove a forward by name.
    Remove {
        #[command(flatten)]
        state: AgentState,
        name: String,
    },
}

#[derive(Args)]
struct AgentState {
    #[arg(long, default_value = "agent-data")]
    dir: PathBuf,
}

#[derive(Clone, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
enum Protocol {
    Tcp,
    Udp,
}

#[derive(Serialize)]
struct Forward<'a> {
    name: &'a str,
    #[serde(rename = "type")]
    protocol: Protocol,
    #[serde(rename = "localIP")]
    local_ip: &'a str,
    #[serde(rename = "localPort")]
    local_port: u16,
    #[serde(rename = "remotePort")]
    public_port: u16,
}

#[derive(Deserialize)]
struct Settings {
    #[serde(rename = "uiPort")]
    ui_port: u16,
    password: String,
}

#[derive(Deserialize)]
struct Status {
    relay: String,
    pending: bool,
    rules: Vec<RuleStatus>,
}

#[derive(Deserialize)]
struct RuleStatus {
    name: String,
    #[serde(rename = "type")]
    protocol: String,
    endpoint: String,
    status: String,
    error: Option<String>,
}

#[derive(Deserialize)]
struct Change {
    pending: bool,
}

#[derive(Deserialize)]
struct ApiError {
    error: String,
}

struct LocalAgent {
    origin: String,
    authorization: String,
    http: ureq::Agent,
}

impl LocalAgent {
    fn connect(dir: &Path) -> Result<Self> {
        let path = dir.join("agent.json");
        let file = File::open(&path).map_err(|err| format!("read {}: {err}", path.display()))?;
        let settings: Settings = serde_json::from_reader(file)?;
        let http = ureq::Agent::config_builder()
            .proxy(None)
            .max_redirects(0)
            .http_status_as_error(false)
            .timeout_global(Some(Duration::from_secs(5)))
            .build()
            .into();
        Ok(Self {
            origin: format!("http://127.0.0.1:{}", settings.ui_port),
            authorization: format!(
                "Basic {}",
                STANDARD.encode(format!("forward-it:{}", settings.password))
            ),
            http,
        })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.origin)
    }

    fn list(&self) -> Result<()> {
        let status: Status = response(
            self.http
                .get(self.url("/api/status"))
                .header("Authorization", &self.authorization)
                .call(),
        )?;
        println!("Relay {}", status.relay);
        if status.rules.is_empty() {
            println!("No services are forwarded.");
        }
        for rule in status.rules {
            println!(
                "{}\t{}\t{}\t{}",
                rule.name,
                rule.protocol.to_uppercase(),
                rule.endpoint,
                rule.error.as_deref().unwrap_or(&rule.status),
            );
        }
        print_pending(status.pending);
        Ok(())
    }

    fn add(&self, rule: &Forward<'_>) -> Result<()> {
        let change: Change = response(
            self.http
                .post(self.url("/api/forwards"))
                .header("Authorization", &self.authorization)
                .header("X-Forward-It", "1")
                .send_json(rule),
        )?;
        println!("Saved forward {}", rule.name);
        print_pending(change.pending);
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<()> {
        if name.is_empty()
            || !name
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        {
            return Err("invalid forward name".into());
        }
        let change: Change = response(
            self.http
                .delete(self.url(&format!("/api/forwards/{name}")))
                .header("Authorization", &self.authorization)
                .header("X-Forward-It", "1")
                .call(),
        )?;
        println!("Removed forward {name} from the saved configuration.");
        print_pending(change.pending);
        Ok(())
    }
}

fn response<T: for<'de> Deserialize<'de>>(
    result: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>,
) -> Result<T> {
    let mut res = result.map_err(|err| format!("local agent request failed: {err}"))?;
    let status = res.status();
    let body = res.body_mut().with_config().limit(4 << 20);
    if !status.is_success() {
        let message = body
            .read_json::<ApiError>()
            .map(|api| api.error)
            .unwrap_or_else(|_| format!("local agent returned HTTP {status}"));
        return Err(message.into());
    }
    Ok(body.read_json()?)
}

fn print_pending(pending: bool) {
    if pending {
        eprintln!("Changes saved. Waiting for the tunnel to apply them.");
    }
}

fn daemon(role: &str, action: &str, dir: &Path) -> Result<Command> {
    let path = std::env::current_exe()?.with_file_name("forwarditd");
    let mut cmd = Command::new(path);
    cmd.args([role, action, "--dir"]).arg(dir);
    Ok(cmd)
}

fn run(cli: Cli) -> Result<()> {
    let mut cmd = match cli.command {
        Role::Relay { command } => match command {
            RelayCommand::Init {
                state,
                host,
                bind,
                tunnel_port,
                ports,
            } => {
                let mut cmd = daemon("relay", "init", &state.dir)?;
                cmd.args([
                    "--host",
                    &host,
                    "--bind",
                    &bind,
                    "--tunnel-port",
                    &tunnel_port.to_string(),
                    "--ports",
                    &ports,
                ]);
                cmd
            }
            RelayCommand::Run(state) => daemon("relay", "run", &state.dir)?,
        },
        Role::Agent { command } => match command {
            AgentCommand::Init {
                state,
                pairing,
                ui_port,
            } => {
                let mut cmd = daemon("agent", "init", &state.dir)?;
                cmd.arg("--pairing")
                    .arg(pairing)
                    .args(["--ui-port", &ui_port.to_string()]);
                cmd
            }
            AgentCommand::Run(state) => daemon("agent", "run", &state.dir)?,
            AgentCommand::Password(state) => daemon("agent", "password", &state.dir)?,
            AgentCommand::List(state) => return LocalAgent::connect(&state.dir)?.list(),
            AgentCommand::Add {
                state,
                name,
                protocol,
                local_ip,
                local_port,
                public_port,
            } => {
                let rule = Forward {
                    name: &name,
                    protocol,
                    local_ip: &local_ip,
                    local_port,
                    public_port,
                };
                return LocalAgent::connect(&state.dir)?.add(&rule);
            }
            AgentCommand::Remove { state, name } => {
                return LocalAgent::connect(&state.dir)?.remove(&name);
            }
        },
    };
    let err = cmd.exec();
    Err(format!("start forwarditd beside the CLI: {err}").into())
}

fn main() -> ExitCode {
    match run(Cli::parse()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("forward-it: {err}");
            ExitCode::FAILURE
        }
    }
}
