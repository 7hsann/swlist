use std::collections::HashSet;
use std::fs;
use std::process::Command;

use crate::models::{AppEntry, AppSource, UninstallMode};

fn run_cmd(bin: &str, args: &[&str]) -> Option<String> {
    let out = Command::new(bin).args(args).output().ok()?;
    if !out.status.success() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn format_kb(raw: &str) -> String {
    let Ok(kb) = raw.trim().parse::<u64>() else {
        return "-".into();
    };
    if kb >= 1024 {
        format!("{:.1} MB", kb as f64 / 1024.0)
    } else {
        format!("{kb} KB")
    }
}

pub fn parse_size_kb(s: &str) -> u64 {
    let t = s.trim().to_uppercase();
    let split = t
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(t.len());
    let Ok(val) = t[..split].parse::<f64>() else {
        return 0;
    };
    let mult = match t[split..].trim() {
        "G" | "GB" | "GIB" => 1024.0 * 1024.0,
        "M" | "MB" | "MIB" => 1024.0,
        "K" | "KB" | "KIB" => 1.0,
        "B" => 1.0 / 1024.0,
        _ => 0.0,
    };
    (val * mult) as u64
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

fn load_desktop_ids() -> HashSet<String> {
    let mut ids = HashSet::new();
    let mut dirs = vec!["/usr/share/applications".to_string()];
    if let Ok(home) = std::env::var("HOME") {
        dirs.push(format!("{home}/.local/share/applications"));
    }
    for dir in dirs {
        let Ok(entries) = fs::read_dir(dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some("desktop") {
                continue;
            }
            let Ok(text) = fs::read_to_string(&path) else {
                continue;
            };
            if text.lines().any(|l| l.trim() == "NoDisplay=true") {
                continue;
            }
            if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                ids.insert(stem.to_lowercase());
            }
            if let Some(exec) = text.lines().find_map(|l| l.strip_prefix("Exec="))
                && let Some(bin) = exec.split_whitespace().next()
                && let Some(name) = bin.rsplit('/').next()
            {
                ids.insert(name.to_lowercase());
            }
        }
    }
    ids
}

pub fn load_apt() -> Vec<AppEntry> {
    let Some(manual_out) = run_cmd("apt-mark", &["showmanual"]) else {
        return Vec::new();
    };
    let desktop_ids = load_desktop_ids();
    let manual: HashSet<&str> = manual_out.lines().map(str::trim).collect();
    let Some(query_out) = run_cmd(
        "dpkg-query",
        &[
            "-W",
            "-f=${Package}\t${Version}\t${Installed-Size}\t${binary:Summary}\n",
        ],
    ) else {
        return Vec::new();
    };
    query_out
        .lines()
        .filter_map(|line| {
            let mut cols = line.splitn(4, '\t');
            let pkg = cols.next()?.trim();
            if !manual.contains(pkg) {
                return None;
            }
            Some(AppEntry {
                name: pkg.into(),
                id: pkg.into(),
                source: AppSource::Apt,
                version: cols.next().unwrap_or("-").into(),
                size: format_kb(cols.next().unwrap_or("")),
                desc: cols.next().unwrap_or("").into(),
                is_main: desktop_ids.contains(&pkg.to_lowercase()), // shortcut: matches .desktop stem or Exec basename, not dpkg -S
                deps: Vec::new(),
                selected: false,
                modified: 0,
                date_text: String::new(),
            })
        })
        .collect()
}

pub fn load_flatpak() -> Vec<AppEntry> {
    let Some(out) = run_cmd(
        "flatpak",
        &[
            "list",
            "--app",
            "--columns=name,application,version,size,description",
        ],
    ) else {
        return Vec::new();
    };
    out.lines()
        .filter_map(|line| {
            let mut cols = line.splitn(5, '\t');
            let name = cols.next()?.trim();
            let id = cols.next()?.trim();
            Some(AppEntry {
                name: name.into(),
                id: id.into(),
                source: AppSource::Flatpak,
                version: cols.next().unwrap_or("-").trim().into(),
                size: cols.next().unwrap_or("-").trim().into(),
                desc: cols.next().unwrap_or("").trim().into(),
                is_main: true,
                deps: Vec::new(),
                selected: false,
                modified: 0,
                date_text: String::new(),
            })
        })
        .collect()
}

fn is_apt_owned(path: &str) -> bool {
    Command::new("dpkg-query")
        .args(["-S", path])
        .output()
        .is_ok_and(|o| o.status.success())
}

pub fn load_opt() -> Vec<AppEntry> {
    let Ok(entries) = fs::read_dir("/opt") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|e| {
            let path = e.path();
            if !path.is_dir() {
                return None;
            }
            let name = e.file_name().to_string_lossy().into_owned();
            let id = path.to_string_lossy().into_owned();
            if is_apt_owned(&id) {
                return None;
            }
            let size = run_cmd("du", &["-sh", &id])
                .and_then(|out| out.split_whitespace().next().map(str::to_owned))
                .unwrap_or_else(|| "-".into());
            Some(AppEntry {
                name,
                id,
                source: AppSource::Opt,
                version: "-".into(),
                size,
                desc: "Third-party bundle in /opt".into(),
                is_main: true,
                deps: Vec::new(),
                selected: false,
                modified: 0,
                date_text: String::new(),
            })
        })
        .collect()
}

pub fn fetch_deps(app: &AppEntry) -> Vec<String> {
    match app.source {
        AppSource::Apt => run_cmd("apt-cache", &["depends", &app.id])
            .unwrap_or_default()
            .lines()
            .filter_map(|l| {
                let t = l.trim();
                t.strip_prefix("Depends: ")
                    .or_else(|| t.strip_prefix("PreDepends: "))
                    .map(str::to_owned)
            })
            .collect(),
        AppSource::Flatpak => run_cmd("flatpak", &["info", "--show-runtime", &app.id])
            .unwrap_or_default()
            .lines()
            .map(|l| format!("runtime: {}", l.trim()))
            .collect(),
        AppSource::Opt => Vec::new(),
    }
}

pub fn find_leftovers(app: &AppEntry) -> Vec<String> {
    let Ok(home) = std::env::var("HOME") else {
        return Vec::new();
    };
    let name_l = app.name.to_lowercase();
    let id_l = app.id.to_lowercase();
    let mut found = Vec::new();
    for base in [".config", ".local/share", ".cache"] {
        let dir = format!("{home}/{base}");
        let Ok(canon_base) = fs::canonicalize(&dir) else {
            continue;
        };
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let fname = entry.file_name().to_string_lossy().into_owned();
            let fl = fname.to_lowercase();
            if fl == name_l || fl == id_l {
                let Ok(real) = fs::canonicalize(entry.path()) else {
                    continue;
                };
                if real.starts_with(&canon_base) {
                    found.push(real.to_string_lossy().into_owned());
                }
            }
        }
    }
    found.sort();
    found
}

fn app_folder(app: &AppEntry) -> Option<String> {
    match app.source {
        AppSource::Opt => Some(app.id.clone()),
        AppSource::Flatpak => run_cmd("flatpak", &["info", "--show-location", &app.id])
            .map(|s| s.trim().to_owned()),
        AppSource::Apt => {
            let out = run_cmd("dpkg", &["-L", &app.id])?;
            let parent = |p: &str| p.rsplit_once('/').map(|(dir, _)| dir.to_owned());
            let suffix = format!("/{}", app.id);
            let is_dir = |p: &str| std::path::Path::new(p).is_dir();
            // app's own folder first, then where its program lives
            out.lines()
                .find(|p| p.starts_with("/opt/") && !is_dir(p))
                .and_then(parent)
                .or_else(|| {
                    out.lines()
                        .find(|p| p.ends_with(&suffix) && is_dir(p))
                        .map(str::to_owned)
                })
                .or_else(|| {
                    out.lines()
                        .find(|p| p.starts_with("/usr/bin/"))
                        .and_then(parent)
                })
        }
    }
}

pub fn open_folder(app: &AppEntry) -> Result<(), String> {
    let dir = app_folder(app).ok_or("No folder found for this app")?;
    Command::new("xdg-open")
        .arg(&dir)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Could not open {dir}: {e}"))
}

fn date_path(app: &AppEntry) -> Option<String> {
    match app.source {
        AppSource::Apt => {
            let file = format!("/var/lib/dpkg/info/{}.list", app.id);
            if std::path::Path::new(&file).exists() {
                Some(file)
            } else {
                // multi-arch packages are saved as name:arch.list
                run_cmd("dpkg", &["--print-architecture"])
                    .map(|a| format!("/var/lib/dpkg/info/{}:{}.list", app.id, a.trim()))
            }
        }
        _ => app_folder(app),
    }
}

pub fn modified_secs(app: &AppEntry) -> u64 {
    date_path(app)
        .and_then(|p| {
            let time = fs::metadata(p).ok()?.modified().ok()?;
            time.duration_since(std::time::UNIX_EPOCH).ok()
        })
        .map_or(0, |d| d.as_secs())
}

pub fn date_text(secs: u64) -> String {
    if secs == 0 {
        return "-".into();
    }
    run_cmd("date", &["-d", &format!("@{secs}"), "+%d/%m/%y"])
        .map_or_else(|| "-".into(), |s| s.trim().to_owned())
}

pub fn install_date(app: &AppEntry) -> String {
    date_path(app)
        .and_then(|p| run_cmd("date", &["-r", &p, "+%d %b %Y %H:%M"]))
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "-".into())
}

pub fn publisher(app: &AppEntry) -> String {
    let out = match app.source {
        AppSource::Apt => run_cmd("dpkg-query", &["-W", "-f=${Maintainer}", &app.id]),
        AppSource::Flatpak => run_cmd("flatpak", &["info", "--show-origin", &app.id]),
        AppSource::Opt => None,
    };
    // drop the <email> part
    out.and_then(|s| s.split('<').next().map(|n| n.trim().to_owned()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "-".into())
}

pub fn permissions(app: &AppEntry) -> Vec<String> {
    if app.source != AppSource::Flatpak {
        return vec!["No sandbox: same access as your user".into()];
    }
    let Some(out) = run_cmd("flatpak", &["info", "--show-permissions", &app.id]) else {
        return vec!["Could not read permissions".into()];
    };
    // keep "key=value" lines, skip [section] headers
    out.lines()
        .filter(|l| l.contains('='))
        .map(|l| l.trim_end_matches(';').replace(';', ", ").replacen('=', ": ", 1))
        .collect()
}

pub fn build_leftover_cmd(paths: &[String]) -> String {
    let Ok(home) = std::env::var("HOME") else {
        return String::new();
    };
    build_leftover_cmd_with_home(paths, &home)
}

fn build_leftover_cmd_with_home(paths: &[String], home: &str) -> String {
    let prefixes = [
        format!("{home}/.config/"),
        format!("{home}/.local/share/"),
        format!("{home}/.cache/"),
    ];
    let quoted: Vec<String> = paths
        .iter()
        .filter(|p| !p.contains("..") && prefixes.iter().any(|pre| p.starts_with(pre)))
        .map(|p| shell_quote(p))
        .collect();
    if quoted.is_empty() {
        String::new()
    } else {
        format!("rm -rf {}", quoted.join(" "))
    }
}

fn partition_selected(selected: &[&AppEntry]) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut apt = Vec::new();
    let mut flatpak = Vec::new();
    let mut opt = Vec::new();
    for app in selected {
        match app.source {
            AppSource::Apt => apt.push(shell_quote(&app.id)),
            AppSource::Flatpak => flatpak.push(shell_quote(&app.id)),
            AppSource::Opt if app.id.starts_with("/opt/") && !app.id.contains("..") => {
                opt.push(shell_quote(&app.id));
            }
            AppSource::Opt => {}
        }
    }
    (apt, flatpak, opt)
}

fn apt_cmd(apt: &[String], mode: UninstallMode, yes: bool) -> Option<String> {
    if apt.is_empty() {
        return None;
    }
    let y = if yes { " -y" } else { "" };
    let joined = apt.join(" ");
    Some(match mode {
        UninstallMode::Remove => format!("apt remove{y} {joined}"),
        UninstallMode::Purge => format!("apt purge --auto-remove{y} {joined}"),
    })
}

fn flatpak_cmd(flatpak: &[String], mode: UninstallMode) -> Option<String> {
    if flatpak.is_empty() {
        return None;
    }
    let joined = flatpak.join(" ");
    Some(match mode {
        UninstallMode::Remove => format!("flatpak uninstall -y {joined}"),
        UninstallMode::Purge => format!("flatpak uninstall -y --delete-data {joined}"),
    })
}

pub fn build_uninstall_cmd(selected: &[&AppEntry], mode: UninstallMode) -> String {
    let (apt, flatpak, opt) = partition_selected(selected);
    let mut parts = Vec::new();
    if let Some(cmd) = apt_cmd(&apt, mode, false) {
        parts.push(format!("sudo {cmd}"));
    }
    if let Some(cmd) = flatpak_cmd(&flatpak, mode) {
        parts.push(cmd);
    }
    if !opt.is_empty() && mode == UninstallMode::Purge {
        parts.push(format!("sudo rm -rf {}", opt.join(" ")));
    }
    parts.join(" && ")
}

// Returns (user_cmd, root_cmd). Flatpak stays unprivileged so --user and --delete-data hit real $HOME.
pub fn build_uninstall_parts(selected: &[&AppEntry], mode: UninstallMode) -> (String, String) {
    let (apt, flatpak, opt) = partition_selected(selected);
    let user_cmd = flatpak_cmd(&flatpak, mode).unwrap_or_default();
    let mut root_parts = Vec::new();
    if let Some(cmd) = apt_cmd(&apt, mode, true) {
        root_parts.push(cmd);
    }
    if !opt.is_empty() && mode == UninstallMode::Purge {
        root_parts.push(format!("rm -rf {}", opt.join(" ")));
    }
    (user_cmd, root_parts.join(" && "))
}

pub fn preview_apt(selected: &[&AppEntry], mode: UninstallMode) -> Option<String> {
    let raw_ids: Vec<&str> = selected
        .iter()
        .filter(|a| a.source == AppSource::Apt)
        .map(|a| a.id.as_str())
        .collect();
    if raw_ids.is_empty() {
        return None;
    }
    let mut args = vec!["-s"];
    match mode {
        UninstallMode::Remove => args.push("remove"),
        UninstallMode::Purge => {
            args.push("purge");
            args.push("--auto-remove");
        }
    }
    args.extend(raw_ids);
    let out = Command::new("apt-get")
    .env("LC_ALL", "C")
    .args(&args)
    .output()
    .ok()?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    let err = String::from_utf8_lossy(&out.stderr);
    if !err.is_empty() {
        text.push_str(&err);
    }
    Some(text)
}

/// Package names that `apt -s` says will be removed.
pub fn apt_removals(preview: &str) -> Vec<String> {
    preview
        .lines()
        .filter_map(|l| l.strip_prefix("Remv ").or_else(|| l.strip_prefix("Purg ")))
        .filter_map(|l| l.split([' ', ':']).next())
        .map(str::to_owned)
        .collect()
}

pub fn is_critical(pkg: &str) -> bool {
    const CRITICAL: &[&str] = &[
        "apt", "dpkg", "sudo", "systemd", "polkitd", "pkexec", "network-manager",
        "xorg", "gdm3", "sddm", "lightdm", "gnome-shell", "plasma-desktop",
        "ubuntu-desktop", "ubuntu-desktop-minimal", "ubuntu-minimal", "ubuntu-standard",
    ];
    CRITICAL.contains(&pkg) || pkg.starts_with("linux-image") || pkg.starts_with("linux-generic")
}

pub fn run_uninstall(user_cmd: &str, root_cmd: &str) -> Result<String, String> {
    let mut log = String::new();
    for (bin, cmd) in [("sh", user_cmd), ("pkexec", root_cmd)] {
        if cmd.is_empty() {
            continue;
        }
        let args = if bin == "pkexec" {
            vec!["sh", "-c", cmd]
        } else {
            vec!["-c", cmd]
        };
        let out = Command::new(bin)
            .args(&args)
            .output()
            .map_err(|e| format!("Failed to start {bin}: {e}"))?;
        log.push_str(&String::from_utf8_lossy(&out.stdout));
        log.push_str(&String::from_utf8_lossy(&out.stderr));
        if !out.status.success() {
            return Err(log);
        }
    }
    Ok(log)
}

pub fn run_in_terminal(cmd: &str) -> Result<(), String> {
    let script = format!("{cmd}; echo; read -p 'Press Enter to close...' _");
    // (terminal, flag that means "run this command")
    for (term, flag) in [
        ("x-terminal-emulator", "-e"),
        ("gnome-terminal", "--"),
        ("xfce4-terminal", "-x"),
        ("konsole", "-e"),
        ("xterm", "-e"),
    ] {
        match Command::new(term).args([flag, "sh", "-c", &script]).spawn() {
            Ok(_) => return Ok(()),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
            Err(e) => return Err(format!("Failed to launch {term}: {e}")),
        }
    }
    Err("No terminal found. Use Copy and paste it yourself.".into())
}

const UPDATE_API: &str = "https://api.github.com/repos/7hsann/swlist/releases/latest";
const RELEASES_PAGE: &str = "https://github.com/7hsann/swlist/releases/latest";

fn parse_latest_tag(json: &str) -> Option<String> {
    let rest = json.split("\"tag_name\"").nth(1)?;
    let val = rest.split(':').nth(1)?.trim_start();
    let tag = val.strip_prefix('"')?.split('"').next()?;
    Some(tag.to_string())
}

pub fn check_update() -> String {
    let current = env!("CARGO_PKG_VERSION");
    let Some(json) = run_cmd("curl", &["-fsSL", "--max-time", "8", UPDATE_API]) else {
        return format!("Could not check updates (current: v{current}).");
    };
    let Some(tag) = parse_latest_tag(&json) else {
        return format!("No release tag found (current: v{current}).");
    };
    let latest = tag.trim_start_matches('v');
    if latest == current {
        format!("Up to date (v{current}).")
    } else {
        format!("Update available: {tag} (current: v{current})\n{RELEASES_PAGE}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app(id: &str, source: AppSource) -> AppEntry {
        AppEntry {
            name: id.into(),
            id: id.into(),
            source,
            version: "-".into(),
            size: "-".into(),
            desc: "".into(),
            is_main: true,
            deps: Vec::new(),
            selected: true,
            modified: 0,
            date_text: String::new(),
        }
    }

    #[test]
    fn builds_remove_and_purge_commands() {
        let a = app("vlc", AppSource::Apt);
        let f = app("org.gimp.GIMP", AppSource::Flatpak);
        let o = app("/opt/google", AppSource::Opt);
        let bad = app("/etc/passwd", AppSource::Opt);
        let list = [&a, &f, &o, &bad];

        assert_eq!(
            build_uninstall_cmd(&list, UninstallMode::Remove),
            "sudo apt remove 'vlc' && flatpak uninstall -y 'org.gimp.GIMP'"
        );
        assert_eq!(
            build_uninstall_cmd(&list, UninstallMode::Purge),
            "sudo apt purge --auto-remove 'vlc' && flatpak uninstall -y --delete-data 'org.gimp.GIMP' && sudo rm -rf '/opt/google'"
        );
        let (user_cmd, root_cmd) = build_uninstall_parts(&list, UninstallMode::Purge);
        assert_eq!(
            user_cmd,
            "flatpak uninstall -y --delete-data 'org.gimp.GIMP'"
        );
        assert_eq!(
            root_cmd,
            "apt purge --auto-remove -y 'vlc' && rm -rf '/opt/google'"
        );
    }

    #[test]
    fn formats_and_parses_sizes() {
        assert_eq!(format_kb("512"), "512 KB");
        assert_eq!(format_kb("2048"), "2.0 MB");
        assert_eq!(format_kb("bad"), "-");
        assert_eq!(parse_size_kb("12 KB"), 12);
        assert_eq!(parse_size_kb("2.0 MB"), 2048);
        assert_eq!(parse_size_kb("1G"), 1024 * 1024);
        assert_eq!(parse_size_kb("-"), 0);
    }

    #[test]
    fn guards_leftover_paths_to_home_subdirs() {
        let valid = "/home/test/.config/vlc".to_string();
        let traversal = "/home/test/.config/../.ssh".to_string();
        let outside = "/etc/passwd".to_string();
        assert_eq!(
            build_leftover_cmd_with_home(&[valid.clone(), traversal, outside], "/home/test"),
            format!("rm -rf '{valid}'")
        );
    }

    #[test]
    fn parses_github_release_tag() {
        let sample = r#"{"url":"https://api.github.com/...","tag_name": "v0.2.0","draft":false}"#;
        assert_eq!(parse_latest_tag(sample).as_deref(), Some("v0.2.0"));
        assert_eq!(parse_latest_tag("{}"), None);
    }
}
