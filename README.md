# Glint

> [!WARNING]
> For now Glint only handles two specific devices: the Razer Huntsman Mini and
> the Razer DeathAdder V2. The OpenRazer daemon supports many more; they just
> have to be added one by one. If you want another device supported,
> [open an issue](https://github.com/moebiusmania/glint/issues/new) to request it.

Glint is a desktop app for configuring Razer keyboards and mice on Linux. It
is a client for the [OpenRazer](https://openrazer.github.io/) daemon: it shows
your devices and sets their lighting effects, colours and brightness, per-key
colours on keyboards with a key matrix, and DPI and polling rate on mice.
A switch in the device rail turns the daemon's lighting sync across devices
on or off.

Built with Rust, [Slint](https://slint.dev/) and [zbus](https://github.com/dbus2/zbus).

![Glint's Lighting tab for a Razer Huntsman Mini: the key layout, effect chips, colour swatches and brightness slider, with the Sync lighting switch in the device rail](docs/screenshot.png)

## Requirements

**To run:** the OpenRazer daemon, running as a user service on the session
bus:

```sh
systemctl --user enable --now openrazer-daemon
```

Glint shows a "daemon not running" card with a Retry button when it can't
reach it. A Wayland or X11 session with OpenGL is needed for the window.

**To build:**

- Rust stable, 1.88 or newer (edition 2024), with Cargo
- a C toolchain (`gcc` or `clang`) and `pkg-config`
- fontconfig (the development package on distributions that split it, e.g.
  `libfontconfig-dev` / `fontconfig-devel`), used by Slint's femtovg renderer
- [`just`](https://github.com/casey/just) for the recipes below (optional)

## Build, run and test

```sh
just run      # cargo run
just test     # unit tests; never touch hardware
just live     # live tests against the daemon (see below)
```

`just live` **changes your hardware**: it applies lighting effects, DPI and
polling rates to a Huntsman Mini and a DeathAdder V2, then restores brightness,
DPI, polling rate and the daemon's effect sync. Name the devices by serial in
the environment (list them with
`busctl --user call org.razer /org/razer razer.devices getDevices`):

```sh
GLINT_LIVE_KEYBOARD=<serial> GLINT_LIVE_MOUSE=<serial> just live
```

Lighting ends on static green (#44d62c), not on what you had before.

## Install

```sh
just install ~/.local        # or: just install   (defaults to /usr/local)
just uninstall ~/.local
```

Run these as your user, not with `sudo`: the build always runs as you, and
only the copy uses `sudo`, when the prefix isn't writable. Install puts
`bin/glint`, `share/applications/glint.desktop` and the scalable icon under the
prefix, and refreshes the icon cache when `gtk-update-icon-cache` is available.

## Where things are saved

Key editor paintings are saved per keyboard in
`~/.config/glint/<serial>.toml` (`$XDG_CONFIG_HOME/glint/` when set), and
pushed to the keyboard on your first edit in the Key editor or when you pick
Custom. A file that can't be read as a painting is moved aside to
`<serial>.toml.bak` (so nothing overwrites it) and the painting starts empty.

The **Sync lighting** switch is saved in `~/.config/glint/app-settings.toml`.
The daemon forgets the setting when it restarts, so Glint sets it again every
time it connects. Until you use the switch, Glint leaves the daemon's own
setting (`sync_effects_enabled` in its config) alone.

## Known limitations

- **Custom isn't detected after a restart.** The daemon doesn't remember that
  a per-key frame was set: it keeps reporting the last named effect, so after
  restarting Glint (or the daemon) the Lighting tab shows that effect instead
  of Custom. Pick Custom or open the Key editor to push your painting again.
- **Sync lighting is all or nothing.** With it on (OpenRazer's default), the
  daemon copies a whole effect, with its colour, and brightness changes from
  one device to the others: you can't share only the colour while each device
  keeps its own effect. Glint re-reads a device when you select it, so its
  cards show what the hardware has. The switch is the daemon's, so it also
  applies to other OpenRazer apps.

## Disclaimer

Glint is an independent project. It is not affiliated with, endorsed by or
sponsored by Razer Inc., and it doesn't use any official Razer assets. "Razer" and the
names of its products are trademarks of Razer Inc., used here only to say which
hardware Glint works with.

## License

Glint is free software, licensed under the GNU Affero General Public License,
version 3 or (at your option) any later version. See [LICENSE](LICENSE).
