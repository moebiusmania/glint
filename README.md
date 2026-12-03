# Glint

Glint is a desktop app for configuring Razer keyboards and mice on Linux. It
is a client for the [OpenRazer](https://openrazer.github.io/) daemon: it shows
your devices and sets their lighting effects, colours and brightness, per-key
colours on keyboards with a key matrix, and DPI and polling rate on mice.

Built with Rust, [Slint](https://slint.dev/) and [zbus](https://github.com/dbus2/zbus).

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
polling rates to a Huntsman Mini and a DeathAdder V2 (their serials are set in
`tests/live_*.rs`), then restores brightness, DPI, polling rate and the daemon's effect sync.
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
pushed to the keyboard when you open the Key editor or pick Custom.

## Known limitations

- **Custom isn't detected after a restart.** The daemon doesn't remember that
  a per-key frame was set: it keeps reporting the last named effect, so after
  restarting Glint (or the daemon) the Lighting tab shows that effect instead
  of Custom. Pick Custom or open the Key editor to push your painting again.
- **The daemon's effect sync mirrors effects across devices.** With OpenRazer's
  `syncEffects` on (its default), an effect set on one device is copied to the
  others, so a change on the keyboard can change the mouse too. Glint re-reads
  a device when you select it, so its cards show what the hardware has.
