//! Dev-only screenshot capture for the README; not built into the app.
//!
//! Run with `SLINT_SCALE_FACTOR=1` for exact logical-pixel captures; otherwise the
//! compositor's scale factor changes the surface size.
//!
//! ```sh
//! SLINT_SCALE_FACTOR=1 cargo run --example screenshot -- \
//!     --config <path> --section <id> --out <file.png>
//! ```

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use slint::{ComponentHandle, SharedString};
use vespera::{AppWindow, app};

struct Args {
    config: Option<PathBuf>,
    umbriel: Option<PathBuf>,
    section: Option<String>,
    advanced: bool,
    out: PathBuf,
    size: (u32, u32),
}

fn main() -> Result<()> {
    let args = parse_args()?;
    if std::env::var("SLINT_SCALE_FACTOR").as_deref() != Ok("1") {
        eprintln!(
            "warning: set SLINT_SCALE_FACTOR=1 for exact logical-pixel captures; \
             the compositor scale factor otherwise changes the surface size"
        );
    }
    slint::BackendSelector::new().select()?;
    slint::set_xdg_app_id("dev.vespera.Vespera")?;

    let app = app::App::new(args.config, args.umbriel, args.section, None, args.advanced);
    let ui = AppWindow::new()?;
    app.attach(&ui);
    // `main` fills these before the event loop; set the same initial values here
    // without attaching the update check, so a screenshot never makes a request.
    ui.set_update_version_line(SharedString::from(env!("CARGO_PKG_VERSION")));
    ui.set_update_latest_line(SharedString::from("Not checked yet"));
    ui.set_update_url(SharedString::from(""));
    ui.set_update_available(false);
    ui.set_check_for_updates(true);
    ui.set_checking_updates(false);
    ui.window()
        .set_size(slint::PhysicalSize::new(args.size.0, args.size.1));
    ui.show()?;

    let failure = Rc::new(RefCell::new(None::<String>));
    let timer_ui = ui.as_weak();
    let out = args.out.clone();
    let timer_failure = failure.clone();
    slint::Timer::single_shot(Duration::from_millis(900), move || {
        let Some(ui) = timer_ui.upgrade() else {
            *timer_failure.borrow_mut() = Some("window closed before capture".to_string());
            let _ = slint::quit_event_loop();
            return;
        };
        if let Err(error) = capture(&ui, &out) {
            *timer_failure.borrow_mut() = Some(format!("{error:#}"));
        }
        let _ = slint::quit_event_loop();
    });

    slint::run_event_loop()?;
    if let Some(error) = failure.borrow().as_deref() {
        bail!("screenshot failed: {error}");
    }
    Ok(())
}

fn capture(ui: &AppWindow, out: &std::path::Path) -> Result<()> {
    let snapshot = ui
        .window()
        .take_snapshot()
        .map_err(|error| anyhow::anyhow!("take_snapshot: {error}"))?;
    let (width, height) = (snapshot.width(), snapshot.height());
    if width == 0 || height == 0 {
        bail!("take_snapshot returned an empty {width}x{height} buffer");
    }

    let file = std::fs::File::create(out)
        .with_context(|| format!("could not create {}", out.display()))?;
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(snapshot.as_bytes())?;
    writer.finish()?;
    println!("wrote {} ({width}x{height})", out.display());
    Ok(())
}

fn parse_args() -> Result<Args> {
    let mut config = None;
    let mut umbriel = None;
    let mut section = None;
    let mut advanced = false;
    let mut out = None;
    let mut size = (1180, 780);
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
            "--advanced" => advanced = true,
            "--out" => {
                let Some(value) = arguments.next() else {
                    bail!("--out needs a path");
                };
                out = Some(PathBuf::from(value));
            }
            "--size" => {
                let Some(value) = arguments.next() else {
                    bail!("--size needs WxH");
                };
                size = parse_size(&value)?;
            }
            "-h" | "--help" => {
                println!(
                    "usage: screenshot --config <path> [--section <id>] [--advanced] \
                     --out <file.png> [--size <WxH>]\n\
                     run with SLINT_SCALE_FACTOR=1 for exact logical-pixel captures"
                );
                std::process::exit(0);
            }
            other => bail!("unknown argument: {other}"),
        }
    }

    let Some(out) = out else {
        bail!("--out <file.png> is required");
    };
    Ok(Args {
        config,
        umbriel,
        section,
        advanced,
        out,
        size,
    })
}

fn parse_size(value: &str) -> Result<(u32, u32)> {
    let (width, height) = value
        .split_once('x')
        .with_context(|| format!("--size must be WxH, got {value}"))?;
    let width = width
        .parse()
        .with_context(|| format!("bad width: {width}"))?;
    let height = height
        .parse()
        .with_context(|| format!("bad height: {height}"))?;
    Ok((width, height))
}
