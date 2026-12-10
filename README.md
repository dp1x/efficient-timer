# Efficient Timer

A single-binary, zero-bloat native Rust desktop clock, alarm, timer, stopwatch and world clock
suite built with `eframe`/`egui` (glow renderer). Tactical 2000s-classic UI, decoupled timing
daemon, SNTP time synchronization, system tray support and a tiny memory footprint.

## Screenshots

![Main Window](assets/screenshot-main.png)

![Settings & NTP](assets/screenshot-settings.png)

## Features

- Persistent header clock with NTP-corrected time, date and sync badge
- Quick command bar: `25m`, `1h 30m 10s`, `14:30`, `dubai to tokyo`
- Multi-timer grid with per-timer sound, looping and pause/reset controls
- Recurring alarms with repeat days, snooze, DST-safe scheduling and sleep recovery
- Millisecond stopwatch with lap splits, delta-vs-fastest and CSV/clipboard export
- World clock table with 100+ city aliases and a -12h..+24h time scrubber
- Settings: display precision (`HH:MM`, `HH:MM:SS`, `HH:MM:SS.mmm`) and full SNTP suite
  (Off / Semi-Automatic / Automatic, Cloudflare + Netnod presets, custom server, manual sync)
- qBittorrent-style status bar: daemon health, NTP offset/RTT, next alarm, active timers, RAM
- Close-to-tray behavior with a timing daemon that never pauses
- Adaptive repaint discipline: zero idle spin, 1 Hz..60 Hz depending on what is displayed

## Architecture

- `src/timing/` - monotonic timer, alarm and stopwatch state machines
- `src/daemon/` - background timing & alert daemon thread, bounded channels, snapshots
- `src/ntp/` - RFC 4330 SNTP packet codec, UDP client and clock-offset manager
- `src/ui/` - tactical theme and tabbed interface
- `src/audio.rs` - pure-Rust synthesized chime and file playback worker
- `src/tray.rs` - tray-icon (Windows/macOS) and ksni (Linux) integration
- `src/parser.rs`, `src/cities.rs` - quick-command parser and city/timezone alias table

## Build

The project targets Windows ARM64 (primary), Windows x86_64 and Linux x86_64. All builds run in
GitHub Actions:

```
cargo build --release
```

## Releases

Alpha pre-releases only until v1.0 is declared: `v0.1.0-alpha.N`.

## License

MIT - see [LICENSE](LICENSE).
