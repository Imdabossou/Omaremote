# Building Omaremote

## Requirements

- Rust (stable), GTK 4.14 or later, libadwaita 1.5 or later
- To use it: a phone whose infrared transmitter is a LIRC device (`/dev/lirc0`) that your user may write to

## On the phone or a PC

```sh
cargo build --release          # target/release/omaremote
cd pkgbuild && makepkg -si     # or build and install a pacman package (Arch Linux)
```

If the app says it may not use the transmitter, give your user access with a udev rule:

```
KERNEL=="lirc[0-9]*", SUBSYSTEM=="lirc", TAG+="uaccess"
```

Save it as `/etc/udev/rules.d/70-lirc.rules` and restart the phone.

## For an ARM phone, on a PC

Needs Docker, and qemu's aarch64 handler for the first step only.

```sh
bin/cross sysroot    # once
bin/cross package    # pkgbuild/omaremote-*-aarch64.pkg.tar.zst
```

## Tests

```sh
scripts/check.sh     # formatting, lint and tests
```

`scripts/shot-run.sh DIR "SCRIPT"` runs the app in a virtual display, with a text file as the transmitter, and follows a script of taps and screenshots (the steps are listed in `src/script.rs`).

`cargo run --release --example check-recordings -- FOLDER` compares the messages Omaremote makes with recordings of real remotes: the infrared test files of the [Flipper Zero firmware](https://github.com/flipperdevices/flipperzero-firmware).

## The code pack

`data/codes.pack` holds all remotes and is built into the program. To update it:

```sh
git clone --depth 1 https://github.com/Lucaslhm/Flipper-IRDB
cargo run --release --example make-pack -- Flipper-IRDB data/codes.pack
```

## How it is put together

| File | What it does |
| --- | --- |
| `src/signal.rs` | Turns a code into pulses: NEC, Samsung, RC5, RC6, Sony, Kaseikyo and others |
| `src/send.rs` | Sends them, repeating while a button is held |
| `src/flipper.rs` | Reads `.ir` files |
| `src/pack.rs` | Reads the code pack |
| `src/keys.rs` | Knows that "Vol+", "VOLUME_UP" and "vol up" are the same button |
| `src/find.rs` | Chooses which code to try next |
| `src/store.rs` | Your saved remotes (`~/.local/share/omaremote/remotes.json`) |
| `src/ui.rs` | The window |
