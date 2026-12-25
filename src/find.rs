// SPDX-License-Identifier: GPL-3.0-or-later
//! Finding which of a brand's remotes fits the device in the room: send
//! the power code most of them share, ask whether anything happened, and
//! go on with the ones that are left.

use std::collections::BTreeMap;

use crate::keys::Key;
use crate::signal::Signal;
use crate::store::{key_map, Button};

/// The buttons tried, in this order: what everybody notices first.
const STEPS: [Key; 6] = [
    Key::Power,
    Key::VolUp,
    Key::Mute,
    Key::Menu,
    Key::ChUp,
    Key::Ok,
];

struct Candidate {
    remote: usize,
    keys: BTreeMap<Key, usize>,
    size: usize,
}

struct Group {
    signal: Signal,
    /// Indices into `candidates`.
    members: Vec<usize>,
}

/// What to do next.
#[derive(Debug, Clone, PartialEq)]
pub enum Next {
    /// Send this and ask whether the device reacted: the `n`th of `of`.
    Try {
        key: Key,
        signal: Signal,
        n: usize,
        of: usize,
    },
    /// This one: an index into the remotes given.
    Found(usize),
    /// No code did anything.
    NotFound,
}

pub struct Finder {
    candidates: Vec<Candidate>,
    step: usize,
    groups: Vec<Group>,
    tried: usize,
    /// Some code has worked.
    hit: bool,
}

impl Finder {
    pub fn new<'a>(remotes: impl IntoIterator<Item = &'a [Button]>) -> Finder {
        let candidates: Vec<Candidate> = remotes
            .into_iter()
            .enumerate()
            .map(|(remote, buttons)| Candidate {
                remote,
                keys: key_map(buttons),
                size: buttons.len(),
            })
            .collect();
        Finder {
            candidates,
            step: 0,
            groups: Vec::new(),
            tried: 0,
            hit: false,
        }
    }

    /// The question to ask now. `remotes` is what `new` was given.
    pub fn next(&mut self, remotes: &[&[Button]]) -> Next {
        loop {
            if let Some(g) = self.groups.get(self.tried) {
                return Next::Try {
                    key: STEPS[self.step],
                    signal: g.signal.clone(),
                    n: self.tried + 1,
                    of: self.groups.len(),
                };
            }
            if !self.groups.is_empty() {
                // None of this button's codes worked.
                if !self.hit {
                    // Remotes without the button are still to try.
                    let key = STEPS[self.step];
                    self.candidates.retain(|c| !c.keys.contains_key(&key));
                }
                self.advance();
            }
            if self.candidates.is_empty() {
                return Next::NotFound;
            }
            if self.step >= STEPS.len() {
                return match self.hit {
                    true => Next::Found(self.best()),
                    false => Next::NotFound,
                };
            }
            self.groups = self.group(remotes, STEPS[self.step]);
            // One code for all that are left tells nothing new.
            if self.groups.is_empty() || (self.hit && self.groups.len() == 1) {
                self.advance();
            }
        }
    }

    fn advance(&mut self) {
        self.step += 1;
        self.groups.clear();
        self.tried = 0;
    }

    /// The device reacted to the code that `next` gave.
    pub fn worked(&mut self) {
        let Some(g) = self.groups.get(self.tried) else {
            return;
        };
        let keep = &g.members;
        let mut i = 0;
        self.candidates.retain(|_| {
            i += 1;
            keep.contains(&(i - 1))
        });
        self.hit = true;
        self.advance();
    }

    /// It didn't.
    pub fn did_nothing(&mut self) {
        self.tried += 1;
    }

    /// Of remotes that work alike, the one with the most to offer.
    fn best(&self) -> usize {
        self.candidates
            .iter()
            .max_by_key(|c| (c.keys.len(), c.size, std::cmp::Reverse(c.remote)))
            .map_or(0, |c| c.remote)
    }

    /// The candidates by what they send for `key`, the most common first.
    fn group(&self, remotes: &[&[Button]], key: Key) -> Vec<Group> {
        let mut groups: Vec<Group> = Vec::new();
        for (i, c) in self.candidates.iter().enumerate() {
            let Some(signal) = c
                .keys
                .get(&key)
                .and_then(|&b| remotes.get(c.remote)?.get(b))
                .map(|b| &b.signal)
            else {
                continue;
            };
            match groups.iter_mut().find(|g| g.signal.same_as(signal)) {
                Some(g) => g.members.push(i),
                None => groups.push(Group {
                    signal: signal.clone(),
                    members: vec![i],
                }),
            }
        }
        // A stable sort: the same order every time.
        groups.sort_by_key(|g| std::cmp::Reverse(g.members.len()));
        groups
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::Protocol;

    fn remote(buttons: &[(&str, u32)]) -> Vec<Button> {
        buttons
            .iter()
            .map(|&(name, command)| Button {
                name: name.into(),
                signal: Signal::Code {
                    protocol: Protocol::Nec,
                    address: 1,
                    command,
                },
            })
            .collect()
    }

    /// Answers like a device that is controlled by `real`.
    fn find(remotes: &[Vec<Button>], real: &[Button]) -> (Next, Vec<(Key, usize, usize)>) {
        let slices: Vec<&[Button]> = remotes.iter().map(Vec::as_slice).collect();
        let mut f = Finder::new(slices.iter().copied());
        let mut asked = Vec::new();
        for _ in 0..100 {
            match f.next(&slices) {
                Next::Try { key, signal, n, of } => {
                    asked.push((key, n, of));
                    match real.iter().any(|b| b.signal == signal) {
                        true => f.worked(),
                        false => f.did_nothing(),
                    }
                }
                done => return (done, asked),
            }
        }
        panic!("asks for ever: {asked:?}");
    }

    #[test]
    fn the_common_code_first_then_narrower() {
        let remotes = [
            remote(&[("Power", 9), ("Vol_up", 5)]),
            remote(&[("Power", 1), ("Vol_up", 2)]),
            remote(&[("Power", 1), ("Vol_up", 3)]),
            remote(&[("Power", 1), ("Vol_up", 3), ("Mute", 4)]),
        ];
        let (found, asked) = find(&remotes, &remotes[3]);
        assert_eq!(found, Next::Found(3), "the one with more buttons");
        assert_eq!(asked, [(Key::Power, 1, 2), (Key::VolUp, 1, 2)]);
        let (found, asked) = find(&remotes, &remotes[1]);
        assert_eq!(found, Next::Found(1));
        assert_eq!(asked.len(), 3);
        // The only one left needs no more questions.
        assert_eq!(find(&remotes, &remotes[0]).1.len(), 2);
    }

    #[test]
    fn every_remote_is_reached() {
        let remotes = [
            remote(&[("Power", 1), ("Vol_up", 1)]),
            remote(&[("Vol_up", 2), ("Mute", 3)]),
            remote(&[("Mute", 5)]),
        ];
        for (i, r) in remotes.iter().enumerate() {
            assert_eq!(find(&remotes, r).0, Next::Found(i), "{i}");
        }
    }

    #[test]
    fn a_later_no_keeps_what_worked() {
        // Power works and no volume code does: the TV may be off by then.
        let remotes = [
            remote(&[("Power", 1), ("Vol_up", 2)]),
            remote(&[("Power", 1), ("Vol_up", 3)]),
        ];
        let (found, asked) = find(&remotes, &remote(&[("Power", 1)]));
        assert_eq!(found, Next::Found(0));
        assert_eq!(asked.len(), 3);
    }

    #[test]
    fn nothing_fits() {
        let remotes = [remote(&[("Power", 1)]), remote(&[("Netflix", 1)])];
        assert_eq!(find(&remotes, &[]).0, Next::NotFound);
        assert_eq!(find(&[], &[]).0, Next::NotFound);
    }
}
