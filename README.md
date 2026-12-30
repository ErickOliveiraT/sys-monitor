# sys-monitor

A desktop widget for Linux, written in Rust, that shows CPU, memory and disk usage.

<p align="center">
  <img src="docs/screenshot.png" alt="sys-monitor widget showing CPU, memory and disk usage">
</p>

- **CPU:** total usage, history, per-core usage, average frequency and temperature
- **Memory:** usage, history and swap
- **Disk:** read and write rates of the physical disks, and how full each volume is, with a warning from 85%

The interface is available in English (default) and Brazilian Portuguese; see [Configure](#configure).

## Run

```sh
cargo run --release
```

All you need is Rust 1.88 or newer. There is no dependency on GTK or any `-dev` packages.

## Install

```sh
./install.sh              # copies to ~/.local/bin and starts the widget at login
./install.sh --uninstall
```

## Use

- Drag with the left button to move the widget; its position is saved.
- Hover over the charts and cores to see their values.
- The close button appears in the top right corner on hover.
- `sys-monitor --reset-position` moves the widget back to its default corner.
- `sys-monitor --png file.png` saves an image of the widget.

## Configure

Optional file `~/.config/sys-monitor/config`, read at startup:

```ini
language = en        # en (default) or pt
scale = 1.25         # default: follows the system DPI
opacity = 0.92       # background only, from 0.1 to 1.0
interval_ms = 1000   # time between readings
```

For example, to switch the widget, `--help` and messages to Portuguese:

```sh
mkdir -p ~/.config/sys-monitor
echo "language = pt" >> ~/.config/sys-monitor/config
```

Restart the widget to apply changes.

## Compatibility

The widget uses an X11 window of type `DESKTOP`, which stays below other windows and shows on every workspace. Wayland sessions need Xwayland. Compositors that don't follow X11 window hints, such as tiling ones, may need a rule of their own.

## Code

| File | Purpose |
|---|---|
| `src/main.rs` | command line and event loop |
| `src/metrics.rs` | reads `/proc` and `/sys` |
| `src/render.rs` | draws the widget |
| `src/text.rs` | fonts and text |
| `src/window.rs` | X11 window |
| `src/i18n.rs` | languages and number formatting |
| `src/config.rs` | configuration and saved position |
