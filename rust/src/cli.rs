use anyhow::{Result, ensure};
use clap::{Args, Parser, Subcommand};
use std::{net::SocketAddr, path::PathBuf};

#[derive(Parser)]
#[command(
    version,
    about = "SUPERCODE · Bash coding agent",
    args_conflicts_with_subcommands = true,
    after_help = "With no command, start the server and edit prompts here. Use --headless to serve only.\nDirect Bash commands run with your permissions, without confirmation or sandbox."
)]
pub struct Cli {
    /// Select the model provider and project database
    #[arg(long, global = true, value_enum)]
    pub provider: Option<crate::Provider>,
    #[command(subcommand)]
    pub command: Option<Mode>,
    #[command(flatten)]
    pub server: Server,
}

#[derive(Args)]
pub struct Server {
    #[arg(long, hide = true, conflicts_with = "bind")]
    pub desktop: bool,
    /// Serve without reading the terminal
    #[arg(long)]
    pub headless: bool,
    /// Listen on port 8743 on all IPv4 interfaces with OWNER_WALLET, otherwise localhost only
    #[arg(short, long, env = "SUPERCODE_BIND")]
    pub bind: Option<SocketAddr>,
    #[command(flatten)]
    pub agent: Agent,
}

#[derive(Args)]
pub struct Agent {
    /// Use Ollama instead of OpenAI
    #[arg(short, long)]
    pub local: bool,
    /// Resume the latest session for this project and provider
    #[arg(short, long)]
    pub resume: bool,
}

#[derive(Args, Default)]
pub struct Input {
    /// Attach a PNG, JPEG or WebP file (repeatable)
    #[arg(short, long, value_name = "FILE")]
    pub image: Vec<PathBuf>,
    /// Attach an image from this machine's clipboard
    #[arg(long)]
    pub paste: bool,
    /// Send a single prompt. Omit for the interactive TUI
    #[arg(value_name = "PROMPT", trailing_var_arg = true)]
    pub words: Vec<String>,
}

#[derive(Subcommand)]
pub enum Mode {
    /// Start the server (default)
    #[command(alias = "serve", long_flag = "serve")]
    Server(Server),
    /// Connect over HTTP/3 to the local server or a remote host
    Client {
        /// Server origin including port
        #[arg(
            short,
            long,
            env = "SUPERCODE_URL",
            default_value = "https://127.0.0.1:8743"
        )]
        url: String,
        #[command(flatten)]
        input: Input,
    },
    /// Run the coding agent directly without a server
    Run {
        #[command(flatten)]
        agent: Agent,
        #[command(flatten)]
        input: Input,
    },
    /// Run one unattended task and print its private log ID
    #[cfg(unix)]
    Background {
        #[command(flatten)]
        agent: Agent,
        #[arg(required = true, trailing_var_arg = true)]
        words: Vec<String>,
    },
    /// Replay a background log and follow until the worker exits
    #[cfg(unix)]
    Follow { id: String },
    /// Generate an original image in the current directory (provider charges may apply)
    GenerateImage { prompt: String },
    /// Search and browse saved project records, newest first
    Search {
        /// Use Ollama's database
        #[arg(short, long)]
        local: bool,
        /// Search every project and provider. For --id specify the record provider
        #[arg(long)]
        all: bool,
        /// Replace manual hashtags on --id (quote the entire list)
        #[arg(long, requires = "id", conflicts_with = "output")]
        tags: Option<String>,
        /// Restrict results to a record kind
        #[arg(short, long, default_value = "")]
        kind: String,
        #[arg(short, long)]
        session: Option<i64>,
        #[arg(long, default_value_t = 20)]
        limit: u32,
        #[arg(long, default_value_t = 0)]
        offset: u32,
        /// Show the full text of a single record
        #[arg(long)]
        id: Option<i64>,
        /// Export the selected record into a new file
        #[arg(short, long, requires = "id")]
        output: Option<PathBuf>,
        /// Literal search terms
        query: Vec<String>,
    },
    /// Store a text file, image or other file in project SQLite
    Store {
        #[arg(short, long)]
        local: bool,
        #[arg(short, long, default_value = "")]
        caption: String,
        file: PathBuf,
    },
    /// List project notes, read NAME or set NAME to TEXT
    #[command(long_flag = "memory")]
    Memory {
        /// Use the Ollama project database
        #[arg(short, long)]
        local: bool,
        #[arg(value_names=["NAME","TEXT"],num_args=0..=2)]
        args: Vec<String>,
    },
    /// Create TLS credentials, optionally including a LAN IP or DNS name
    #[command(long_flag = "init")]
    Init {
        #[arg(value_name = "IP:ADDRESS|DNS:HOST")]
        san: Option<String>,
    },
    #[command(hide = true, long_flag = "remote")]
    Remote {
        url: String,
        #[command(flatten)]
        input: Input,
    },
}

pub fn init(san: Option<String>) -> Result<()> {
    let status = crate::platform::bash()
        .args(["-c", include_str!("../certs.sh"), "certs.sh"])
        .args(san)
        .status()?;
    ensure!(
        status.success(),
        "certificate setup failed (requires OpenSSL 3)"
    );
    Ok(())
}
