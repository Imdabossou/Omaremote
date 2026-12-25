// SPDX-License-Identifier: GPL-3.0-or-later
//! Flipper's .ir files, the format the free code collections and many
//! people's own recordings come in.

use crate::signal::{Protocol, Signal};
use crate::store::Button;

/// The largest file read as a remote. The biggest in the collection is
/// under 1 MB.
pub const MAX_FILE: usize = 4 << 20;

/// The buttons of an .ir file that can be sent, in its order. Buttons of
/// protocols Omaremote doesn't know are left out.
pub fn parse(text: &str) -> Vec<Button> {
    let mut buttons = Vec::new();
    let mut b = Entry::default();
    for line in text.lines() {
        let line = line.trim();
        let Some((key, value)) = line.split_once(':') else {
            continue;
        };
        let value = value.trim();
        if key == "name" {
            buttons.extend(std::mem::take(&mut b).finish());
        }
        match key {
            "name" => b.name = value.into(),
            "type" => b.raw = value == "raw",
            "protocol" => b.protocol = Protocol::from_name(value),
            "address" => b.address = number(value),
            "command" => b.command = number(value),
            "frequency" => b.carrier = value.parse().ok(),
            "duty_cycle" => b.duty = value.parse().ok(),
            "data" => b.times = value.split_whitespace().map(|t| t.parse().ok()).collect(),
            _ => {}
        }
    }
    buttons.extend(b.finish());
    buttons
}

#[derive(Default)]
struct Entry {
    name: String,
    raw: bool,
    protocol: Option<Protocol>,
    address: Option<u32>,
    command: Option<u32>,
    carrier: Option<u32>,
    duty: Option<f32>,
    times: Option<Vec<u32>>,
}

impl Entry {
    fn finish(self) -> Option<Button> {
        if self.name.is_empty() {
            return None;
        }
        let signal = if self.raw {
            let duty = self.duty.filter(|d| *d > 0.0 && *d < 1.0).unwrap_or(0.33);
            Signal::Raw {
                carrier: self.carrier.unwrap_or(38_000),
                duty: (duty * 100.0).round().clamp(1.0, 99.0) as u32,
                times: self.times?,
            }
        } else {
            Signal::Code {
                protocol: self.protocol?,
                address: self.address?,
                command: self.command?,
            }
        };
        signal.valid().then_some(Button {
            name: self.name,
            signal,
        })
    }
}

/// "07 00 00 00", lowest byte first.
fn number(text: &str) -> Option<u32> {
    let mut n = 0;
    let mut bytes = 0;
    for (i, part) in text.split_whitespace().enumerate() {
        n |= u32::from(u8::from_str_radix(part, 16).ok()?).checked_shl(8 * i as u32)?;
        bytes += 1;
    }
    (bytes > 0).then_some(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_codes_and_recordings() {
        let b = parse(
            "Filetype: IR signals file\nVersion: 1\n# A TV\nname: Power\ntype: parsed\n\
             protocol: NECext\naddress: 86 05 00 00\ncommand: 0F F0 00 00\n#\n\
             name: Eco: on\r\ntype: raw\r\nfrequency: 36000\r\nduty_cycle: 0.330000\r\n\
             data: 9000 4500 560\r\n#\n\
             name: Odd\ntype: parsed\nprotocol: Unheard\naddress: 00\ncommand: 00\n\
             name: Broken\ntype: raw\nfrequency: 38000\ndata: 9000 x 560\n\
             name: Empty\ntype: raw\nfrequency: 38000\ndata:\n",
        );
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].name, "Power");
        assert_eq!(
            b[0].signal,
            Signal::Code {
                protocol: Protocol::NecExt,
                address: 0x0586,
                command: 0xF00F
            }
        );
        assert_eq!(b[1].name, "Eco: on");
        assert_eq!(
            b[1].signal,
            Signal::Raw {
                carrier: 36_000,
                duty: 33,
                times: vec![9000, 4500, 560]
            }
        );
    }

    #[test]
    fn a_field_never_carries_over_to_the_next_button() {
        let b = parse(
            "name: A\ntype: parsed\nprotocol: NEC\naddress: 04 00 00 00\ncommand: 08 00 00 00\n\
             name: B\ntype: parsed\nprotocol: NEC\ncommand: 09 00 00 00\n",
        );
        assert_eq!(b.len(), 1);
        assert!(parse("not a remote").is_empty());
        assert_eq!(number("01 02 03 04 05"), None);
        assert_eq!(number(""), None);
    }
}
