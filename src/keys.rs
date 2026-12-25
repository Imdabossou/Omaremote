// SPDX-License-Identifier: GPL-3.0-or-later
//! What a button is for, from the many names people give it.

/// The buttons with a place of their own on the remote page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Key {
    Power,
    VolUp,
    VolDown,
    Mute,
    ChUp,
    ChDown,
    Up,
    Down,
    Left,
    Right,
    Ok,
    Back,
    Home,
    Menu,
    Info,
    Source,
    Digit(u8),
}

impl Key {
    /// What the finder and tooltips call it.
    pub fn label(self) -> String {
        match self {
            Key::Power => "Power",
            Key::VolUp => "Volume up",
            Key::VolDown => "Volume down",
            Key::Mute => "Mute",
            Key::ChUp => "Channel up",
            Key::ChDown => "Channel down",
            Key::Up => "Up",
            Key::Down => "Down",
            Key::Left => "Left",
            Key::Right => "Right",
            Key::Ok => "OK",
            Key::Back => "Back",
            Key::Home => "Home",
            Key::Menu => "Menu",
            Key::Info => "Info",
            Key::Source => "Input",
            Key::Digit(d) => return d.to_string(),
        }
        .into()
    }

    pub fn from_name(name: &str) -> Option<Key> {
        let plain: String = name
            .trim()
            .to_lowercase()
            .chars()
            .map(|c| if "_-./".contains(c) { ' ' } else { c })
            .collect();
        let plain = plain.split_whitespace().collect::<String>();
        // "Vol+" and "Vol-": the signs mean something only at the end.
        let sign = match name.trim().chars().last() {
            Some('+') => "+",
            Some('-' | '−') => "-",
            _ => "",
        };
        let stem = plain.trim_end_matches(['+', '−']);
        Some(match (stem, sign) {
            (
                "power" | "powertoggle" | "onoff" | "standby" | "pwr" | "poweronoff" | "tvpower",
                "",
            ) => Key::Power,
            ("volup" | "volumeup" | "vup", "") | ("vol" | "volume" | "v", "+") => Key::VolUp,
            ("voldn" | "voldown" | "voldwn" | "volumedown" | "volumedn" | "vdown" | "vdn", "")
            | ("vol" | "volume" | "v", "-") => Key::VolDown,
            ("mute" | "muting" | "volmute", "") => Key::Mute,
            (
                "chnext" | "chup" | "channelup" | "chanup" | "chnup" | "programup" | "progup"
                | "prup" | "pup",
                "",
            )
            | ("ch" | "chan" | "channel" | "p" | "pr" | "prog", "+") => Key::ChUp,
            (
                "chprev" | "chdown" | "chdn" | "chdwn" | "channeldown" | "chandown" | "chndown"
                | "programdown" | "progdown" | "progdwn" | "prdown" | "pdown",
                "",
            )
            | ("ch" | "chan" | "channel" | "p" | "pr" | "prog", "-") => Key::ChDown,
            ("up" | "arrowup" | "navup" | "uparrow", "") => Key::Up,
            ("down" | "dn" | "dwn" | "arrowdown" | "navdown" | "navdn" | "downarrow", "") => {
                Key::Down
            }
            ("left" | "lft" | "arrowleft" | "navleft" | "navlft" | "leftarrow", "") => Key::Left,
            ("right" | "rgt" | "arrowright" | "navright" | "navrgt" | "rightarrow", "") => {
                Key::Right
            }
            (
                "ok" | "enter" | "ent" | "select" | "center" | "centre" | "ctr" | "navok"
                | "naventer",
                "",
            ) => Key::Ok,
            ("back" | "return" | "exit" | "esc" | "navback", "") => Key::Back,
            ("home" | "smarthub" | "smart", "") => Key::Home,
            ("menu" | "settings" | "setup", "") => Key::Menu,
            ("info" | "display" | "infos", "") => Key::Info,
            (
                "source" | "input" | "inputs" | "sources" | "tvav" | "avsource" | "tvinput"
                | "tvvideo" | "inputselect",
                "",
            ) => Key::Source,
            (d, "") => {
                let d = d
                    .strip_prefix("numpad")
                    .or(d.strip_prefix("num"))
                    .or(d.strip_prefix("digit"))
                    .unwrap_or(d);
                match d.as_bytes() {
                    [c @ b'0'..=b'9'] => Key::Digit(c - b'0'),
                    _ => return None,
                }
            }
            _ => return None,
        })
    }
}

/// When several buttons of a remote could be one key ("Back" and "Exit"),
/// the plain name wins over its stand-ins.
pub fn rank(key: Key, name: &str) -> u8 {
    let n = name.trim().to_lowercase();
    let stand_in = match key {
        Key::Ok => matches!(n.as_str(), "enter" | "ent" | "select"),
        Key::Back => matches!(n.as_str(), "exit" | "esc"),
        Key::Home => n.starts_with("smart"),
        Key::Menu => matches!(n.as_str(), "settings" | "setup"),
        Key::Info => n == "display",
        _ => false,
    };
    u8::from(stand_in)
}

/// A button's name as shown: "vol_up" becomes "Vol up". Names cut short by
/// the recorder, or run together, are spelled out.
pub fn pretty(name: &str) -> String {
    let words = name.replace('_', " ");
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let known = match words.to_lowercase().as_str() {
        "fast fo" | "fastforward" | "fast fwd" | "ffwd" | "ff" | "fwd" => "Fast forward",
        "fast ba" | "rew" | "fast rewind" => "Rewind",
        "play pa" | "playpause" | "play pause" => "Play/pause",
        "ch list" | "chlist" => "Channel list",
        "prech" | "pre ch" | "prev ch" => "Last channel",
        "ttx/mix" | "ttx" | "txt" => "Teletext",
        "psize" | "p size" => "Picture size",
        "ad/subt." | "sttl" => "Subtitles",
        "fav" => "Favourite",
        "rec" => "Record",
        "temp+" => "Temp up",
        "temp-" => "Temp down",
        _ => "",
    };
    if !known.is_empty() {
        return known.into();
    }
    let mut chars = words.chars();
    match chars.next() {
        Some(c) => c.to_uppercase().chain(chars).collect(),
        None => name.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_people_use() {
        for (name, key) in [
            ("Power", Key::Power),
            ("ON_OFF", Key::Power),
            ("Vol_up", Key::VolUp),
            ("Vol+", Key::VolUp),
            ("VOL -", Key::VolDown),
            ("vol_dn", Key::VolDown),
            ("Volume down", Key::VolDown),
            ("Ch_next", Key::ChUp),
            ("CH-", Key::ChDown),
            ("P+", Key::ChUp),
            ("Enter", Key::Ok),
            ("Return", Key::Back),
            ("TV/AV", Key::Source),
            ("CTR", Key::Ok),
            ("Pr_up", Key::ChUp),
            ("Nav_dn", Key::Down),
            ("Vol_dwn", Key::VolDown),
            ("Numpad 8", Key::Digit(8)),
            ("7", Key::Digit(7)),
            ("Num_0", Key::Digit(0)),
        ] {
            assert_eq!(Key::from_name(name), Some(key), "{name}");
        }
        for name in [
            "", "+", "-", "10", "Netflix", "Power_on", "Bass+", "-/--", "Up+",
        ] {
            assert_eq!(Key::from_name(name), None, "{name}");
        }
    }

    #[test]
    fn stand_ins_come_second() {
        assert!(rank(Key::Back, "Back") < rank(Key::Back, "Exit"));
        assert!(rank(Key::Ok, "OK") < rank(Key::Ok, "Enter"));
    }

    #[test]
    fn names_as_shown() {
        assert_eq!(pretty("vol_up"), "Vol up");
        assert_eq!(pretty("  HDMI_1 "), "HDMI 1");
        assert_eq!(pretty("_"), "_");
    }
}
