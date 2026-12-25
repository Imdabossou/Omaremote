// SPDX-License-Identifier: GPL-3.0-or-later
//! Infrared signals, and the marks and spaces (in microseconds) a remote
//! sends for them.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protocol {
    #[serde(rename = "NEC")]
    Nec,
    #[serde(rename = "NECext")]
    NecExt,
    #[serde(rename = "NEC42")]
    Nec42,
    #[serde(rename = "NEC42ext")]
    Nec42Ext,
    Samsung32,
    #[serde(rename = "RC5")]
    Rc5,
    #[serde(rename = "RC5X")]
    Rc5x,
    #[serde(rename = "RC6")]
    Rc6,
    #[serde(rename = "SIRC")]
    Sirc,
    #[serde(rename = "SIRC15")]
    Sirc15,
    #[serde(rename = "SIRC20")]
    Sirc20,
    Kaseikyo,
    #[serde(rename = "RCA")]
    Rca,
    Pioneer,
}

impl Protocol {
    /// By the name .ir files give it.
    pub fn from_name(name: &str) -> Option<Protocol> {
        use Protocol::*;
        Some(match name {
            "NEC" => Nec,
            "NECext" => NecExt,
            "NEC42" => Nec42,
            "NEC42ext" => Nec42Ext,
            "Samsung32" => Samsung32,
            "RC5" => Rc5,
            "RC5X" => Rc5x,
            "RC6" => Rc6,
            "SIRC" => Sirc,
            "SIRC15" => Sirc15,
            "SIRC20" => Sirc20,
            "Kaseikyo" => Kaseikyo,
            "RCA" => Rca,
            "Pioneer" => Pioneer,
            _ => return None,
        })
    }
}

/// What one button sends.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Signal {
    Code {
        #[serde(rename = "p")]
        protocol: Protocol,
        #[serde(rename = "a")]
        address: u32,
        #[serde(rename = "c")]
        command: u32,
    },
    /// Recorded marks and spaces, starting with a mark.
    Raw {
        #[serde(rename = "f")]
        carrier: u32,
        /// Percent of the carrier's period the LED is on.
        #[serde(rename = "d")]
        duty: u32,
        #[serde(rename = "t")]
        times: Vec<u32>,
    },
}

/// One transmission: marks and spaces in turn, from a mark to a mark.
#[derive(Debug, Clone, PartialEq)]
pub struct Burst {
    pub carrier: u32,
    pub duty: u32,
    pub times: Vec<u32>,
}

impl Burst {
    pub fn length_us(&self) -> u64 {
        self.times.iter().map(|&t| u64::from(t)).sum()
    }
}

/// A button press as bursts: what a tap sends, and what follows for as long
/// as the button is held.
#[derive(Debug, Clone, PartialEq)]
pub struct Press {
    pub first: Burst,
    pub repeat: Burst,
    /// From the start of one burst to the start of the next.
    pub period_us: u64,
}

/// The kernel takes at most 1024 values in one write, and an odd number of
/// them, and at most a second of them (IR_MAX_DURATION).
const MAX_TIMES: usize = 1023;
const MAX_LENGTH_US: u64 = 1_000_000;
const DUTY: u32 = 33;

impl Signal {
    /// Whether this signal can be sent at all.
    pub fn valid(&self) -> bool {
        match self {
            Signal::Code { .. } => true,
            Signal::Raw {
                carrier,
                duty,
                times,
            } => {
                (10_000..=100_000).contains(carrier)
                    && (1..=99).contains(duty)
                    && !times.is_empty()
                    && !times.contains(&0)
            }
        }
    }

    /// The same button of the same remote: equal codes, or recordings that
    /// differ by no more than two recordings of one button do.
    pub fn same_as(&self, other: &Signal) -> bool {
        match (self, other) {
            (Signal::Raw { times: a, .. }, Signal::Raw { times: b, .. }) => {
                a.len() == b.len()
                    && a.iter().zip(b).all(|(&x, &y)| {
                        let (x, y) = (u64::from(x), u64::from(y));
                        x.abs_diff(y) <= 150.max(x.max(y) / 5)
                    })
            }
            _ => self == other,
        }
    }

    /// `toggle` alternates between presses: RC5 and RC6 tell a new press
    /// from a held button by it.
    pub fn press(&self, toggle: bool) -> Press {
        match self {
            Signal::Raw {
                carrier,
                duty,
                times,
            } => {
                let first = Burst {
                    carrier: *carrier,
                    duty: *duty,
                    times: sendable(times),
                };
                let period_us = (first.length_us() + 45_000).max(110_000);
                Press {
                    repeat: first.clone(),
                    first,
                    period_us,
                }
            }
            Signal::Code {
                protocol,
                address,
                command,
            } => code(*protocol, *address, *command, toggle),
        }
    }
}

/// As much of a recording as the kernel takes, ending with a mark.
fn sendable(times: &[u32]) -> Vec<u32> {
    let mut total = 0;
    let mut n = 0;
    for &t in times.iter().take(MAX_TIMES) {
        total += u64::from(t);
        if total > MAX_LENGTH_US {
            break;
        }
        n += 1;
    }
    if n % 2 == 0 {
        n = n.max(1) - 1;
    }
    if n == 0 {
        return vec![times
            .first()
            .copied()
            .unwrap_or(1)
            .min(MAX_LENGTH_US as u32)];
    }
    times[..n].to_vec()
}

fn code(protocol: Protocol, address: u32, command: u32, toggle: bool) -> Press {
    use Protocol::*;
    let burst = |carrier: u32, times: Vec<u32>| Burst {
        carrier,
        duty: DUTY,
        times,
    };
    let (a, c) = (u64::from(address), u64::from(command));
    let inv = |v: u64, bits: u32| !v & ((1 << bits) - 1);
    match protocol {
        Nec | NecExt | Nec42 | Nec42Ext => {
            let (data, bits) = match protocol {
                Nec => {
                    let (a, c) = (a & 0xff, c & 0xff);
                    (a | inv(a, 8) << 8 | c << 16 | inv(c, 8) << 24, 32)
                }
                NecExt => (a & 0xffff | (c & 0xffff) << 16, 32),
                Nec42 => {
                    let (a, c) = (a & 0x1fff, c & 0xff);
                    (a | inv(a, 13) << 13 | c << 26 | inv(c, 8) << 34, 42)
                }
                _ => (a & 0x3ff_ffff | (c & 0xffff) << 26, 42),
            };
            Press {
                first: burst(
                    38_000,
                    distance(&[9000, 4500], 560, [560, 1690], data, bits),
                ),
                // A held NEC button sends a short "still held" burst.
                repeat: burst(38_000, vec![9000, 2250, 560]),
                period_us: 110_000,
            }
        }
        Samsung32 => {
            let (a, c) = (a & 0xff, c & 0xff);
            let data = a | a << 8 | c << 16 | inv(c, 8) << 24;
            again(
                burst(38_000, distance(&[4500, 4500], 550, [550, 1650], data, 32)),
                108_000,
            )
        }
        Kaseikyo => {
            // id (2) | vendor (16) | genre1 (4) | genre2 (4), command (10)
            let (id, vendor) = (a >> 24 & 3, a >> 8 & 0xffff);
            let (genre1, genre2) = (a >> 4 & 0xf, a & 0xf);
            let p = (vendor & 0xff) ^ (vendor >> 8);
            let b2 = ((p & 0xf) ^ (p >> 4)) | genre1 << 4;
            let b3 = genre2 | (c & 0xf) << 4;
            let b4 = id << 6 | (c >> 4 & 0x3f);
            let data = vendor | b2 << 16 | b3 << 24 | b4 << 32 | (b2 ^ b3 ^ b4) << 40;
            again(
                burst(38_000, distance(&[3456, 1728], 432, [432, 1296], data, 48)),
                130_000,
            )
        }
        Rca => {
            let (a, c) = (a & 0xf, c & 0xff);
            let data = a | c << 4 | inv(a, 4) << 12 | inv(c, 8) << 16;
            again(
                burst(38_000, distance(&[4000, 4000], 500, [1000, 2000], data, 24)),
                80_000,
            )
        }
        Pioneer => {
            // Sent twice at least, 26 ms apart.
            let (a, c) = (a & 0xff, c & 0xff);
            let data = a | inv(a, 8) << 8 | c << 16 | inv(c, 8) << 24;
            let one = distance(&[8500, 4225], 500, [500, 1500], data, 32);
            let times = repeated(&one, 2, |_| 26_000);
            again(burst(40_000, times), 210_000)
        }
        Sirc | Sirc15 | Sirc20 => {
            // The width of the marks carries the bits, and Sony's devices
            // want to see a code three times, 45 ms apart.
            let bits = match protocol {
                Sirc => 5,
                Sirc15 => 8,
                _ => 13,
            };
            let data = c & 0x7f | (a & ((1 << bits) - 1)) << 7;
            let mut one = vec![2400];
            for i in 0..7 + bits {
                one.push(600);
                one.push(if data >> i & 1 == 1 { 1200 } else { 600 });
            }
            let one_us: u32 = one.iter().sum();
            Press {
                first: burst(40_000, repeated(&one, 3, |_| 45_000 - one_us)),
                repeat: burst(40_000, one),
                period_us: 45_000,
            }
        }
        Rc5 | Rc5x => {
            // Highest bit first; a one is a space and then a mark.
            let field = u64::from(protocol == Rc5);
            let data = 1 << 13 | field << 12 | u64::from(toggle) << 11 | (a & 0x1f) << 6 | c & 0x3f;
            let levels = (0..14).rev().flat_map(|i| {
                let one = data >> i & 1 == 1;
                [(!one, 888), (one, 888)]
            });
            again(burst(36_000, merged(levels)), 114_000)
        }
        Rc6 => {
            // A one is a mark and then a space; the toggle bit is twice as
            // long as the others.
            let data = 1 << 20 | u64::from(toggle) << 16 | (a & 0xff) << 8 | c & 0xff;
            let levels = [(true, 2666), (false, 889)]
                .into_iter()
                .chain((0..21).rev().flat_map(|i| {
                    let one = data >> i & 1 == 1;
                    let t = if i == 16 { 888 } else { 444 };
                    [(one, t), (!one, t)]
                }));
            again(burst(36_000, merged(levels)), 107_000)
        }
    }
}

/// A protocol whose held button sends the same burst again.
fn again(burst: Burst, period_us: u64) -> Press {
    Press {
        first: burst.clone(),
        repeat: burst,
        period_us,
    }
}

/// `one` sent `n` times in one burst.
fn repeated(one: &[u32], n: usize, gap: impl Fn(usize) -> u32) -> Vec<u32> {
    let mut times = one.to_vec();
    for i in 1..n {
        times.push(gap(i));
        times.extend_from_slice(one);
    }
    times
}

/// A header, then a mark for each bit (lowest first) with its value in the
/// length of the space after it, and a last mark.
fn distance(header: &[u32], mark: u32, space: [u32; 2], data: u64, bits: u32) -> Vec<u32> {
    let mut times = header.to_vec();
    for i in 0..bits {
        times.push(mark);
        times.push(space[(data >> i & 1) as usize]);
    }
    times.push(mark);
    times
}

/// Levels in order, with neighbours of one level joined, from the first
/// mark to the last.
fn merged(levels: impl Iterator<Item = (bool, u32)>) -> Vec<u32> {
    let mut times: Vec<u32> = Vec::new();
    let mut last = false;
    for (mark, t) in levels {
        match times.last_mut() {
            Some(l) if mark == last => *l += t,
            None if !mark => continue,
            _ => times.push(t),
        }
        last = mark;
    }
    if !last {
        times.pop();
    }
    times
}

#[cfg(test)]
mod tests {
    use super::*;
    use Protocol::*;

    const ALL: [Protocol; 14] = [
        Nec, NecExt, Nec42, Nec42Ext, Samsung32, Rc5, Rc5x, Rc6, Sirc, Sirc15, Sirc20, Kaseikyo,
        Rca, Pioneer,
    ];

    fn first(protocol: Protocol, address: u32, command: u32) -> Vec<u32> {
        code(protocol, address, command, false).first.times
    }

    /// The bits of a pulse-distance burst, lowest first.
    fn bits(times: &[u32], threshold: u32) -> u64 {
        times[2..]
            .chunks_exact(2)
            .enumerate()
            .fold(0, |d, (i, p)| d | u64::from(p[1] > threshold) << i)
    }

    #[test]
    fn nec_power_of_an_lg_tv() {
        let t = first(Nec, 0x04, 0x08);
        assert_eq!((t.len(), &t[..2]), (67, &[9000, 4500][..]));
        // The well-known 20DF10EF, as LG's remotes send it.
        assert_eq!((bits(&t, 1000) as u32).reverse_bits(), 0x20DF_10EF);
    }

    #[test]
    fn samsung_power() {
        let t = first(Samsung32, 0x07, 0x02);
        assert_eq!((bits(&t, 1000) as u32).reverse_bits(), 0xE0E0_40BF);
    }

    #[test]
    fn panasonic_power() {
        // Panasonic TV power: 40 04 01 00 BC BD.
        let t = first(Kaseikyo, 0x0020_0280, 0x3D0);
        let b = bits(&t, 800).to_le_bytes().map(u8::reverse_bits);
        assert_eq!(&b[..6], &[0x40, 0x04, 0x01, 0x00, 0xBC, 0xBD]);
    }

    #[test]
    fn sony_power_goes_out_three_times() {
        let p = code(Sirc, 1, 21, false);
        assert_eq!(p.repeat.times.len(), 25);
        assert_eq!(p.first.times.len(), 25 * 3 + 2);
        let widths: Vec<u32> = p.repeat.times[2..].iter().step_by(2).copied().collect();
        // 21 in seven bits, then 1 in five.
        assert_eq!(
            widths,
            [1200, 600, 1200, 600, 1200, 600, 600, 1200, 600, 600, 600, 600]
        );
        let gap = p.first.times[25];
        assert_eq!(p.repeat.times.iter().sum::<u32>() + gap, 45_000);
    }

    #[test]
    fn pioneer_goes_out_twice() {
        let t = first(Pioneer, 0xAF, 0x36);
        assert_eq!((t.len(), t[67]), (67 * 2 + 1, 26_000));
        assert_eq!(t[..67], t[68..]);
    }

    #[test]
    fn rc5_and_rc6_toggle_between_presses() {
        for p in [Rc5, Rc5x, Rc6] {
            let (a, b) = (code(p, 0, 12, false), code(p, 0, 12, true));
            assert_ne!(a.first, b.first);
            assert_eq!(a.first, a.repeat);
            assert_eq!(a.first.length_us() / 1000, b.first.length_us() / 1000);
        }
        // Philips TV power in RC5: 11 0 00000 001100.
        assert_eq!(
            first(Rc5, 0, 12),
            [
                888, 888, 1776, 888, 888, 888, 888, 888, 888, 888, 888, 888, 888, 888, 888, 888,
                888, 1776, 888, 888, 1776, 888, 888
            ]
        );
    }

    #[test]
    fn every_burst_is_one_the_kernel_takes() {
        for p in ALL {
            for (a, c) in [(0, 0), (u32::MAX, u32::MAX), (0x1234_5678, 0xA5A5)] {
                for toggle in [false, true] {
                    let press = code(p, a, c, toggle);
                    for b in [&press.first, &press.repeat] {
                        assert_eq!(b.times.len() % 2, 1, "{p:?}");
                        assert!(!b.times.contains(&0) && b.length_us() <= MAX_LENGTH_US);
                    }
                    assert!(press.period_us > press.repeat.length_us(), "{p:?}");
                    assert!(press.period_us > 0);
                }
            }
        }
    }

    #[test]
    fn recordings_are_cut_to_what_the_kernel_takes() {
        assert_eq!(sendable(&[9000, 4500, 560, 40_000]), [9000, 4500, 560]);
        assert_eq!(sendable(&[560; 3000]).len(), 1023);
        assert_eq!(sendable(&[500, 2_000_000, 500]), [500]);
        assert_eq!(sendable(&[2_000_000]), [1_000_000]);
    }

    #[test]
    fn two_recordings_of_one_button() {
        let raw = |times: &[u32]| Signal::Raw {
            carrier: 38_000,
            duty: 33,
            times: times.to_vec(),
        };
        assert!(raw(&[9000, 4500, 560]).same_as(&raw(&[9100, 4430, 600])));
        assert!(!raw(&[9000, 4500, 560]).same_as(&raw(&[9000, 4500, 1690])));
        assert!(!raw(&[9000, 4500, 560]).same_as(&raw(&[9000])));
    }
}
