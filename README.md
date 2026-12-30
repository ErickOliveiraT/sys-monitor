# sys-monitor

A desktop widget for Linux, written in Rust, that shows CPU, memory and disk usage.

- **CPU:** total usage, history, per-core usage, average frequency and temperature
- **Memory:** usage, history and swap
- **Disk:** read and write rates of the physical disks, and how full each volume is, with a warning from 85%

The widget's interface is in Brazilian Portuguese.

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
scale = 1.25         # default: follows the system DPI
opacity = 0.92       # from 0.1 to 1.0
interval_ms = 1000   # time between readings
```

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
| `src/config.rs` | configuration and saved position |
