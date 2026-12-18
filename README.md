# swlist

Control-panel style Linux GUI (Rust + `eframe`) to list installed apps, inspect dependencies, and uninstall or purge packages.

## Features
- Lists user-installed **APT**, **Flatpak**, and **`/opt`** apps with **Main Apps / Deps / All** filtering, search, pagination (25/page), and Name/Size sorting.
- Shows lazy package dependencies and exact `$HOME` leftover folders (`.config`, `.local/share`, `.cache`) guarded with `fs::canonicalize`.
- Generates **Remove** or **Purge (`--auto-remove`)** CLI commands with **Copy**, **Run (pkexec)** (single-flight lock), and **Run in Terminal**.
- Checks GitHub Releases for newer versions.

## Install (`.deb`)
Download the `.deb` from [Releases](https://github.com/<your-github-username>/swlist/releases/latest) and run:

```bash
sudo apt install ./swlist_0.1.0-1_amd64.deb

