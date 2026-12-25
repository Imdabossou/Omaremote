# Contributing to Omaremote

Thanks for helping! A few things to know first.

- **Bugs:** say which phone, which device you were controlling, and which remote you chose (its brand and model are on the page where you name it).
- **Missing remotes:** the codes come from [Flipper-IRDB](https://github.com/Lucaslhm/Flipper-IRDB). Add yours there and everybody gets it; it reaches Omaremote with the next update of the code pack. Until then, import the `.ir` file.
- **Branches:** open pull requests against `development`. `main` only gets tested releases.
- **Checks:** `scripts/check.sh` must pass. See [BUILDING.md](BUILDING.md).
- **Buttons don't move:** a button a remote doesn't have stays in its place, switched off. Things used often stay near the bottom of the screen.
- **Codes must be free to share:** never add codes taken from another company's app or database.
- **Licence:** contributions are accepted under the project's licence (GPL-3.0-or-later). Third-party code must be GPL-compatible.
- **Security issues:** please report them privately, see [SECURITY.md](SECURITY.md).
