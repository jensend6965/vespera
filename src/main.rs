use std::path::PathBuf;

use anyhow::{Result, bail};
use slint::ComponentHandle;
use vespera::instance::SingleInstance;
use vespera::{AppWindow, app, update};

struct Args {
    config: Option<PathBuf>,
    umbriel: Option<PathBuf>,
    section: Option<String>,
    query: Option<String>,
    advanced: bool,
}

fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("vespera=info")),
        )
        .init();

    let args = parse_args()?;
    let _instance = match SingleInstance::acquire() {
        Ok(Some(instance)) => Some(instance),
        Ok(None) => {
            match SingleInstance::holder_pid() {
                Some(pid) => tracing::info!("Vespera is already running (pid {pid}); exiting"),
                None => tracing::info!("Vespera is already running; exiting"),
            }
            return Ok(());
        }
        Err(error) => {
            tracing::warn!("could not take the single-instance lock: {error}");
            None
        }
    };
    slint::BackendSelector::new().select()?;
    slint::set_xdg_app_id("dev.vespera.Vespera")?;
    let app = app::App::new(
        args.config,
        args.umbriel,
        args.section,
        args.query,
        args.advanced,
    );
    let ui = AppWindow::new()?;
    app.attach(&ui);
    update::attach_update_check(&ui, update::fetch_latest);
    ui.run()?;
    Ok(())
}

fn parse_args() -> Result<Args> {
    let mut config = None;
    let mut umbriel = None;
    let mut section = None;
    let mut query = None;
    let mut advanced = false;
    let mut arguments = std::env::args().skip(1);

    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "-c" | "--config" => {
                let Some(value) = arguments.next() else {
                    bail!("{argument} needs a path");
                };
                config = Some(PathBuf::from(value));
            }
            "--umbriel" => {
                let Some(value) = arguments.next() else {
                    bail!("--umbriel needs a binary path");
                };
                umbriel = Some(PathBuf::from(value));
            }
            "--section" => {
                let Some(value) = arguments.next() else {
                    bail!("--section needs a section id");
                };
                section = Some(value);
            }
            "--query" | "-q" => {
                let Some(value) = arguments.next() else {
                    bail!("{argument} needs a search query");
                };
                query = Some(value);
            }
            "--advanced" => advanced = true,
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            "-V" | "--version" => {
                println!("vespera {}", env!("CARGO_PKG_VERSION"));
                std::process::exit(0);
            }
            other => bail!("unknown argument: {other}\nTry --help."),
        }
    }

    Ok(Args {
        config,
        umbriel,
        section,
        query,
        advanced,
    })
}

fn print_help() {
    println!(
        "vespera {version}
A native settings app for the Umbriel Wayland compositor.

Usage: vespera [options]

Options:
  -c, --config <path>    Read this config instead of the default
      --umbriel <path>   Use this umbriel binary
      --section <id>     Open a section id directly
  -q, --query <text>     Start with a search query
      --advanced         Show advanced options
  -h, --help             Show this help
  -V, --version          Show the version

Environment:
  VESPERA_CONFIG         Same as --config
  VESPERA_UMBRIEL        Same as --umbriel
  UMBRIEL_BIN            Fallback Umbriel binary
  RUST_LOG               Log filter (default: vespera=info)",
        version = env!("CARGO_PKG_VERSION")
    );
}
