`textamp` is a terminal music player for the music library on your Plex Media Server, built to stay small and fast!

It's a personal fork of [rexamp](https://github.com/defaultdino/rexamp) — the `upstream` git remote still points there. On top of rexamp, this fork adds:

- **Real album art** rendered through the terminal's own graphics protocol (Sixel, Kitty, iTerm2) instead of a halfblock approximation, falling back to a quality halfblock render where no protocol is available.
- **An audio spectrum visualizer** under the timeline (`v` to toggle) — mirrored bars driven by a live FFT off the output stream, with gravity-based fall, peak-hold markers, neighbor smoothing, and a frequency-based color gradient that flashes hot on loud hits.
- **Mood browsing and radio**: browse tracks by Plex's mood tags from the sidebar, or press `R` on an artist/track (or on nothing, to use what's playing) to start a shuffled mix of it and similar artists.
- **Vim-style navigation**: while a list has focus, type a count before `j`/`k`/`gg`/`G` (e.g. `20j`), with hybrid relative/absolute line numbers in the gutter. The sidebar itself is reached and moved through with `Tab`/`j`/`k`, not number-key shortcuts.
- **A Gruvbox dark theme** applied throughout — background, borders, selection, playing indicator, error/info colors — rather than a single accent color on the terminal's own defaults.

Screenshots are pending; the old ones predate all of the above.

## Installation

This fork isn't published anywhere; build it from source.

```sh
cargo install --path .                              # local playback only

# To install **with** castv2 functionality
cargo install --features cast --path .
```

## Usage

```sh
textamp                   # sign in on first run, then open the player
textamp login             # sign in again and pick a server and music library
textamp switch            # switch music libraries/sections
textamp logout            # forget the saved tokens
textamp --log-level debug # more detail in ~/.local/state/textamp/textamp.*.log
```

press `?` inside the player to see all keybindings

## Configuration

textamp reads its settings from `~/.config/textamp/config.toml` (or `$XDG_CONFIG_HOME/textamp/config.toml`). Every key is optional, and `config.example.toml` describes each one.

All textamp state can be found in `~/.local/state/textamp/state.json`.
