#[derive(Clone, Copy, PartialEq, Eq)]
pub enum AppSource {
    Apt,
    Flatpak,
    Opt,
}

impl AppSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Apt => "APT",
            Self::Flatpak => "Flatpak",
            Self::Opt => "/opt",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum UninstallMode {
    Remove,
    Purge,
}

#[derive(Clone)]
pub struct AppEntry {
    pub name: String,
    pub id: String,
    pub source: AppSource,
    pub version: String,
    pub size: String, // shortcut: display string from source, switch to u64 bytes if size sorting is added
    pub desc: String,
    pub is_main: bool,
    pub deps: Vec<String>,
    pub selected: bool,
    pub modified: u64,
    pub date_text: String,
}
