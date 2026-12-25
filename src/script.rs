// SPDX-License-Identifier: GPL-3.0-or-later
//! A tiny test script for driving the app without hands, for screenshots
//! in a headless compositor and for checks on a phone:
//! `--script "wait 1; press Power; shot /tmp/r.png; quit"`.
//!
//! Steps: `wait SECONDS`, `add` (the list of devices), `pick TEXT` (the row
//! with this title on the page shown), `click TEXT` (the button with this
//! label or tooltip; `Send*` for any that starts so), `press TEXT` and `hold SECONDS TEXT` (a button of the
//! remote, as a finger does), `pane control|numbers|more`, `type TEXT`
//! (into the page's text field), `back`, `shot PATH` and `quit`.

use std::path::PathBuf;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq)]
pub enum Step {
    Wait(Duration),
    Add,
    Pick(String),
    Click(String),
    Hold(Duration, String),
    Pane(String),
    Type(String),
    Back,
    Shot(PathBuf),
    Quit,
}

pub const PANES: &[&str] = &["control", "numbers", "more"];

pub fn parse(text: &str) -> Result<Vec<Step>, String> {
    let seconds = |cmd: &str, arg: &str| {
        arg.parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (0.0..3600.0).contains(v))
            .map(Duration::from_secs_f64)
            .ok_or_else(|| format!("{cmd}: needs seconds, got {arg:?}"))
    };
    let mut steps = Vec::new();
    for part in text
        .split([';', '\n'])
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        let (cmd, arg) = part
            .split_once(char::is_whitespace)
            .map_or((part, ""), |(c, a)| (c, a.trim()));
        let words = || match arg {
            "" => Err(format!("{cmd}: needs an argument")),
            a => Ok(a.to_string()),
        };
        steps.push(match cmd {
            "wait" => Step::Wait(seconds(cmd, arg)?),
            "add" => Step::Add,
            "pick" => Step::Pick(words()?),
            "click" => Step::Click(words()?),
            "press" => Step::Hold(Duration::from_millis(80), words()?),
            "hold" => {
                let (t, name) = arg
                    .split_once(char::is_whitespace)
                    .ok_or("hold: needs SECONDS and a button")?;
                Step::Hold(seconds(cmd, t)?, name.trim().into())
            }
            "pane" if PANES.contains(&arg) => Step::Pane(arg.into()),
            "pane" => return Err(format!("pane: one of {}, got {arg:?}", PANES.join(", "))),
            "type" => Step::Type(words()?),
            "back" => Step::Back,
            "shot" => Step::Shot(words()?.into()),
            "quit" => Step::Quit,
            other => return Err(format!("unknown step {other:?}")),
        });
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_every_step() {
        let s = parse(
            "wait 0.5; add; pick TV\nclick Send power; press Volume up; hold 1.5 Volume down;
             pane more; type LG; back; shot /tmp/x.png; quit",
        )
        .unwrap();
        assert_eq!(s.len(), 11);
        assert_eq!(s[3], Step::Click("Send power".into()));
        assert_eq!(
            s[5],
            Step::Hold(Duration::from_millis(1500), "Volume down".into())
        );
    }

    #[test]
    fn rejects_bad_steps() {
        for bad in [
            "wait -1",
            "wait x",
            "pick",
            "hold 1",
            "pane settings",
            "shot",
            "dance",
        ] {
            assert!(parse(bad).is_err(), "{bad}");
        }
        assert_eq!(parse(" ; ;").unwrap(), vec![]);
    }
}
