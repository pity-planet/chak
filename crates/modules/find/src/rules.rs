//! What counts as a file of the user, and what is left alone.

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Files somebody made or saved: no hidden ones, none inside apps, none that tools make by the thousand.
    #[default]
    Mine,
    /// Everything that may be seen, the system included.
    All,
}

/// Folders that look like one file.
const PACKAGES: &[&str] = &[
    "app",
    "photoslibrary",
    "musiclibrary",
    "tvlibrary",
    "framework",
    "bundle",
    "plugin",
    "kext",
    "appex",
    "xcodeproj",
    "xcworkspace",
    "playground",
    "rtfd",
    "pages",
    "numbers",
    "key",
    "band",
    "logicx",
    "fcpbundle",
    "imovielibrary",
    "aplibrary",
    "lrdata",
    "lrlibrary",
    "sparsebundle",
    "pkg",
    "mpkg",
    "scptd",
    "workflow",
    "prefpane",
    "qlgenerator",
    "saver",
    "component",
    "vst",
    "vst3",
    "dsym",
    "xcarchive",
    "docset",
    "download",
    "graffle",
    "sketch",
];
pub fn package(name: &str) -> bool {
    name.rsplit_once('.')
        .is_some_and(|(stem, e)| !stem.is_empty() && PACKAGES.iter().any(|p| e.eq_ignore_ascii_case(p)))
}
/// Made again by a tool whenever they are needed.
pub fn remade(name: &str) -> bool {
    matches!(name, "node_modules" | "__pycache__" | "DerivedData" | "Pods" | "bower_components")
}

#[derive(Debug, Clone, Default)]
pub struct Rules {
    pub scope: Scope,
    pub roots: Vec<PathBuf>,
    /// Never looked into, whatever the scope: what belongs to other apps, and other disks.
    pub closed: HashSet<PathBuf>,
}

impl Rules {
    pub fn new(scope: Scope, home: &Path, more: &[PathBuf]) -> Self {
        let cloud = home.join("Library/Mobile Documents/com~apple~CloudDocs");
        let mut roots = match scope {
            Scope::Mine => vec![home.to_owned()],
            Scope::All if cfg!(windows) => vec![home.ancestors().last().unwrap_or(home).to_owned()],
            Scope::All => vec![PathBuf::from("/")],
        };
        // With everything searched, only other disks add something.
        let known = |m: &&PathBuf| {
            roots.contains(m) || (scope == Scope::All && m.starts_with(&roots[0]) && !m.starts_with("/Volumes"))
        };
        let extra: Vec<_> = more.iter().filter(|m| !known(m)).cloned().collect();
        roots.extend(extra);
        if cfg!(target_os = "macos") && cloud.is_dir() {
            roots.push(cloud);
        }
        let mut closed: HashSet<PathBuf> = others(home).into_iter().collect();
        if scope == Scope::Mine {
            closed.extend([home.join("Library"), home.join("AppData")]);
        } else {
            let system =
                ["/System", "/dev", "/Volumes", "/private/var/db", "/private/var/folders", "/private/var/vm", "/.vol"];
            closed.extend(system.map(PathBuf::from));
            closed.extend(["Windows", "$Recycle.Bin", "System Volume Information"].map(|n| roots[0].join(n)));
        }
        closed.retain(|c| !roots.contains(c));
        Self { scope, roots, closed }
    }
    /// Whether it is listed at all.
    pub fn listed(&self, name: &str) -> bool {
        !(name == ".DS_Store" || name == "Icon\r" || name.eq_ignore_ascii_case("desktop.ini"))
            && (self.scope == Scope::All || !(name.starts_with('.') || name.starts_with("~$") || name.starts_with('$')))
    }
    /// Whether a folder that is listed is also looked into.
    pub fn open(&self, parent: &Path, name: &str) -> bool {
        // Build output of Rust lies next to the file that makes it.
        let built = || name == "target" && parent.join("Cargo.toml").is_file();
        !package(name)
            && (self.scope == Scope::All || !(remade(name) || built()))
            && !self.closed.contains(&parent.join(name))
    }
}

/// What other apps keep for themselves, conversations and photo albums above all. Their insides are nobody's business,
/// and the system would ask for each.
pub fn others(home: &Path) -> Vec<PathBuf> {
    const KEPT: &[&str] = &[
        "Containers",
        "Group Containers",
        "Daemon Containers",
        "Mail",
        "Messages",
        "Safari",
        "Calendars",
        "Reminders",
        "Notes",
        "Cookies",
        "HomeKit",
        "IdentityServices",
        "Metadata",
        "PersonalizationPortrait",
        "Suggestions",
        "Sharing",
        "Biome",
        "Trial",
        "Keychains",
        "Accounts",
        "Assistant",
        "DuetExpertCenter",
        "IntelligencePlatform",
        "StatusKit",
        "Shortcuts",
        "CloudStorage",
        "Mobile Documents",
        "Application Support/AddressBook",
        "Application Support/CallHistoryDB",
        "Application Support/CallHistoryTransactions",
        "Application Support/com.apple.TCC",
        "Application Support/CloudDocs",
        "Application Support/FileProvider",
        "Application Support/Knowledge",
        "Application Support/MobileSync",
        "Caches/com.apple.homed",
        "Caches/com.apple.Safari",
        "Caches/CloudKit",
        "Caches/FamilyCircle",
        "Caches/com.apple.findmy.fmipcore",
    ];
    /// The same on Windows, by the names the system and the apps give them.
    const KEPT_THERE: &[&str] = &[
        "Local/Packages",
        "Local/Google/Chrome/User Data",
        "Local/Microsoft/Edge/User Data",
        "Local/BraveSoftware",
        "Local/Naver/Naver Whale/User Data",
        "Local/Microsoft/Outlook",
        "Local/Microsoft/Credentials",
        "Local/Microsoft/Vault",
        "Local/Kakao",
        "Roaming/Microsoft/Credentials",
        "Roaming/Microsoft/Crypto",
        "Roaming/Microsoft/Protect",
        "Roaming/Microsoft/Vault",
        "Roaming/Mozilla",
        "Roaming/Thunderbird",
        "Roaming/Telegram Desktop",
        "Roaming/discord",
        "Roaming/Slack",
    ];
    let data = home.join("AppData");
    // Piece by piece, so that the names are joined the way the system writes them.
    let there = KEPT_THERE.iter().map(|k| k.split('/').fold(data.clone(), |p, n| p.join(n)));
    let library = home.join("Library");
    KEPT.iter()
        .map(|k| library.join(k))
        .chain([home.join(".Trash"), home.join("Music/Music"), home.join("Pictures/Photos Library.photoslibrary")])
        .chain(there)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn my_files_are_those_somebody_made() {
        let home = Path::new("/Users/someone");
        let r = Rules::new(Scope::Mine, home, &[PathBuf::from("/Volumes/Work")]);
        assert_eq!(r.roots.last(), Some(&PathBuf::from("/Volumes/Work")));
        assert!(r.listed("보고서.pdf") && !r.listed(".ssh") && !r.listed("~$보고서.docx"));
        assert!(
            r.open(home, "Documents")
                && !r.open(home, "Library")
                && !r.open(home, "node_modules")
                && !r.open(home, "사진.photoslibrary")
        );
    }
    #[test]
    fn everything_still_leaves_other_apps_alone() {
        let home = Path::new("/Users/someone");
        let r = Rules::new(Scope::All, home, &[home.join("Documents")]);
        assert_eq!(r.roots.len(), 1);
        if cfg!(windows) {
            let local = home.join("AppData").join("Local");
            assert!(r.open(home, "AppData") && r.open(&local, "Temp") && !r.open(&local, "Packages"));
            assert!(!r.open(&home.join("AppData").join("Roaming").join("Microsoft"), "Protect"));
            return;
        }
        let library = home.join("Library");
        assert!(r.listed(".zshrc") && r.open(home, "Library") && r.open(&library, "Fonts"));
        assert!(!r.open(&library, "Messages") && !r.open(&library, "Group Containers"));
    }
    #[test]
    fn a_name_that_only_ends_like_a_package_is_none() {
        assert!(package("메모장.app") && package("a.APP") && !package(".app") && !package("app") && !package("a.zip"));
    }
}
