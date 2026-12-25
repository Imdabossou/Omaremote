// SPDX-License-Identifier: GPL-3.0-or-later
//! The transmitter: the kernel's /dev/lirc*, on a thread of its own, as a
//! write lasts as long as the signal. A press goes out at once, and again
//! for as long as the button is held.

use std::fs::{File, OpenOptions};
use std::io::Write;
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use anyhow::{bail, ensure, Context};

use crate::signal::{Burst, Signal};

// linux/lirc.h
const LIRC_GET_FEATURES: u64 = 0x8004_6900;
const LIRC_SET_SEND_MODE: u64 = 0x4004_6911;
const LIRC_SET_SEND_CARRIER: u64 = 0x4004_6913;
const LIRC_SET_SEND_DUTY_CYCLE: u64 = 0x4004_6915;
const LIRC_CAN_SEND_PULSE: u32 = 0x0000_0002;
const LIRC_CAN_SET_SEND_CARRIER: u32 = 0x0000_0100;
const LIRC_CAN_SET_SEND_DUTY_CYCLE: u32 = 0x0000_0200;
const LIRC_MODE_PULSE: u32 = 0x0000_0002;

/// A tap ends before this; only then does a button count as held.
const HOLD_AFTER: Duration = Duration::from_millis(350);
/// A lost release never keeps the transmitter on for longer.
const HOLD_LIMIT: Duration = Duration::from_secs(15);

fn ioctl(f: &File, request: u64, value: &mut u32) -> std::io::Result<()> {
    // SAFETY: every request above reads or writes one u32 at the pointer,
    // which is valid for the call; the fd is open.
    match unsafe { libc::ioctl(f.as_raw_fd(), request as _, value as *mut u32) } {
        -1 => Err(std::io::Error::last_os_error()),
        _ => Ok(()),
    }
}

/// Where signals go: a transmitter, or for tests a file that gets a line
/// for each burst.
enum Device {
    Lirc { file: File, features: u32 },
    Log(File),
}

impl Device {
    fn open(path: &Path) -> anyhow::Result<Device> {
        let is_device = std::fs::metadata(path).is_ok_and(|m| m.file_type().is_char_device());
        if !is_device {
            let file = OpenOptions::new().append(true).create(true).open(path)?;
            return Ok(Device::Log(file));
        }
        let file = OpenOptions::new().read(true).write(true).open(path)?;
        let mut features = 0;
        ioctl(&file, LIRC_GET_FEATURES, &mut features)?;
        ensure!(features & LIRC_CAN_SEND_PULSE != 0, "it only receives");
        ioctl(&file, LIRC_SET_SEND_MODE, &mut { LIRC_MODE_PULSE })?;
        Ok(Device::Lirc { file, features })
    }

    fn send(&mut self, burst: &Burst) -> anyhow::Result<()> {
        match self {
            Device::Lirc { file, features } => {
                if *features & LIRC_CAN_SET_SEND_CARRIER != 0 {
                    ioctl(file, LIRC_SET_SEND_CARRIER, &mut { burst.carrier })
                        .context("carrier")?;
                }
                if *features & LIRC_CAN_SET_SEND_DUTY_CYCLE != 0 {
                    ioctl(file, LIRC_SET_SEND_DUTY_CYCLE, &mut { burst.duty })
                        .context("duty cycle")?;
                }
                let bytes: Vec<u8> = burst.times.iter().flat_map(|t| t.to_ne_bytes()).collect();
                // One write is one signal: never write_all, which would
                // send the rest of a short write as a signal of its own.
                let n = file.write(&bytes)?;
                ensure!(n == bytes.len(), "only part of the signal went out");
            }
            Device::Log(file) => {
                let times: Vec<String> = burst.times.iter().map(u32::to_string).collect();
                writeln!(file, "{} {} {}", burst.carrier, burst.duty, times.join(" "))?;
                std::thread::sleep(Duration::from_micros(burst.length_us()));
            }
        }
        Ok(())
    }
}

/// The first transmitter there is: OMAREMOTE_DEVICE, or a /dev/lirc* that
/// can send. The error says what is missing, for people.
pub fn find() -> anyhow::Result<PathBuf> {
    if let Some(p) = std::env::var_os("OMAREMOTE_DEVICE") {
        return Ok(p.into());
    }
    let mut paths: Vec<PathBuf> = std::fs::read_dir("/dev")?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("lirc"))
        })
        .collect();
    paths.sort();
    let mut denied = false;
    for p in paths {
        match Device::open(&p) {
            Ok(_) => return Ok(p),
            Err(e) => {
                denied |= e
                    .downcast_ref::<std::io::Error>()
                    .is_some_and(|e| e.kind() == std::io::ErrorKind::PermissionDenied);
                tracing::info!(device = %p.display(), error = %e, "not usable");
            }
        }
    }
    if denied {
        bail!("No permission to use the infrared transmitter");
    }
    bail!("No infrared transmitter found")
}

enum Message {
    Down(Signal),
    Up,
}

/// A handle to the sending thread, which ends with it.
#[derive(Clone)]
pub struct Transmitter(Sender<Message>);

impl Transmitter {
    /// `failed` is called on the sending thread.
    pub fn start(failed: impl Fn(String) + Send + 'static) -> Transmitter {
        let (tx, rx) = channel();
        std::thread::Builder::new()
            .name("infrared".into())
            .spawn(move || run(&rx, &failed))
            .expect("a thread");
        Transmitter(tx)
    }

    /// The button goes down.
    pub fn down(&self, signal: &Signal) {
        let _ = self.0.send(Message::Down(signal.clone()));
    }

    /// The button comes up.
    pub fn up(&self) {
        let _ = self.0.send(Message::Up);
    }

    pub fn tap(&self, signal: &Signal) {
        self.down(signal);
        self.up();
    }
}

fn run(rx: &Receiver<Message>, failed: &dyn Fn(String)) {
    let mut toggle = false;
    while let Ok(message) = rx.recv() {
        let mut next = Some(message);
        // A press during a press goes straight on to the new one.
        while let Some(Message::Down(signal)) = next.take() {
            toggle = !toggle;
            next = press(&signal, toggle, rx).unwrap_or_else(|e| {
                tracing::warn!(error = %format!("{e:#}"), "not sent");
                failed(e.root_cause().to_string());
                None
            });
        }
    }
}

/// Sends one press and its repeats, until the button comes up. Gives back
/// a message that belongs to the next press.
fn press(signal: &Signal, toggle: bool, rx: &Receiver<Message>) -> anyhow::Result<Option<Message>> {
    let press = signal.press(toggle);
    let period = Duration::from_micros(press.period_us);
    let start = Instant::now();
    let mut device = Device::open(&find()?)?;
    device.send(&press.first)?;
    let mut wake = start + HOLD_AFTER;
    // The pause has ended the first signal for the device, so a hold
    // starts with the whole code again.
    let mut burst = &press.first;
    while start.elapsed() < HOLD_LIMIT {
        match rx.recv_timeout(wake.saturating_duration_since(Instant::now())) {
            Ok(Message::Up) | Err(RecvTimeoutError::Disconnected) => return Ok(None),
            Ok(down) => return Ok(Some(down)),
            Err(RecvTimeoutError::Timeout) => {}
        }
        let sent = Instant::now();
        device.send(burst)?;
        wake = sent + period.max(Duration::from_micros(burst.length_us()));
        burst = &press.repeat;
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::signal::Protocol;

    /// One test, as the environment is shared: a tap, a hold, and two
    /// presses at once.
    #[test]
    fn taps_and_holds() {
        let path = std::env::temp_dir().join(format!("omaremote-ir-{}", std::process::id()));
        let _ = std::fs::remove_file(&path);
        std::env::set_var("OMAREMOTE_DEVICE", &path);
        let nec = |command| Signal::Code {
            protocol: Protocol::Nec,
            address: 4,
            command,
        };
        let lines = || -> Vec<usize> {
            std::fs::read_to_string(&path)
                .unwrap_or_default()
                .lines()
                .map(|l| l.split(' ').count() - 2)
                .collect()
        };
        let t = Transmitter::start(|e| panic!("{e}"));
        t.tap(&nec(8));
        t.tap(&nec(9));
        std::thread::sleep(Duration::from_millis(600));
        assert_eq!(lines(), [67, 67], "two taps, no repeats");

        t.down(&nec(8));
        std::thread::sleep(Duration::from_millis(750));
        t.up();
        std::thread::sleep(Duration::from_millis(300));
        let held = lines()[2..].to_vec();
        assert_eq!(held[..3], [67, 67, 3], "a hold: again, then repeats");
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(lines().len(), 2 + held.len(), "stops when let go");
        std::fs::remove_file(&path).unwrap();
    }
}
