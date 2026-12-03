# Glint — design

Date: 2026-12-03
Status: reviewed, awaiting approval

## Intent

Glint is a Linux desktop app, written in Rust with Slint, that configures Razer
peripherals through the OpenRazer daemon. It covers most of what RazerGenie does
(lighting effects, brightness, a per-key editor, DPI, polling rate, device info),
but with a dark, custom-chromed look defined in the Glint UI design canvas:
https://claude.ai/artifact/KSfzpdNKLtfDVCEap16mgL (artboard "Glint — main window").

The canvas is a mockup. Its device names, the full-size keyboard, the wireless
mouse with battery/underglow/DPI stages, and the "Not connected" device are
illustrative only. The real UI is driven by what the daemon reports.

## Goals

1. Talk to the OpenRazer daemon (`org.razer` on the **session** bus) and list its
   devices in the left rail, with live add/remove when devices are plugged in or out.
2. Support the two devices currently connected, end to end:
   - **Razer Huntsman Mini** (`keyboard`, serial PM2502F89300202, VID:PID 1532:0257,
     5×15 matrix, keyboard layout reported as `it_IT`).
   - **Razer DeathAdder V2** (`mouse`, serial PM2003H14433498, VID:PID 1532:0084,
     logo + scroll-wheel lighting zones, DPI up to 20000, poll rate).
3. Build the UI from each device's capabilities (approach A below), so a
   device with the same kind of D-Bus interface needs no new screen code.
4. Match the canvas design: custom title bar with GLINT logo and min/max/close,
   device rail, header with device name and segmented tabs, keyboard or mouse
   preview, and the Effect / Colour / Brightness cards, the Performance tab, and
   the Device info tab.
5. Use the canvas's top-left logo as the window icon and the desktop/launcher icon.

## Non-goals (for now)

- The **fire effect**. It was discussed and deferred. It would need Glint to
  stream frames continuously; nothing in this design should prevent adding it later,
  but nothing is built for it.
- Running in the background, a tray icon, autostart, or reapplying settings at login.
- Macros, game mode, keyboard layout switching, firmware updates.
- Devices other than the two above. Unknown devices still appear in the rail and get
  whatever generic controls their capabilities allow, but they are not tested targets.
- DPI stages and battery: the DeathAdder V2 has neither; their cards are not built.
  (They're capabilities to add when a device that has them shows up.)
- Windows/macOS. "Mostly Linux": nothing should be gratuitously Linux-only beyond
  D-Bus, but no other platform is a target.

## Anti-goals

- A UI that shows controls a device doesn't support, or silently does nothing when
  a control is used. Every visible control must map to a real daemon call.
- Hard-coding per-device screens (rejected approach B).
- Freezing the UI while waiting on D-Bus.

## Constraints

- Rust (stable, toolchain present: cargo 1.98) + Slint 1.x (current release).
- Slint must run on the **winit** backend; custom chrome relies on winit's
  `drag_window()` / `drag_resize_window()`, which also work on Wayland.
- OpenRazer daemon v3.12.4 is the reference. All calls are on the session bus,
  service `org.razer`, objects `/org/razer` and `/org/razer/device/<serial>`.
- The project folder `/home/salvatore/Projects/glint` is empty and not a git repo.

## Approaches considered

- **A. Capability-driven (chosen).** Introspect each device object, derive a
  capability model, render UI from it. Keyboard drawing comes from a per-model layout
  file. Mirrors how RazerGenie/libopenrazer works; adding devices is mostly data.
- **B. Hand-built screen per device.** Fastest to first pixels, but every new device
  is new UI code and screens drift. Rejected.
- **C. Bundled device feature table.** Duplicates what the daemon already knows and
  goes stale as OpenRazer adds devices. Rejected.

The user picked A.

## Daemon facts this design relies on (verified on this machine)

Manager, `/org/razer`:
- `razer.devices.getDevices() -> as` (serials); signals `device_added`,
  `device_removed` on `razer.devices` for hotplug.
- `razer.daemon.version() -> s`.

Every device, `razer.device.misc`: `getDeviceName s`, `getDeviceType s`,
`getSerial s`, `getFirmware s`, `getDriverVersion s`, `getVidPid ai`,
`getMatrixDimensions ai` (rows, cols), `hasMatrix b`, `getKeyboardLayout s`
(keyboards).

Keyboard (Huntsman Mini):
- `razer.device.lighting.brightness`: `getBrightness d`, `setBrightness d` (0–100).
- `razer.device.lighting.chroma`: `getEffect s`, `getEffectColors ay`,
  `getEffectSpeed i`, `getWaveDir i`, `setStatic yyy`, `setBreathSingle yyy`,
  `setBreathDual yyyyyy`, `setBreathRandom`, `setSpectrum`, `setWave i`
  (1 / 2 = direction), `setReactive yyyy` (r,g,b,speed 1–4), `setStarlightSingle
  yyyy` (r,g,b,speed), `setStarlightDual yyyyyyy`, `setStarlightRandom y`,
  `setNone`, `setKeyRow ay`, `setCustom`.
- `razer.device.lighting.custom`: `setRipple yyyd`, `setRippleRandomColour d`.
- Per-key colours: `setKeyRow` takes `[row, start_col, end_col, r,g,b, r,g,b, …]`
  for one row; after sending rows, `setCustom` shows the frame.

Mouse (DeathAdder V2):
- Logo zone `razer.device.lighting.logo`: `getLogoEffect`, `getLogoEffectColors`,
  `getLogoBrightness`/`setLogoBrightness d`, `setLogoStatic yyy`,
  `setLogoBreathSingle/Dual/Random`, `setLogoSpectrum`, `setLogoReactive yyyy`,
  `setLogoNone`.
- Scroll zone `razer.device.lighting.scroll`: the same set with `Scroll`.
- `razer.device.dpi`: `getDPI ai` (x, y), `setDPI qq`, `maxDPI i`.
- `razer.device.misc`: `getPollRate i`, `setPollRate q` (125 / 500 / 1000).

## Design

### Architecture

Three layers, one binary crate:

1. **`daemon`**: a thin `zbus` client. Async, run on Slint's event loop
   (`slint::spawn_local`) with zbus's default async-io executor, so there's no
   tokio. It owns the connection, the device list, hotplug signal subscription and
   typed wrappers for the calls above.
2. **`model`**: pure Rust, no Slint, no D-Bus. Turns a device's introspection data
   into a `Device` description:
   - identity: name, type, serial, firmware, driver, VID:PID, keyboard layout;
   - `zones: Vec<Zone>`: each zone (e.g. `Main`, `Logo`, `Scroll`) lists the effects
     it supports (Static, Breathing, Spectrum, Wave, Reactive, Starlight, Ripple, Off),
     whether it has its own brightness, and the D-Bus interface/method prefix it uses
     (the keyboard's `Main` zone also lists Custom when it has a matrix);
   - `matrix: Option<(rows, cols)>` when `hasMatrix` and `setKeyRow`+`setCustom` exist;
   - `dpi: Option<max>`, `poll_rate: bool`.
   Capabilities are detected from which methods the object's introspection
   lists, not from the device name. This layer is what unit tests cover.
3. **`ui`**: Slint components + glue that turns a `Device` into Slint models and turns
   UI callbacks into `daemon` calls.

State flow: on selection, read current state from the daemon (effect, colours,
brightness, DPI, poll rate) so the UI reflects reality. A control change calls the
daemon immediately, and the UI updates optimistically. If the call fails, the UI
reverts and shows a short inline error in the card.

### Window and custom chrome

- Frameless Slint window (`no-frame: true`), minimum size about 960×640,
  default 1440×900.
- Title bar (44 px) as designed: logo, "GLINT" wordmark, drag area, minimise /
  maximise-restore / close buttons (close turns red on hover).
- Dragging the title bar calls winit `drag_window()`; double-click toggles maximise.
- Invisible ~6 px resize handles on edges/corners call `drag_resize_window(dir)`.
- 1 px border `#222225`. Rounded 10 px corners need a transparent window. Use them
  when that works on the compositor, otherwise draw square corners. Corners are
  always square when maximised.

### Layout (from the canvas)

- **Device rail** (260–300 px): "Devices" label, one button per daemon device (icon by
  type, name, short meta such as "Keyboard, USB" or "Mouse, 1000 Hz", accent dot when
  selected), and at the bottom a daemon status card: "OpenRazer daemon running ·
  v3.12.4 · N devices found", or a "daemon not running" state with a retry button.
- **Header**: device type line + large uppercase name (Chakra Petch), segmented tabs.
- **Tabs by capability**:
  - `Lighting`: always, if the device has any zone.
  - `Key editor`: only if `matrix` is present.
  - `Performance`: only if `dpi` or `poll_rate` is present.
  - `Device`: always.
- **Keyboard stage** (Lighting and Key editor tabs, keyboards): keycaps drawn from the
  layout file, animated preview of the current effect (static glow, breathing,
  spectrum cycle, wave sweep in the chosen direction, starlight twinkle, reactive glow
  on hover, ripple), dimmed by brightness. The keycap style, glow and boot sweep follow
  the canvas.
- **Mouse stage** (Lighting tab, mice): a generic mouse outline showing only the zones
  the device has (here: logo and scroll wheel; no underglow). Next to it, one toggle
  chip per zone selects which zones the effect/colour/brightness apply to. Unselected
  zones keep their current setting.
- **Effect card**: chips for the effects supported by the selected zone(s) (when
  several zones are selected, the effects they all support). Wave shows a direction
  toggle. Breathing and Starlight show a "Single / Random" sub-choice. Reactive and
  Starlight show a speed choice (Short / Medium / Long → 1 / 2 / 3; Starlight
  random uses the same).
- **Colour card**: accent + 5 preset swatches + custom colour picker, as designed.
  Hidden with an explanatory line when the effect has no colour (Spectrum, Wave,
  Random variants, Off). In Key editor it's the "Brush colour".
- **Brightness card**: the segmented tick slider from the canvas, 0–100%. On the
  keyboard it sets the global brightness. On the mouse it sets the brightness of the
  selected zones.
- **Key editor**: clicking a key paints it with the brush colour; clicking a key that
  already has that colour clears it. Buttons: "Fill all" and "Clear".
  Sync with the hardware (decided by the user):
  - Opening the Key editor tab changes nothing on the keyboard: the running effect
    stays. The first edit (click, Fill all, Clear) pushes the **whole** painting:
    every row via `setKeyRow`, then one `setCustom`. Screen and keys then match.
  - After that, each click sends only the affected row, then `setCustom`.
  - The Lighting tab has a **Custom** chip (keyboards with a matrix only). It is
    selected whenever `getEffect` reports a custom frame, and clicking it pushes the
    saved painting the same way as the editor's first edit. With no saved painting it
    pushes an all-off frame.
  - "Never reapplies on its own" means: nothing at login or in the background.
    Pushing the painting when the user edits in the editor or clicks Custom is
    expected.
- **Performance tab**: large DPI readout + tick slider (100 → `maxDPI`, step 50,
  X and Y kept equal); the DPI value is sent when the slider is released, not
  on every drag step. Polling-rate segmented control 125 / 500 / 1000 Hz.
  No stages card, no battery card.
- **Device tab**: Type, Serial number, Firmware, VID:PID, Keyboard layout (keyboards),
  Driver (OpenRazer daemon version).

### Keyboard layout data

- One data file per keyboard model under `layouts/` (format is the builder's choice; JSON
  or TOML), embedded in the binary. It lists rows of keys with width (in key units),
  matrix position `(row, col)` (or none for gaps), and a label key.
- Labels come from the locale the daemon reports (`getKeyboardLayout`). Ship
  `huntsman_mini` geometry (60% ISO, matching `it_IT`) with `it_IT` labels and
  `en_US` labels as fallback.
- The model is matched by VID:PID. A keyboard with a matrix but no layout file gets a
  plain grid of `rows × cols` equal keys labelled by position. This keeps unknown
  keyboards usable in the editor.
- The exact matrix index of each key on the Huntsman Mini must be checked against
  the real device, e.g. by lighting single cells and seeing which key lights up.
  OpenRazer's / RazerGenie's published layout data is a good starting point.

### Persistence

- Per-key editor colours are saved per device serial to
  `$XDG_CONFIG_HOME/glint/<serial>.toml` (or similar), so reopening the editor shows
  the last painting. The daemon does not keep custom frames. Glint never reapplies
  them on its own (no background behaviour).
- No other settings are stored. The daemon is the source of truth for everything else.

### Visual system (from the canvas)

- Background `#0b0b0c`, chrome `#070708`, rail `#0e0e10`, cards `#141416` with
  `#232326` borders, text `#f2f2f3`, muted `#9a9aa0`, accent `#44d62c`.
- Fonts: Chakra Petch (headings, numerals) and Hanken Grotesk (body), both OFL,
  bundled as TTFs in the binary, not fetched.
- Text contrast ≥ 4.5:1, focus ring 2 px accent, keyboard-navigable controls,
  accessible names on icon-only buttons (Slint `accessible-label`).

### Icon and desktop integration

- `assets/glint.svg`: the canvas logo (two green parallelograms `#44d62c` + a
  smaller off-white one `#f2f2f3`, viewBox 0 0 22 18), padded onto a square canvas
  for icon use. Also used as the Slint window icon.
- `data/glint.desktop` (Name=Glint, Exec=glint, Icon=glint, Categories=Settings;
  HardwareSettings;) and the SVG installed to
  `~/.local/share/icons/hicolor/scalable/apps/glint.svg` (or the `/usr` prefix).
- A `justfile` with `run`, `test`, `install` (binary + desktop file + icon) recipes.

### Error handling

- Daemon not running / disappears: rail shows the not-running state, main area
  shows an empty state with the same message; watch for `org.razer` reappearing
  (NameOwnerChanged) and reload.
- Device removed while selected: select the next device, or show the empty state.
- A D-Bus call fails: revert the control, inline message in the card.

### Testing

- Unit tests (model): capability detection from saved introspection XML of both
  devices (fixtures captured from this machine); `setKeyRow` payload encoding;
  layout file parsing and matrix-position validation.
- Manual acceptance against the live daemon, for each device: every visible control
  changes the hardware; reopening Glint reflects the hardware's current state;
  unplug/replug updates the rail; stopping the daemon shows the not-running state.

## Decided by the user

- Rust + Slint, client of the OpenRazer daemon, replicate most of RazerGenie.
- Follow the canvas design, including custom chrome.
- Capability-driven architecture (A).
- Support only the currently connected devices for now; more later.
- Fire effect deferred.
- Key editor sync: full painting pushed on the editor's first edit or clicking the
  Lighting tab's Custom chip; single rows after that. Opening the editor alone
  leaves the running effect alone.
- Canvas top-left logo as the desktop icon.

## Calls made by Claude (please check)

- `zbus` on Slint's event loop, no tokio.
- Breathing/Starlight offer Single and Random. Dual (two-colour) variants are left out
  to keep the single colour card.
- Speed choice for Reactive and Starlight, which the canvas doesn't show.
- Mouse zone chips choose which zones a change applies to.
- DPI sent on release, X = Y.
- Per-key paint saved locally, never auto-reapplied.
- `it_IT` + `en_US` labels for the Huntsman Mini.
- Rounded corners when the compositor allows, square otherwise.
- Speed choice Short / Medium / Long maps to 1 / 2 / 3 for both Reactive (1–4)
  and Starlight.
- Ripple uses a fixed refresh rate of 0.05 s.
- Mouse zones with different current effects: the Effect and Colour cards show
  the state of the first selected zone. Applying a change sets all selected zones.
- Effects set by another tool that Glint doesn't offer (e.g. dual variants) show
  their family chip selected (Breathing, Starlight). The Colour card shows the
  first colour.
- When transparency isn't available, the window falls back to square corners and
  an opaque background with no other change.

## Left to the builder

- Module/file layout, layout-file format, crate versions, Slint renderer
  (femtovg or skia).
- How preview animations are implemented in Slint.
- Exact empty-state and error copy, consistent with the canvas tone.
