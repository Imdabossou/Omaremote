# Notes for coding agents

Universal infrared remote app for Linux phones. Rust, GTK 4, libadwaita. Read [BUILDING.md](BUILDING.md) for commands and the source layout.

- Run `scripts/check.sh` before every commit. Work on `development`; `main` only gets tested releases.
- Everything except `src/main.rs`, `src/ui.rs` and `src/script.rs` is a library without GTK. Keep it so: it can be tested without a display.
- Test the window with `scripts/shot-run.sh` and look at the pictures, light and dark (`SCHEME=dark`).
- `OMAREMOTE_DEVICE=FILE` writes every burst to FILE as text (carrier, duty cycle, then the times in µs) instead of sending it.
- The kernel takes at most 1024 times per burst, always an odd number, and at most one second.
- RC5 and RC6 flip a toggle bit with every new press. Without it a device ignores the second press of the same button.
- Never add codes from proprietary apps or databases.
- Buttons keep their places on every remote; use libadwaita's named colours only, so the Omarchy theme applies.
