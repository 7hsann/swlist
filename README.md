# swlist

Control-panel style Linux GUI (Rust + `eframe`) to list installed apps, inspect them, and uninstall or purge them.

## Features
- Lists **APT**, **Flatpak** and **`/opt`** apps.
- Filter by source and by **Main apps / Deps / All types**, search, sort by name or size, 25 apps per page.
- Shows version, size, updated date, publisher, description, permissions and dependencies.
- **Open Folder** button for the selected app.
- Finds matching leftover folders in `$HOME` (`.config`, `.local/share`, `.cache`) and copies a cleanup command.
- Builds **Remove** or **Purge** commands. You can **Copy**, **Run (pkexec)** or run in **Terminal**.
- Asks you to confirm before **Run (pkexec)**.
- **Update** button checks GitHub Releases for a newer version.

## Requirements
- Debian or Ubuntu based Linux (`apt`, `dpkg`)
- X11, or Wayland with XWayland
- `pkexec` for **Run (pkexec)**
- `flatpak` (optional, for Flatpak apps)

## Install (`.deb`)
Download the `.deb` from [Releases](https://github.com/7hsann/swlist/releases/latest), then run this in the download folder:

```bash
sudo apt install ./swlist_*_amd64.deb
```

## Build from source
You need a recent stable [Rust](https://rustup.rs).

```bash
git clone https://github.com/7hsann/swlist
cd swlist
cargo run --release
```

To build your own `.deb`:

```bash
cargo install cargo-deb
cargo deb
```

The package is saved in `target/debian/`.

## License
MIT, see [LICENSE](LICENSE).
