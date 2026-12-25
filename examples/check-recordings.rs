// SPDX-License-Identifier: GPL-3.0-or-later
//! Checks the encoder against recordings of real remotes: the .irtest
//! files of Flipper's firmware (applications/debug/unit_tests/resources/
//! unit_tests/infrared), which aren't part of this repository.
//! `cargo run --example check-recordings -- FOLDER`

use std::collections::BTreeMap;

use omaremote::signal::{Protocol, Signal};

fn close(a: u32, b: u32) -> bool {
    a.abs_diff(b) <= 250.max(b / 4)
}

fn main() -> anyhow::Result<()> {
    let dir = std::env::args().nth(1).expect("the folder");
    let (mut good, mut bad) = (0, 0);
    let mut paths: Vec<_> = std::fs::read_dir(dir)?.map(|e| e.unwrap().path()).collect();
    paths.sort();
    for path in paths {
        let text = std::fs::read_to_string(&path)?;
        let (mut raws, mut parsed) = (BTreeMap::new(), BTreeMap::new());
        for block in text.split("name: ").skip(1) {
            let name = block.lines().next().unwrap().trim().to_string();
            if block.contains("type: raw") {
                let times: Vec<u32> = block
                    .split_once("data:")
                    .unwrap()
                    .1
                    .split_whitespace()
                    .map_while(|t| t.parse().ok())
                    .collect();
                raws.insert(name, times);
            } else {
                let num = |v: &str| {
                    v.split_whitespace().enumerate().fold(0u32, |n, (i, b)| {
                        n | u32::from_str_radix(b, 16).unwrap() << (8 * i)
                    })
                };
                let mut messages = Vec::new();
                let (mut p, mut a, mut c) = (None, 0, 0);
                for line in block.lines() {
                    match line.split_once(": ") {
                        Some(("protocol", v)) => p = Protocol::from_name(v.trim()),
                        Some(("address", v)) => a = num(v),
                        Some(("command", v)) => c = num(v),
                        Some(("repeat", v)) if v.trim() == "false" => {
                            messages.push(Signal::Code {
                                protocol: p.unwrap(),
                                address: a,
                                command: c,
                            });
                        }
                        _ => {}
                    }
                }
                parsed.insert(name, messages);
            }
        }
        for (name, times) in &raws {
            let messages = &parsed[&name
                .replace("decoder_input", "decoder_expected")
                .replace("encoder_expected", "encoder_input")];
            // Recordings start with the pause before the first mark.
            let mut at = 0;
            for m in messages {
                let hit = [false, true]
                    .iter()
                    .filter_map(|&t| {
                        let ours = m.press(t).repeat.times;
                        // NEC's repeat is another burst, and Pioneer's holds
                        // the code twice: take one whole code.
                        let mut ours = if ours.len() == 3 {
                            m.press(t).first.times
                        } else {
                            ours
                        };
                        if let Some(pause) = ours.iter().position(|&t| t > 20_000) {
                            ours.truncate(pause);
                        }
                        (at..times.len().saturating_sub(ours.len() - 1))
                            .find(|&s| {
                                s % 2 == 1
                                    && ours.iter().zip(&times[s..]).all(|(&o, &r)| close(o, r))
                            })
                            .map(|s| s + ours.len())
                    })
                    .min();
                match hit {
                    Some(end) => {
                        good += 1;
                        at = end;
                    }
                    None => {
                        bad += 1;
                        println!(
                            "{} {name}: {m:?} not found",
                            path.file_name().unwrap().to_string_lossy()
                        );
                    }
                }
            }
        }
    }
    println!("{good} messages match, {bad} don't");
    Ok(())
}
