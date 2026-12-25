// SPDX-License-Identifier: GPL-3.0-or-later
//! Omaremote, shown as "Remote": a universal infrared remote control. The
//! window is in `ui.rs`; codes, search and transmitter are in the library.

mod script;
mod ui;

use clap::Parser;
use gtk4 as gtk;

#[derive(Debug, Clone, Default, Parser)]
#[command(
    name = "omaremote",
    version,
    about = "Universal infrared remote control"
)]
pub struct Cli {
    /// Run a test script (see script.rs), e.g.
    /// "wait 1; press Power; shot /tmp/remote.png; quit".
    #[arg(long)]
    pub script: Option<String>,
}

/// Log to the terminal when there is one; otherwise (started from the app
/// launcher) to the journal as `omaremote` (`journalctl -t omaremote`).
fn init_logging() {
    use std::io::IsTerminal;
    use tracing_subscriber::prelude::*;
    let filter = || {
        tracing_subscriber::EnvFilter::try_from_default_env()
            .unwrap_or_else(|_| "omaremote=info".into())
    };
    let journal = if std::io::stderr().is_terminal() {
        None
    } else {
        tracing_journald::layer()
            .map(|l| l.with_syslog_identifier("omaremote".into()))
            .ok()
    };
    match journal {
        Some(layer) => tracing_subscriber::registry()
            .with(layer.with_filter(filter()))
            .init(),
        None => tracing_subscriber::fmt()
            .with_env_filter(filter())
            .with_writer(std::io::stderr)
            .init(),
    }
}

fn main() -> gtk::glib::ExitCode {
    init_logging();
    let cli = Cli::parse();
    let steps = match cli.script.as_deref().map(script::parse).transpose() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("omaremote: --script: {e}");
            return gtk::glib::ExitCode::FAILURE;
        }
    };
    ui::run(steps)
}
