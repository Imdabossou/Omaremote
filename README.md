# <img src="data/io.github.imdabossou.Omaremote.svg" width="36" align="top" alt=""> Omaremote

**A universal remote control for Linux phones with an infrared transmitter.**

Point your phone at the TV and press a button. No account, no ads and no internet connection.

<p>
  <img src="docs/remote-dark.png" width="180" alt="A TV remote, dark">
  <img src="docs/remote-light.png" width="180" alt="The same remote, light">
  <img src="docs/find.png" width="180" alt="Trying codes until the device reacts">
  <img src="docs/lights.png" width="180" alt="A remote for LED lights">
</p>

## Features

- **Over 2,000 remotes built in**: TVs, soundbars, projectors, fans, LED lights and more
- **Finds yours for you**: pick the brand, send a code, say whether the device reacted
- **Made for one hand**: volume, channels and power sit at the bottom, in the same place on every remote
- **Feels like a remote**: hold a button to keep turning the volume up, with a short buzz for every press
- **Bring your own**: import recorded remotes (Flipper Zero `.ir` files)
- **Fits in**: follows your Omarchy theme, light or dark

Air conditioners only have the buttons somebody recorded for now, such as "cool 23"; setting any temperature comes later.

## Download

Omaremote is early software and has no release yet. It is made for [Omamobile](https://github.com/omamobile/omamobile), and works on any Linux phone with GTK 4 whose infrared transmitter shows up as `/dev/lirc0`. [BUILDING.md](BUILDING.md) explains how to build and install the package.

## Licence

Free and open source under the [GNU GPL v3 or later](LICENSE). The codes come from [Flipper-IRDB](https://github.com/Lucaslhm/Flipper-IRDB), see [NOTICE](NOTICE).
