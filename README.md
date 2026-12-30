# corvi-browser-setup

A small [COSMIC](https://system76.com/cosmic) app (libcosmic) for
[corvi](https://github.com/STiAT/corvi). corvi ships without a web browser; on
a user's first login this app lets them pick one or more browsers and installs
them from Flathub.

- Browsers are installed as **user Flatpaks** (`flatpak install --user`), so no
  password is needed.
- The first browser picked becomes the **default browser**, and all picked
  browsers are **pinned to the dock**.
- Browsers already installed **for the user** are shown as such and can't be
  picked again. System-wide Flatpaks are never used or counted; every
  `flatpak` call the app makes uses `--user`.
- After a successful install, or after *Skip*, it doesn't start again for that
  user (marker: `~/.config/corvi/browser-setup-done`). Started with
  `--autostart`, it exits right away once that marker exists.

## Browsers

Firefox, LibreWolf, Zen Browser, Chromium, Brave, Vivaldi and Google Chrome,
all from Flathub. The list is in [`src/browsers.rs`](src/browsers.rs).

Icons are looked up in `/usr/share/corvi-browser-setup/icons/<app-id>.png`
first (corvi puts Flathub's icons there when building its image), then in
Flathub's AppStream catalog, which the app refreshes for the user if an icon is
missing. Without either, a generic icon is shown.

## Building

Needs Rust ≥ 1.93 and the `libxkbcommon` and `wayland` development packages.

```bash
cargo test
cargo build --release
```

corvi builds this repository as part of its image (see corvi's `Containerfile`).
