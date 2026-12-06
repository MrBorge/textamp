`textamp` is a terminal music player for the music library on your Plex Media Server, built to stay small and fast!

It's a personal fork of [rexamp](https://github.com/defaultdino/rexamp) — the `upstream` git remote still points there.

<img src="./images/one.png" alt="image of player maximized"/>
<img src="./images/two.png" alt="image of player minimized"/>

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
