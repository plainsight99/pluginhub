//! Everything that touches the operating system: the file manager, the Trash /
//! Recycle Bin, admin-privileged moves, the secure credential store, the clipboard
//! and ~/Downloads. Each job uses a cross-platform Rust crate where one exists
//! (`open`, `trash`, `keyring`, `arboard`, `gethostname`). The few remaining
//! per-OS paths are behind `#[cfg(target_os = ...)]`.

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::scanner::{unused_root, Format};

/// Platform words used in UI text, so labels match the OS the app runs on.
pub mod words {
    #[cfg(target_os = "macos")]
    mod os {
        pub const FILE_MANAGER: &str = "Finder";
        pub const TRASH: &str = "Trash";
        pub const KEYSTORE: &str = "your Mac's Keychain";
        pub const COMPUTER: &str = "Mac";
        pub const UNLOCK: &str = "Unlock with Touch ID or your password";
    }
    #[cfg(target_os = "windows")]
    mod os {
        pub const FILE_MANAGER: &str = "File Explorer";
        pub const TRASH: &str = "Recycle Bin";
        pub const KEYSTORE: &str = "Windows Credential Manager";
        pub const COMPUTER: &str = "PC";
        pub const UNLOCK: &str = "Unlock";
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    mod os {
        pub const FILE_MANAGER: &str = "file manager";
        pub const TRASH: &str = "Trash";
        pub const KEYSTORE: &str = "your system keyring (Secret Service)";
        pub const COMPUTER: &str = "computer";
        pub const UNLOCK: &str = "Unlock";
    }
    pub use os::*;
}

/// Open a URL or file with the default app.
pub fn open_url(url: &str) {
    let _ = open::that_detached(url);
}

pub fn open_path(path: &Path) {
    let _ = open::that_detached(path);
}

/// Show a file selected in the OS file manager.
pub fn reveal(path: &Path) {
    #[cfg(target_os = "macos")]
    let _ = Command::new("open").arg("-R").arg(path).spawn();
    #[cfg(target_os = "windows")]
    let _ = Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
    // No portable "select this file" on Linux file managers: open the folder holding it.
    #[cfg(all(unix, not(target_os = "macos")))]
    open_path(path.parent().unwrap_or(path));
}

/// True when changing `path` needs admin rights: anything outside the home folder
/// (/Library on macOS, C:\Program Files on Windows, /usr on Linux).
pub fn is_system_path(path: &Path) -> bool {
    dirs::home_dir().map(|h| !path.starts_with(h)).unwrap_or(true)
}

#[cfg(unix)]
fn sh_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "'\\''"))
}

#[cfg(target_os = "macos")]
fn as_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

/// Run a shell script once with admin rights, using the OS's own password prompt.
#[cfg(target_os = "macos")]
fn run_admin(script: &str) -> Result<(), String> {
    let apple = format!("do shell script {} with administrator privileges", as_quote(script));
    let out = Command::new("osascript").arg("-e").arg(apple).output().map_err(|e| e.to_string())?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn run_admin(script: &str) -> Result<(), String> {
    let out = Command::new("pkexec").args(["sh", "-c", script]).output().map_err(|e| format!("pkexec: {e}"))?;
    if out.status.success() {
        Ok(())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Move a batch of (src, dst_dir) pairs. Tries without a password first,
/// then asks once for the rest (macOS / Linux).
pub fn move_many(pairs: &[(PathBuf, PathBuf)]) -> Result<usize, String> {
    let mut need_admin = Vec::new();
    let mut done = 0;
    for (src, dir) in pairs {
        let dst = dir.join(src.file_name().unwrap_or_default());
        if dst.exists() {
            return Err(format!("{} already exists", dst.display()));
        }
        let ok = std::fs::create_dir_all(dir).is_ok() && std::fs::rename(src, &dst).is_ok();
        if ok {
            done += 1;
        } else {
            need_admin.push((src.clone(), dir.clone()));
        }
    }
    if need_admin.is_empty() {
        return Ok(done);
    }
    #[cfg(unix)]
    {
        let script = need_admin
            .iter()
            .map(|(s, d)| format!("mkdir -p {} && mv {} {}", sh_quote(&d.to_string_lossy()), sh_quote(&s.to_string_lossy()), sh_quote(&d.to_string_lossy())))
            .collect::<Vec<_>>()
            .join(" && ");
        run_admin(&script)?;
        Ok(done + need_admin.len())
    }
    #[cfg(windows)]
    {
        Err(format!("{} item(s) need administrator rights. Run PluginHub as administrator to move them.", need_admin.len()))
    }
}

/// Where a plugin goes when moved to (Unused): beside its format root, vendor subfolder kept.
pub fn unused_target(path: &Path, root: &Path) -> PathBuf {
    let rel = path.strip_prefix(root).ok().and_then(|r| r.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
    unused_root(root).join(rel)
}

/// Where a plugin in an (Unused) folder goes back to.
pub fn restore_target(path: &Path, unused_root_dir: &Path) -> PathBuf {
    let name = unused_root_dir.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    let active = unused_root_dir.with_file_name(name.trim_end_matches(" (Unused)"));
    let rel = path.strip_prefix(unused_root_dir).ok().and_then(|r| r.parent()).map(|p| p.to_path_buf()).unwrap_or_default();
    active.join(rel)
}

/// Send files to the Trash / Recycle Bin, so they can be put back.
/// (On macOS the `trash` crate goes through Finder, so Put Back works and Finder asks for a password itself.)
pub fn trash(paths: &[PathBuf]) -> Result<(), String> {
    if paths.is_empty() {
        return Ok(());
    }
    trash::delete_all(paths).map_err(|e| e.to_string())
}

pub fn dir_size(p: &Path) -> u64 {
    let Ok(m) = std::fs::symlink_metadata(p) else { return 0 };
    if m.is_dir() {
        std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| dir_size(&e.path())).sum()).unwrap_or(0)
    } else {
        m.len()
    }
}

pub fn human_size(b: u64) -> String {
    let b = b as f64;
    if b >= 1e9 {
        format!("{:.1} GB", b / 1e9)
    } else if b >= 1e6 {
        format!("{:.1} MB", b / 1e6)
    } else if b >= 1e3 {
        format!("{:.0} KB", b / 1e3)
    } else {
        format!("{b} B")
    }
}

pub fn ago(ts: i64) -> String {
    let d = (crate::store::now() - ts).max(0);
    if d < 60 {
        "just now".into()
    } else if d < 3600 {
        format!("{}m ago", d / 60)
    } else if d < 86400 {
        format!("{}h ago", d / 3600)
    } else if d < 86400 * 60 {
        format!("{}d ago", d / 86400)
    } else if d < 86400 * 730 {
        format!("{}mo ago", d / (86400 * 30))
    } else {
        format!("{}y ago", d / (86400 * 365))
    }
}

pub fn date(ts: i64) -> String {
    chrono::DateTime::from_timestamp(ts, 0).map(|d| d.with_timezone(&chrono::Local).format("%Y-%m-%d").to_string()).unwrap_or_default()
}

#[derive(Clone, Debug)]
pub struct Installer {
    pub path: PathBuf,
    pub name: String,
    pub size: u64,
    pub mtime: i64,
    pub matched: Option<String>,
    pub outdated: bool,
    pub selected: bool,
}

/// .dmg / .pkg / .zip files in ~/Downloads (one level of subfolders, so the installer folder is included).
pub fn scan_installers(products: &[crate::scanner::Product]) -> Vec<Installer> {
    let Some(dl) = dirs::download_dir() else { return vec![] };
    let mut out = Vec::new();
    let mut dirs_ = vec![dl.clone()];
    if let Ok(rd) = std::fs::read_dir(&dl) {
        for e in rd.flatten() {
            if e.path().is_dir() && !e.path().extension().map(|x| x == "app").unwrap_or(false) {
                dirs_.push(e.path());
            }
        }
    }
    for d in dirs_ {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let ext = p.extension().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
            if !matches!(ext.as_str(), "dmg" | "pkg" | "zip") {
                continue;
            }
            let name = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
            let meta = std::fs::metadata(&p).ok();
            let size = if p.is_dir() { dir_size(&p) } else { meta.as_ref().map(|m| m.len()).unwrap_or(0) };
            let mtime = meta.and_then(|m| m.modified().ok()).and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0);
            let cname = crate::scanner::compact(&name);
            let mut matched = None;
            let mut outdated = false;
            let mut best = 0;
            for pr in products {
                let pn = crate::scanner::compact(&pr.name);
                if pn.len() >= 4 && cname.contains(&pn) && pn.len() > best {
                    best = pn.len();
                    // version in the file name older than installed?
                    let fv = crate::scanner::nums(&name);
                    outdated = !fv.is_empty() && crate::scanner::ver_behind(&fv.iter().map(|x| x.to_string()).collect::<Vec<_>>().join("."), &pr.version);
                    matched = Some(format!("{} — {} is installed", pr.name, pr.vendor));
                }
            }
            if matched.is_none() {
                for pr in products {
                    if pr.vendor_key.len() >= 4 && cname.contains(&pr.vendor_key) {
                        matched = Some(format!("{} — vendor is installed", pr.vendor));
                        break;
                    }
                }
            }
            out.push(Installer { path: p, name, size, mtime, matched, outdated, selected: false });
        }
    }
    out.sort_by_key(|i| std::cmp::Reverse(i.size));
    out
}

/// Service name in the OS credential store. Account = vault entry id.
const KEYCHAIN_SERVICE: &str = "PluginHub Rebuild License Vault";

fn keychain_entry(id: &str) -> Result<keyring::Entry, String> {
    keyring::Entry::new(KEYCHAIN_SERVICE, id).map_err(|e| e.to_string())
}

pub fn keychain_set(id: &str, secret: &str) -> Result<(), String> {
    keychain_entry(id)?.set_password(secret).map_err(|e| e.to_string())
}

pub fn keychain_get(id: &str) -> Option<String> {
    keychain_entry(id).ok()?.get_password().ok()
}

pub fn keychain_delete(id: &str) {
    if let Ok(e) = keychain_entry(id) {
        let _ = e.delete_credential();
    }
}

thread_local! {
    // Kept alive for the whole run: on Linux/X11 the clipboard owner must stay alive
    // or what was copied disappears.
    static CLIPBOARD: std::cell::RefCell<Option<arboard::Clipboard>> = std::cell::RefCell::new(arboard::Clipboard::new().ok());
}

pub fn copy_to_clipboard(text: &str) {
    CLIPBOARD.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            let _ = c.set_text(text);
        }
    });
}

pub fn clipboard() -> String {
    CLIPBOARD.with(|c| c.borrow_mut().as_mut().and_then(|c| c.get_text().ok()).unwrap_or_default())
}

/// Name of this computer, for profile labels.
pub fn computer_name() -> String {
    let h = gethostname::gethostname().to_string_lossy().to_string();
    h.trim_end_matches(".local").to_string()
}

pub fn csv_field(s: &str) -> String {
    if s.contains(',') || s.contains('"') || s.contains('\n') {
        format!("\"{}\"", s.replace('"', "\"\""))
    } else {
        s.to_string()
    }
}

pub fn formats_label(f: &[Format]) -> String {
    f.iter().map(|f| f.label()).collect::<Vec<_>>().join(" ")
}
