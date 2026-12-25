// SPDX-License-Identifier: GPL-3.0-or-later
//! Writes data/codes.pack from a checkout of Flipper-IRDB (CC0):
//! `cargo run --release --example make-pack -- CHECKOUT data/codes.pack`.
//!
//! Its `_Converted_` folder stays out: those codes come from other
//! databases, some with terms of their own.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context};
use omaremote::flipper;
use omaremote::pack::{self, Model};

/// Folders of the collection, and what Omaremote calls them, in the order
/// they are listed. A folder that isn't here comes after these.
const KINDS: &[(&str, &str)] = &[
    ("TVs", "TV"),
    ("SoundBars", "Soundbar"),
    ("Audio_and_Video_Receivers", "Amplifier"),
    ("Speakers", "Speaker"),
    ("Projectors", "Projector"),
    ("Cable_Boxes", "TV box"),
    ("Streaming_Devices", "Streaming stick"),
    ("LED_Lighting", "LED lights"),
    ("Fans", "Fan"),
    ("ACs", "Air conditioner"),
    ("Heaters", "Heater"),
    ("Blu-Ray", "Blu-ray player"),
    ("DVD_Players", "DVD player"),
    ("CD_Players", "CD player"),
    ("DVB-T", "DVB-T receiver"),
    ("Air_Purifiers", "Air purifier"),
    ("Humidifiers", "Humidifier"),
    ("Vacuum_Cleaners", "Vacuum cleaner"),
    ("Fireplaces", "Fireplace"),
    ("Monitors", "Monitor"),
    ("Cameras", "Camera"),
    ("VCR", "Video recorder"),
    ("KVMs", "KVM"),
];

fn main() -> anyhow::Result<()> {
    let mut args = std::env::args_os().skip(1).map(PathBuf::from);
    let (root, out) = (args.next(), args.next());
    let (root, out) = root.zip(out).context("usage: make-pack CHECKOUT OUTPUT")?;
    let head = std::process::Command::new("git")
        .arg("-C")
        .arg(&root)
        .args(["log", "-1", "--format=%H"])
        .output()?;
    let commit = String::from_utf8(head.stdout)?.trim().to_string();
    ensure!(commit.len() == 40, "{} isn't a checkout", root.display());

    let mut files = Vec::new();
    collect(&root, &mut files)?;
    files.sort();
    // (kind's place, kind) -> brand -> remotes
    let mut kinds: BTreeMap<(usize, String), BTreeMap<String, Vec<Model>>> = BTreeMap::new();
    let (mut remotes, mut buttons, mut empty) = (0, 0, 0);
    for path in files {
        let rel = path.strip_prefix(&root)?;
        let parts: Vec<String> = rel
            .iter()
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let (Some(folder), Some(file)) = (parts.first(), parts.last()) else {
            continue;
        };
        if parts.len() < 2 || folder.starts_with('_') || folder.starts_with("Universal") {
            continue;
        }
        let found = flipper::parse(&String::from_utf8_lossy(&std::fs::read(&path)?));
        if found.is_empty() {
            empty += 1;
            continue;
        }
        let kind = match KINDS.iter().position(|(f, _)| f == folder) {
            Some(i) => (i, KINDS[i].1.to_string()),
            None => (KINDS.len(), words(&folder.replace("KVM", "KVMs"))),
        };
        let stem = words(file.trim_end_matches(".ir"));
        let brand = match parts.len() {
            2 => stem.split(' ').next().unwrap_or(&stem).to_string(),
            _ => words(&parts[1]),
        };
        let model = stem
            .get(..brand.len())
            .filter(|start| start.eq_ignore_ascii_case(&brand))
            .map(|_| &stem[brand.len()..])
            // "LG55" is a model, not the brand LG's "55".
            .filter(|m| !m.starts_with(char::is_alphanumeric))
            .map(|m| m.trim_matches([' ', '-']))
            .filter(|m| !m.is_empty())
            .unwrap_or(&stem);
        remotes += 1;
        buttons += found.len();
        // "samsung" and "Samsung" are one brand.
        let brands = kinds.entry(kind).or_default();
        let known = brands
            .keys()
            .find(|k| k.to_lowercase() == brand.to_lowercase())
            .cloned();
        brands
            .entry(known.unwrap_or(brand))
            .or_default()
            .push(Model {
                name: model.into(),
                buttons: found,
            });
    }
    let mut list = Vec::new();
    for ((_, kind), brands) in kinds {
        let mut brands: Vec<_> = brands.into_iter().collect();
        brands.sort_by_key(|(b, _)| b.to_lowercase());
        for (brand, models) in brands {
            list.push((kind.clone(), brand, models));
        }
    }
    let mut data = Vec::new();
    pack::write(&format!("Flipper-IRDB {commit}"), list, &mut data)?;
    std::fs::write(&out, &data)?;
    println!(
        "{remotes} remotes, {buttons} buttons, {} KB ({empty} files without a usable button)",
        data.len() / 1024
    );
    Ok(())
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        // A link could lead anywhere.
        let kind = entry.file_type()?;
        if kind.is_dir() && entry.file_name() != ".git" {
            collect(&path, out)?;
        } else if kind.is_file() && path.extension().is_some_and(|e| e == "ir") {
            out.push(path);
        }
    }
    Ok(())
}

fn words(name: &str) -> String {
    name.replace('_', " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}
