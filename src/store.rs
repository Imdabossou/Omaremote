// SPDX-License-Identifier: GPL-3.0-or-later
//! Remotes, and the file the saved ones are kept in.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use anyhow::Context;
use serde::{Deserialize, Serialize};

use crate::keys::{rank, Key};
use crate::signal::Signal;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Button {
    #[serde(rename = "n")]
    pub name: String,
    #[serde(rename = "s")]
    pub signal: Signal,
}

/// Which button of a remote is which key: the first of the best-named.
pub fn key_map(buttons: &[Button]) -> BTreeMap<Key, usize> {
    let mut map: BTreeMap<Key, usize> = BTreeMap::new();
    for (i, b) in buttons.iter().enumerate() {
        let Some(key) = Key::from_name(&b.name) else {
            continue;
        };
        let better = map
            .get(&key)
            .is_none_or(|&j| rank(key, &b.name) < rank(key, &buttons[j].name));
        if better {
            map.insert(key, i);
        }
    }
    map
}

/// A remote someone saved. It holds its own codes, so it stays the same
/// whatever a later version's pack has.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Saved {
    pub id: u64,
    pub name: String,
    pub category: String,
    pub brand: String,
    pub model: String,
    pub buttons: Vec<Button>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Remotes {
    pub remotes: Vec<Saved>,
    /// The one shown last.
    pub last: Option<u64>,
}

impl Remotes {
    pub fn default_path() -> PathBuf {
        let data = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| std::env::var_os("HOME").map(|h| Path::new(&h).join(".local/share")))
            .unwrap_or_else(|| PathBuf::from("."));
        data.join("omaremote/remotes.json")
    }

    /// None saved yet is an empty list; a file that can't be read is an
    /// error, so that nobody saves over it.
    pub fn load(path: &Path) -> anyhow::Result<Remotes> {
        match std::fs::read(path) {
            Ok(text) => {
                serde_json::from_slice(&text).with_context(|| format!("reading {}", path.display()))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Remotes::default()),
            Err(e) => Err(e).with_context(|| format!("reading {}", path.display())),
        }
    }

    /// Written beside the old file and moved over it, so a full disk or an
    /// empty battery never leaves half a file.
    pub fn save(&self, path: &Path) -> anyhow::Result<()> {
        let dir = path.parent().context("no directory")?;
        std::fs::create_dir_all(dir)?;
        let new = path.with_extension("json.new");
        let mut f = std::fs::File::create(&new)?;
        f.write_all(&serde_json::to_vec(self)?)?;
        f.sync_all()?;
        std::fs::rename(&new, path)?;
        Ok(())
    }

    pub fn add(&mut self, mut remote: Saved) -> u64 {
        remote.id = self.remotes.iter().map(|r| r.id).max().unwrap_or(0) + 1;
        let id = remote.id;
        self.remotes.push(remote);
        self.last = Some(id);
        id
    }

    pub fn get(&self, id: u64) -> Option<&Saved> {
        self.remotes.iter().find(|r| r.id == id)
    }

    /// The remote to open with: the last one shown, or any.
    pub fn current(&self) -> Option<&Saved> {
        self.last
            .and_then(|id| self.get(id))
            .or(self.remotes.first())
    }

    pub fn remove(&mut self, id: u64) {
        self.remotes.retain(|r| r.id != id);
        if self.last == Some(id) {
            self.last = self.remotes.first().map(|r| r.id);
        }
    }

    pub fn rename(&mut self, id: u64, name: &str) {
        if let Some(r) = self.remotes.iter_mut().find(|r| r.id == id) {
            r.name = name.into();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::Protocol;

    pub fn button(name: &str, command: u32) -> Button {
        Button {
            name: name.into(),
            signal: Signal::Code {
                protocol: Protocol::Nec,
                address: 4,
                command,
            },
        }
    }

    fn remote(name: &str) -> Saved {
        Saved {
            id: 0,
            name: name.into(),
            category: "TV".into(),
            brand: "Example".into(),
            model: "X1".into(),
            buttons: vec![
                button("Power", 8),
                Button {
                    name: "Eco".into(),
                    signal: Signal::Raw {
                        carrier: 38_000,
                        duty: 33,
                        times: vec![9000, 4500, 560],
                    },
                },
            ],
        }
    }

    #[test]
    fn saved_remotes_come_back() {
        let dir = std::env::temp_dir().join(format!("omaremote-test-{}", std::process::id()));
        let path = dir.join("sub/remotes.json");
        let mut r = Remotes::load(&path).unwrap();
        assert_eq!(r, Remotes::default());
        let a = r.add(remote("Living room"));
        let b = r.add(remote("Bedroom"));
        assert_ne!(a, b);
        r.rename(a, "Lounge");
        r.save(&path).unwrap();
        let back = Remotes::load(&path).unwrap();
        assert_eq!(back, r);
        assert_eq!(back.current().unwrap().name, "Bedroom");
        assert_eq!(back.get(a).unwrap().name, "Lounge");
        r.remove(b);
        assert_eq!(r.current().unwrap().id, a);
        r.remove(a);
        assert!(r.current().is_none());

        std::fs::write(&path, "{\"remotes\": [").unwrap();
        assert!(Remotes::load(&path).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn the_plain_name_gets_the_key() {
        let b = [
            button("Exit", 1),
            button("Back", 2),
            button("Back", 3),
            button("Eco", 4),
        ];
        let m = key_map(&b);
        assert_eq!(m.get(&Key::Back), Some(&1));
        assert_eq!(m.len(), 1);
    }
}
