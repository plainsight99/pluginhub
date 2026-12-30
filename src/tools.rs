//! Tool pages: Batch Plugin Management, License Key Vault, Install Manager,
//! Remove Old Installers, Share Plugin List, Compare Plugin Profiles,
//! Check for Duplicates, Restore from Unused and Settings.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use egui::{Align, Color32, Layout, RichText, Vec2};
use serde::{Deserialize, Serialize};

use crate::app::{badge, App, FileOp, Modal, View};
use crate::ops;
use crate::scanner::{compact, ver_behind, Format, PluginFile};
use crate::store::{BatchList, FmtFilter, Status, VaultEntry};
use crate::views::ellipsize;

#[derive(Default)]
pub struct ToolState {
    pub tag_selected: Option<usize>,
    pub tag_search: String,
    // batch
    pub batch_sel: BTreeSet<PathBuf>,
    pub batch_search: String,
    pub batch_show: u8,
    pub batch_open: BTreeSet<String>,
    pub batch_list_name: String,
    // vault
    pub vault_unlocked: Option<Instant>,
    pub vault_vendor: Option<String>,
    pub vault_search: String,
    pub vault_revealed: HashMap<String, (String, Instant)>,
    pub vault_clip: Option<(String, Instant)>,
    pub vault_form: VaultForm,
    pub vault_msg: String,
    pub vault_pass: String,
    pub vault_import: Option<Vec<(crate::vault::ExportItem, bool)>>,
    pub vault_auth: Option<std::sync::mpsc::Receiver<Result<(), String>>>,
    // installers
    // share
    pub share: ShareForm,
    // compare
    pub other: Option<Profile>,
    pub cmp_bucket: usize,
    pub cmp_fmt: FmtFilter,
    // duplicates
    pub dup_fmt: FmtFilter,
    pub dup_loc: u8,
    pub sizes: HashMap<PathBuf, u64>,
    // restore
    pub restore_sel: BTreeSet<PathBuf>,
    // settings
}

#[derive(Default)]
pub struct VaultForm {
    pub open: bool,
    pub vendor: String,
    pub product: String,
    pub key: String,
    pub notes: String,
    pub purchased: String,
    pub file: Option<(String, Vec<u8>)>,
}

pub struct ShareForm {
    pub label: String,
    pub fmt: FmtFilter,
    pub version: bool,
    pub formats: bool,
    pub date: bool,
    pub exclude: BTreeSet<String>,
    pub show_exclude: bool,
}

impl Default for ShareForm {
    fn default() -> Self {
        ShareForm { label: String::new(), fmt: FmtFilter::All, version: true, formats: true, date: true, exclude: BTreeSet::new(), show_exclude: false }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct ProfileItem {
    pub vendor: String,
    pub name: String,
    pub version: String,
    pub formats: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Profile {
    pub label: String,
    pub created: i64,
    pub plugins: Vec<ProfileItem>,
}

/// The vault locks again after this long
const VAULT_IDLE: Duration = Duration::from_secs(300);
/// A revealed key is hidden again after this long
const REVEAL_FOR: Duration = Duration::from_secs(20);
/// A copied key is cleared from the clipboard after this long, if it is still there
const CLIP_CLEAR: Duration = Duration::from_secs(60);

impl ToolState {
    pub fn tick(&mut self, ctx: &egui::Context) {
        if let Some(t) = self.vault_unlocked {
            if t.elapsed() > VAULT_IDLE {
                self.vault_unlocked = None;
                self.vault_revealed.clear();
            } else {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
        self.vault_revealed.retain(|_, (_, at)| at.elapsed() < REVEAL_FOR);
        if let Some((secret, at)) = &self.vault_clip {
            if at.elapsed() > CLIP_CLEAR {
                if ops::clipboard() == *secret {
                    ops::copy_to_clipboard("");
                }
                self.vault_clip = None;
            } else {
                ctx.request_repaint_after(Duration::from_secs(1));
            }
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (0..s.len()).step_by(2).map(|i| s.get(i..i + 2).and_then(|h| u8::from_str_radix(h, 16).ok())).collect()
}

impl App {
    pub fn duplicate_groups(&self) -> Vec<Vec<PluginFile>> {
        let mut g: BTreeMap<(Format, String), Vec<PluginFile>> = BTreeMap::new();
        for f in &self.scan.all_files {
            let n = f.path.file_name().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            g.entry((f.format, n)).or_default().push(f.clone());
        }
        g.into_values().filter(|v| v.len() > 1).collect()
    }

    pub fn tool_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let (title, col) = match self.view {
            View::Batch => ("Batch Plugin Management", pal.accent),
            View::Vault => ("License Key Vault", pal.gold),
            View::InstallManager => ("Install Manager", pal.green),
            View::OldInstallers => ("Remove Old Installers", pal.red),
            View::Share => ("Share Plugin List", pal.blue),
            View::Compare => ("Compare Plugin Profiles", pal.blue),
            View::Duplicates => ("Duplicate plugins detected", pal.gold),
            View::Restore => ("Restore plugins from (Unused)", pal.gold),
            _ => ("Settings", pal.text),
        };
        self.header_strip(ui, title, col, |_, _| {});
        ui.add_space(10.0);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.set_width(ui.available_width());
            match self.view {
                View::Batch => self.batch(ui),
                View::Vault => self.vault(ui),
                View::InstallManager => self.install_manager(ui),
                View::OldInstallers => self.old_installers(ui),
                View::Share => self.share(ui),
                View::Compare => self.compare(ui),
                View::Duplicates => self.duplicates(ui),
                View::Restore => self.restore_view(ui),
                _ => self.settings(ui),
            }
            ui.add_space(30.0);
        });
    }

    // ── Batch ───────────────────────────────────────────────────────────────

    fn batch(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let scan = self.scan.clone();
        let active: Vec<&PluginFile> = scan.products.iter().filter(|p| self.cats_ok(p) && self.tags_ok(p)).flat_map(|p| p.files.iter()).collect();
        let inactive: Vec<&PluginFile> = scan.unused.iter().collect();
        let sel = self.tools.batch_sel.clone();
        let sel_active: Vec<PathBuf> = sel.iter().filter(|p| !scan.unused.iter().any(|u| &u.path == *p)).cloned().collect();
        let sel_inactive: Vec<PathBuf> = sel.iter().filter(|p| scan.unused.iter().any(|u| &u.path == *p)).cloned().collect();
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(!sel_active.is_empty(), egui::Button::new(RichText::new(format!("Move to (Unused) · {}", sel_active.len())).color(pal.gold)).fill(pal.gold_bg)).clicked() {
                self.pending_files = Some((FileOp::Move, sel_active.clone()));
                self.tools.batch_sel.clear();
            }
            if ui.add_enabled(!sel.is_empty(), egui::Button::new(RichText::new(format!("Uninstall (Trash) · {}", sel.len())).color(pal.red)).fill(pal.red_bg)).clicked() {
                self.pending_files = Some((FileOp::Trash, sel.iter().cloned().collect()));
                self.tools.batch_sel.clear();
            }
            if ui.add_enabled(!sel_inactive.is_empty(), egui::Button::new(RichText::new(format!("Restore · {}", sel_inactive.len())).color(pal.green)).fill(pal.green_bg)).clicked() {
                self.tools.batch_sel.clear();
                self.restore(sel_inactive.clone());
            }
            ui.separator();
            if ui.button("SELECT ALL (Active)").clicked() {
                self.tools.batch_sel.extend(active.iter().map(|f| f.path.clone()));
            }
            if ui.button("SELECT ALL (Inactive)").clicked() {
                self.tools.batch_sel.extend(inactive.iter().map(|f| f.path.clone()));
            }
            if ui.button("Clear").clicked() {
                self.tools.batch_sel.clear();
            }
        });
        let vendors_n: BTreeSet<String> = scan.all_files.iter().filter(|f| sel.contains(&f.path)).map(|f| f.vendor.clone()).collect();
        ui.label(
            RichText::new(format!("{} files selected across {} vendors. Every action asks for an administrator password once when a system folder is involved.", sel.len(), vendors_n.len()))
                .color(pal.dim),
        );
        ui.add_space(8.0);
        ui.columns(3, |c| {
            // left: picker
            let ui = &mut c[0];
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.tools.batch_search).hint_text("Search vendors or plugins").desired_width(170.0));
                egui::ComboBox::from_id_salt("bshow").selected_text(["All", "Active", "Inactive"][self.tools.batch_show as usize]).width(80.0).show_ui(ui, |ui| {
                    for (i, t) in ["All", "Active", "Inactive"].iter().enumerate() {
                        ui.selectable_value(&mut self.tools.batch_show, i as u8, *t);
                    }
                });
            });
            ui.horizontal(|ui| {
                for (lab, fmts) in [("AAX", vec![Format::Aax]), ("AU", vec![Format::Au]), ("VST", vec![Format::Vst3, Format::Vst2]), ("CLAP", vec![Format::Clap])] {
                    let (fg, bg) = pal.fmt(fmts[0]);
                    if ui.add(egui::Button::new(RichText::new(lab).color(fg)).fill(bg)).on_hover_text("Shift-click to add").clicked() {
                        let shift = ui.input(|i| i.modifiers.shift);
                        let paths: Vec<PathBuf> = active.iter().filter(|f| fmts.contains(&f.format)).map(|f| f.path.clone()).collect();
                        let full = paths.iter().all(|p| self.tools.batch_sel.contains(p));
                        if !shift {
                            self.tools.batch_sel.clear();
                        }
                        if shift && full {
                            for p in &paths {
                                self.tools.batch_sel.remove(p);
                            }
                        } else {
                            self.tools.batch_sel.extend(paths);
                        }
                    }
                }
            });
            let q = self.tools.batch_search.to_lowercase();
            let pool: Vec<&PluginFile> = match self.tools.batch_show {
                1 => active.clone(),
                2 => inactive.clone(),
                _ => active.iter().chain(inactive.iter()).copied().collect(),
            };
            let mut by_vendor: BTreeMap<String, Vec<&PluginFile>> = BTreeMap::new();
            for f in pool {
                if q.is_empty() || f.vendor.to_lowercase().contains(&q) || f.name.to_lowercase().contains(&q) {
                    by_vendor.entry(f.vendor.clone()).or_default().push(f);
                }
            }
            egui::ScrollArea::vertical().id_salt("bv").max_height(520.0).show(ui, |ui| {
                for (v, fs) in by_vendor {
                    let all_on = fs.iter().all(|f| self.tools.batch_sel.contains(&f.path));
                    ui.horizontal(|ui| {
                        let mut on = all_on;
                        if ui.checkbox(&mut on, RichText::new(&v).strong()).changed() {
                            for f in &fs {
                                if on {
                                    self.tools.batch_sel.insert(f.path.clone());
                                } else {
                                    self.tools.batch_sel.remove(&f.path);
                                }
                            }
                        }
                        ui.label(RichText::new(fs.len().to_string()).color(pal.dim));
                        let open = self.tools.batch_open.contains(&v);
                        if ui.small_button(if open { "Pick plugins ▾" } else { "Pick plugins ▸" }).clicked() && !self.tools.batch_open.remove(&v) {
                            self.tools.batch_open.insert(v.clone());
                        }
                    });
                    if self.tools.batch_open.contains(&v) {
                        for f in &fs {
                            ui.horizontal(|ui| {
                                ui.add_space(20.0);
                                let mut on = self.tools.batch_sel.contains(&f.path);
                                if ui.checkbox(&mut on, format!("{} · {}{}", f.name, f.format.label(), if f.unused { " (Unused)" } else { "" })).changed() {
                                    if on {
                                        self.tools.batch_sel.insert(f.path.clone());
                                    } else {
                                        self.tools.batch_sel.remove(&f.path);
                                    }
                                }
                            });
                        }
                    }
                }
            });
            // middle: selection
            let ui = &mut c[1];
            ui.label(RichText::new("CURRENT SELECTION").small().color(pal.faint));
            egui::ScrollArea::vertical().id_salt("bs").max_height(520.0).show(ui, |ui| {
                let mut grouped: BTreeMap<String, Vec<&PluginFile>> = BTreeMap::new();
                for f in scan.all_files.iter().filter(|f| sel.contains(&f.path)) {
                    grouped.entry(f.vendor.clone()).or_default().push(f);
                }
                if grouped.is_empty() {
                    ui.label(RichText::new("Pick vendors or plugins on the left.").color(pal.dim));
                }
                for (v, fs) in grouped {
                    ui.label(RichText::new(format!("{v} ({})", fs.len())).strong());
                    for f in fs {
                        ui.horizontal(|ui| {
                            ui.add_space(12.0);
                            ui.label(format!("{} · {}", f.name, f.format.label()));
                            if f.unused {
                                badge(ui, "UNUSED", pal.gold, pal.gold_bg);
                            }
                            if ui.small_button("✕").clicked() {
                                self.tools.batch_sel.remove(&f.path);
                            }
                        });
                    }
                }
            });
            // right: saved lists
            let ui = &mut c[2];
            ui.label(RichText::new("SAVED LISTS").small().color(pal.faint));
            ui.horizontal(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.tools.batch_list_name).hint_text("List name").desired_width(150.0));
                if ui.add_enabled(!sel.is_empty() && !self.tools.batch_list_name.trim().is_empty(), egui::Button::new("Save selected as list")).clicked() {
                    let name = self.tools.batch_list_name.trim().to_string();
                    self.store.batch_lists.retain(|l| l.name != name);
                    self.store.batch_lists.push(BatchList { name, paths: sel.iter().map(|p| p.display().to_string()).collect() });
                    self.tools.batch_list_name.clear();
                    self.store.save();
                }
            });
            let mut del = None;
            let mut swap = None;
            let n = self.store.batch_lists.len();
            for (i, l) in self.store.batch_lists.clone().iter().enumerate() {
                // a list whose files now sit in (Unused) is a "moved" list
                let names: Vec<String> = l.paths.iter().filter_map(|p| PathBuf::from(p).file_name().map(|s| s.to_string_lossy().to_string())).collect();
                let moved = !names.is_empty() && names.iter().all(|n| scan.unused.iter().any(|u| u.path.file_name().map(|s| s.to_string_lossy() == *n).unwrap_or(false)));
                ui.horizontal(|ui| {
                    if ui.small_button("↑").clicked() && i > 0 {
                        swap = Some((i, i - 1));
                    }
                    if ui.small_button("↓").clicked() && i + 1 < n {
                        swap = Some((i, i + 1));
                    }
                    if ui.button(format!("{} ({})", l.name, l.paths.len())).on_hover_text("Select everything in this list").clicked() {
                        self.tools.batch_sel.clear();
                        for nm in &names {
                            for f in scan.all_files.iter().filter(|f| f.path.file_name().map(|s| s.to_string_lossy() == *nm).unwrap_or(false)) {
                                self.tools.batch_sel.insert(f.path.clone());
                            }
                        }
                    }
                    if moved {
                        badge(ui, "MOVED TO (UNUSED)", pal.gold, pal.gold_bg);
                    }
                    if ui.small_button("Update").on_hover_text("Replace with the current selection").clicked() && !sel.is_empty() {
                        self.store.batch_lists[i].paths = sel.iter().map(|p| p.display().to_string()).collect();
                        self.store.save();
                    }
                    if ui.small_button("Delete").clicked() {
                        del = Some(i);
                    }
                });
            }
            if let Some((a, b)) = swap {
                self.store.batch_lists.swap(a, b);
                self.store.save();
            }
            if let Some(i) = del {
                self.store.batch_lists.remove(i);
                self.store.save();
            }
            if n == 0 {
                ui.label(RichText::new("Save a selection to bring it back in one click. Deleting a list never touches files.").color(pal.dim));
            }
        });
    }

    // ── Vault ───────────────────────────────────────────────────────────────

    fn vault(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        if self.tools.vault_unlocked.is_none() {
            ui.add_space(60.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new("🔒").size(40.0));
                ui.label(RichText::new("The vault is locked").size(20.0).strong());
                ui.label(RichText::new(format!("Keys are stored encrypted in {} and never leave this {}.", ops::words::KEYSTORE, ops::words::COMPUTER)).color(pal.dim));
                ui.add_space(10.0);
                if let Some(rx) = &self.tools.vault_auth {
                    if let Ok(r) = rx.try_recv() {
                        self.tools.vault_auth = None;
                        match r {
                            Ok(()) => {
                                self.tools.vault_unlocked = Some(Instant::now());
                                self.tools.vault_msg.clear();
                            }
                            Err(e) => self.tools.vault_msg = e,
                        }
                    } else {
                        ui.spinner();
                        ui.ctx().request_repaint_after(Duration::from_millis(200));
                    }
                }
                if self.tools.vault_auth.is_none() && ui.add(egui::Button::new(RichText::new(ops::words::UNLOCK).size(15.0)).min_size(Vec2::new(300.0, 36.0))).clicked() {
                    let (tx, rx) = std::sync::mpsc::channel();
                    std::thread::spawn(move || {
                        let _ = tx.send(crate::vault::require_user_auth("open your License Key Vault"));
                    });
                    self.tools.vault_auth = Some(rx);
                }
                ui.label(RichText::new(&self.tools.vault_msg).color(pal.red));
                ui.label(RichText::new("It locks itself again after 5 minutes idle.").small().color(pal.faint));
            });
            return;
        }
        if ui.ctx().input(|i| !i.events.is_empty()) {
            self.tools.vault_unlocked = Some(Instant::now());
        }
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.tools.vault_search).hint_text("Search vendor or plugin").desired_width(260.0));
            if ui.button("＋ Add a key").clicked() {
                self.tools.vault_form = VaultForm { open: true, vendor: self.tools.vault_vendor.clone().unwrap_or_default(), ..Default::default() };
            }
            if ui.button("Lock").clicked() {
                self.tools.vault_unlocked = None;
            }
        });
        if self.tools.vault_form.open {
            self.vault_form(ui);
        }
        ui.add_space(8.0);
        let q = self.tools.vault_search.to_lowercase();
        // vendors with key counts
        let mut vendors: BTreeMap<String, usize> = BTreeMap::new();
        for e in &self.store.vault {
            if q.is_empty() || e.vendor.to_lowercase().contains(&q) || e.product.to_lowercase().contains(&q) {
                *vendors.entry(e.vendor.clone()).or_default() += 1;
            }
        }
        if let Some(v) = &self.tools.vault_vendor {
            vendors.entry(v.clone()).or_default();
        }
        if !q.is_empty() {
            if let Some(e) = self.store.vault.iter().find(|e| e.product.to_lowercase().contains(&q)) {
                self.tools.vault_vendor = Some(e.vendor.clone());
            }
        }
        ui.columns(2, |c| {
            let ui = &mut c[0];
            ui.label(RichText::new("VENDORS").small().color(pal.faint));
            for (v, n) in &vendors {
                let on = self.tools.vault_vendor.as_deref() == Some(v.as_str());
                if ui.selectable_label(on, format!("{v}   {n}")).clicked() {
                    self.tools.vault_vendor = Some(v.clone());
                }
            }
            if vendors.is_empty() {
                ui.label(RichText::new("No keys yet. Add the keys vendors email you, so they're in one place when you need them.").color(pal.dim));
            }
            let ui = &mut c[1];
            let Some(v) = self.tools.vault_vendor.clone() else {
                ui.label(RichText::new("Pick a vendor.").color(pal.dim));
                return;
            };
            let entries: Vec<VaultEntry> = self.store.vault.iter().filter(|e| e.vendor == v).cloned().collect();
            ui.horizontal(|ui| {
                ui.label(RichText::new(&v).size(17.0).strong());
                if entries.len() >= 2 && ui.button(RichText::new("Delete all…").color(pal.red)).clicked() {
                    self.tools.vault_msg = format!("confirm-all:{v}");
                }
            });
            if self.tools.vault_msg == format!("confirm-all:{v}") {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("Delete all {} keys for {v}? There's no undo.", entries.len())).color(pal.red));
                    if ui.button("Delete all").clicked() {
                        for e in &entries {
                            ops::keychain_delete(&e.id);
                        }
                        self.store.vault.retain(|e| e.vendor != v);
                        self.store.save();
                        self.tools.vault_msg.clear();
                    }
                    if ui.button("Cancel").clicked() {
                        self.tools.vault_msg.clear();
                    }
                });
            }
            for e in entries {
                egui::Frame::none().fill(pal.card).rounding(8.0).inner_margin(10.0).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(&e.product).strong());
                        if !e.purchased.is_empty() {
                            ui.label(RichText::new(format!("bought {}", e.purchased)).small().color(pal.dim));
                        }
                    });
                    if !e.notes.is_empty() {
                        ui.label(RichText::new(&e.notes).small().color(pal.dim));
                    }
                    ui.horizontal(|ui| {
                        if let Some(fname) = &e.file_name {
                            ui.label(RichText::new(format!("📎 {fname}")).monospace());
                            if ui.button("Save a copy…").clicked() {
                                if let Some(data) = ops::keychain_get(&e.id).and_then(|h| unhex(&h)) {
                                    if let Some(p) = rfd::FileDialog::new().set_file_name(fname).save_file() {
                                        let _ = std::fs::write(p, data);
                                    }
                                }
                            }
                        } else {
                            let shown = self.tools.vault_revealed.get(&e.id).map(|(s, _)| s.clone());
                            ui.label(RichText::new(shown.clone().unwrap_or_else(|| "•••• •••• •••• ••••".into())).monospace());
                            if ui.button("Copy").clicked() {
                                if let Some(s) = ops::keychain_get(&e.id) {
                                    ops::copy_to_clipboard(&s);
                                    self.tools.vault_clip = Some((s, Instant::now()));
                                    self.toast("Copied — the clipboard clears in a minute");
                                }
                            }
                            if shown.is_some() {
                                if ui.button("Hide").clicked() {
                                    self.tools.vault_revealed.remove(&e.id);
                                }
                            } else if ui.button("Reveal").clicked() {
                                if let Some(s) = ops::keychain_get(&e.id) {
                                    self.tools.vault_revealed.insert(e.id.clone(), (s, Instant::now()));
                                }
                            }
                        }
                        if ui.button("Edit").clicked() {
                            self.tools.vault_form = VaultForm {
                                open: true,
                                vendor: e.vendor.clone(),
                                product: e.product.clone(),
                                key: if e.file_name.is_none() { ops::keychain_get(&e.id).unwrap_or_default() } else { String::new() },
                                notes: e.notes.clone(),
                                purchased: e.purchased.clone(),
                                file: None,
                            };
                            ops::keychain_delete(&e.id);
                            self.store.vault.retain(|x| x.id != e.id);
                        }
                        if ui.button(RichText::new("Delete").color(pal.red)).clicked() {
                            ops::keychain_delete(&e.id);
                            self.store.vault.retain(|x| x.id != e.id);
                            self.store.save();
                        }
                    });
                });
            }
        });
        ui.add_space(14.0);
        ui.separator();
        ui.label(RichText::new(format!("Move keys to another {}", ops::words::COMPUTER)).strong());
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.tools.vault_pass).password(true).hint_text("Passphrase").desired_width(200.0));
            if ui.add_enabled(!self.tools.vault_pass.trim().is_empty(), egui::Button::new("Export keys…")).clicked() {
                if let Err(e) = crate::vault::require_user_auth("export your license keys to an encrypted file") {
                    self.modal = Modal::Message(format!("authentication failed: {e}"));
                } else {
                    let items: Vec<crate::vault::ExportItem> = self
                        .store
                        .vault
                        .iter()
                        .filter_map(|e| {
                            let stored = ops::keychain_get(&e.id)?;
                            let (kind, bytes) = match &e.file_name {
                                Some(_) => ("file", unhex(&stored)?),
                                None => ("key", stored.into_bytes()),
                            };
                            Some(crate::vault::ExportItem {
                                vendor: e.vendor.clone(),
                                plugin: e.product.clone(),
                                notes: e.notes.clone(),
                                purchase_date: e.purchased.clone(),
                                added_at: chrono::DateTime::from_timestamp(e.added, 0).map(|d| d.to_rfc3339()).unwrap_or_default(),
                                kind: kind.into(),
                                filename: e.file_name.clone().unwrap_or_default(),
                                origin: String::new(),
                                key_b64: crate::vault::b64(&bytes),
                            })
                        })
                        .collect();
                    let n = items.len();
                    match crate::vault::export(&self.tools.vault_pass, items) {
                        Ok(enc) => {
                            if let Some(p) = rfd::FileDialog::new().set_file_name("PluginHub License Keys.phvault").save_file() {
                                match std::fs::write(p, enc) {
                                    Ok(()) => self.toast(format!("Exported {n} keys")),
                                    Err(e) => self.modal = Modal::Message(format!("could not write the export file: {e}")),
                                }
                            }
                        }
                        Err(e) => self.modal = Modal::Message(e),
                    }
                }
            }
            if ui.add_enabled(!self.tools.vault_pass.trim().is_empty(), egui::Button::new("Import keys…")).clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("PluginHub vault", &["phvault"]).pick_file() {
                    match std::fs::read(p).map_err(|e| e.to_string()).and_then(|b| crate::vault::import(&self.tools.vault_pass, &b)) {
                        Ok(items) => self.tools.vault_import = Some(items.into_iter().map(|k| (k, true)).collect()),
                        Err(e) => self.modal = Modal::Message(e),
                    }
                }
            }
        });
        ui.label(RichText::new("Same file format as PluginHub's passphrase exports: AES-256-GCM with a key from your passphrase (PBKDF2-SHA256, 300,000 rounds). Files made in PluginHub with a passphrase open here too. There's no way to recover a forgotten passphrase.").small().color(pal.dim));
        if let Some(list) = &mut self.tools.vault_import {
            ui.label(RichText::new("Review what to import").strong());
            // a key already in the vault (same vendor, product and secret) is greyed out
            let existing: Vec<(String, String, Vec<u8>)> = self
                .store
                .vault
                .iter()
                .filter_map(|e| {
                    let s = ops::keychain_get(&e.id)?;
                    let b = if e.file_name.is_some() { unhex(&s)? } else { s.into_bytes() };
                    Some((e.vendor.clone(), e.product.clone(), b))
                })
                .collect();
            let here = |k: &crate::vault::ExportItem| existing.iter().any(|(v, p, b)| *v == k.vendor && *p == k.plugin && Some(b.clone()) == k.secret());
            for (k, on) in list.iter_mut() {
                let h = here(k);
                if h {
                    *on = false;
                }
                ui.add_enabled_ui(!h, |ui| {
                    ui.checkbox(on, format!("{} — {}{}{}", k.vendor, k.plugin, if k.is_file() { "  📎" } else { "" }, if h { "  (already here)" } else { "" }));
                });
            }
            let mut done = false;
            ui.horizontal(|ui| {
                if ui.button("Import selected").clicked() {
                    for (k, on) in list.iter() {
                        let Some(bytes) = k.secret() else { continue };
                        if *on && !here(k) {
                            let id = format!("k{}{}", crate::store::now(), self.store.vault.len());
                            let stored = if k.is_file() { hex(&bytes) } else { String::from_utf8_lossy(&bytes).to_string() };
                            if ops::keychain_set(&id, &stored).is_ok() {
                                self.store.vault.push(VaultEntry {
                                    id,
                                    vendor: k.vendor.clone(),
                                    product: k.plugin.clone(),
                                    notes: k.notes.clone(),
                                    purchased: k.purchase_date.clone(),
                                    file_name: if k.is_file() { Some(k.filename.clone()) } else { None },
                                    added: crate::store::now(),
                                });
                            }
                        }
                    }
                    self.store.save();
                    done = true;
                }
                if ui.button("Cancel").clicked() {
                    done = true;
                }
            });
            if done {
                self.tools.vault_import = None;
            }
        }
    }

    fn vault_form(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let vendors: BTreeSet<String> = self.scan.products.iter().map(|p| p.vendor.clone()).collect();
        let products: Vec<String> = self.scan.products.iter().filter(|p| p.vendor == self.tools.vault_form.vendor).map(|p| p.name.clone()).collect();
        egui::Frame::none().fill(pal.card).rounding(8.0).inner_margin(12.0).show(ui, |ui| {
            let f = &mut self.tools.vault_form;
            egui::Grid::new("vf").num_columns(2).spacing([10.0, 6.0]).show(ui, |ui| {
                ui.label("Vendor");
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("vfv").selected_text(if f.vendor.is_empty() { "Pick…" } else { f.vendor.as_str() }).width(200.0).show_ui(ui, |ui| {
                        for v in &vendors {
                            ui.selectable_value(&mut f.vendor, v.clone(), v);
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut f.vendor).hint_text("or type").desired_width(160.0));
                });
                ui.end_row();
                ui.label("Product");
                ui.horizontal(|ui| {
                    egui::ComboBox::from_id_salt("vfp").selected_text(if f.product.is_empty() { "Pick…" } else { f.product.as_str() }).width(200.0).show_ui(ui, |ui| {
                        for p in &products {
                            ui.selectable_value(&mut f.product, p.clone(), p);
                        }
                    });
                    ui.add(egui::TextEdit::singleline(&mut f.product).hint_text("Other… e.g. Everything Bundle").desired_width(200.0));
                });
                ui.end_row();
                ui.label("Key");
                ui.horizontal(|ui| {
                    ui.add_enabled(f.file.is_none(), egui::TextEdit::singleline(&mut f.key).password(true).hint_text("Paste the key").desired_width(260.0));
                    if ui.button("Attach a key file…").clicked() {
                        if let Some(p) = rfd::FileDialog::new().pick_file() {
                            if let Ok(b) = std::fs::read(&p) {
                                if b.len() <= 64 * 1024 {
                                    f.file = Some((p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default(), b));
                                }
                            }
                        }
                    }
                    if let Some((n, _)) = &f.file {
                        ui.label(format!("📎 {n}"));
                    }
                });
                ui.end_row();
                ui.label("Notes");
                ui.add(egui::TextEdit::singleline(&mut f.notes).desired_width(360.0));
                ui.end_row();
                ui.label("Purchased");
                ui.add(egui::TextEdit::singleline(&mut f.purchased).hint_text("optional, e.g. 2025-03-14").desired_width(160.0));
                ui.end_row();
            });
            ui.horizontal(|ui| {
                let ready = !f.vendor.trim().is_empty() && !f.product.trim().is_empty() && (!f.key.is_empty() || f.file.is_some());
                if ui.add_enabled(ready, egui::Button::new("Save key")).clicked() {
                    let id = format!("k{}{}", crate::store::now(), self.store.vault.len());
                    let secret = match &f.file {
                        Some((_, b)) => hex(b),
                        None => f.key.clone(),
                    };
                    match ops::keychain_set(&id, &secret) {
                        Ok(()) => {
                            self.store.vault.push(VaultEntry {
                                id,
                                vendor: f.vendor.trim().to_string(),
                                product: f.product.trim().to_string(),
                                notes: f.notes.clone(),
                                purchased: f.purchased.clone(),
                                file_name: f.file.as_ref().map(|x| x.0.clone()),
                                added: crate::store::now(),
                            });
                            self.tools.vault_vendor = Some(f.vendor.trim().to_string());
                            *f = VaultForm::default();
                            self.store.save();
                        }
                        Err(e) => self.tools.vault_msg = e,
                    }
                }
                if ui.button("Cancel").clicked() {
                    *f = VaultForm::default();
                }
            });
        });
    }

    // ── Install Manager ─────────────────────────────────────────────────────

    fn install_manager(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.label(RichText::new("Plugins with an update pending. When the vendor's installer for one is already in your Downloads, Open installer runs it; otherwise Website takes you to the vendor's download page. PluginHub never signs in anywhere and never modifies a vendor's files.").color(pal.dim));
        ui.add_space(8.0);
        let ready: HashMap<String, PathBuf> = self.install_ready().into_iter().collect();
        let scan = self.scan.clone();
        let items: Vec<_> = scan.products.iter().filter(|p| self.visible(p) && self.counts_for(p, Status::Update)).collect();
        if items.is_empty() {
            ui.label(RichText::new("No pending updates.").color(pal.dim));
        }
        let mut queue = Vec::new();
        egui::Grid::new("im").num_columns(5).striped(true).spacing([18.0, 8.0]).show(ui, |ui| {
            for t in ["PLUGIN", "VENDOR", "INSTALLED → LATEST", "", ""] {
                ui.label(RichText::new(t).small().color(pal.faint));
            }
            ui.end_row();
            for p in items {
                let latest = self.store.latest.get(&p.key).map(|l| l.version.clone()).unwrap_or_default();
                ui.label(&p.name);
                ui.label(RichText::new(&p.vendor).color(pal.dim));
                ui.label(RichText::new(format!("{} → {}", p.version, latest)).color(pal.red));
                if let Some(d) = &p.domain {
                    if ui.button("Website ↗").clicked() {
                        ops::open_url(&format!("https://{d}"));
                    }
                } else {
                    ui.label("");
                }
                if let Some(path) = ready.get(&p.key) {
                    if ui.add(egui::Button::new(RichText::new("Open installer").color(pal.green)).fill(pal.green_bg)).on_hover_text(path.display().to_string()).clicked() {
                        ops::open_path(path);
                    }
                    queue.push(path.clone());
                } else {
                    ui.label("");
                }
                ui.end_row();
            }
        });
        if queue.len() > 1 {
            ui.add_space(8.0);
            if ui.button(format!("Open all {} downloaded installers", queue.len())).clicked() {
                for q in queue {
                    ops::open_path(&q);
                }
            }
        }
        ui.add_space(8.0);
        if ui.link("Remove Old Installers ›").clicked() {
            self.view = View::OldInstallers;
        }
    }

    // ── Remove Old Installers ───────────────────────────────────────────────

    fn old_installers(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.label(RichText::new(format!("Only looks at your Downloads folder, and everything goes to the {} — you can restore any file before emptying it. Your installed plugins, presets and support files are never touched.", ops::words::TRASH)).color(pal.dim));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button("Re-scan Downloads").clicked() {
                self.installers = ops::scan_installers(&self.scan.products);
            }
            if ui.button("Select all").clicked() {
                self.installers.iter_mut().for_each(|i| i.selected = true);
            }
            if ui.button("Select outdated").clicked() {
                self.installers.iter_mut().for_each(|i| i.selected = i.outdated);
            }
            if ui.button("Select none").clicked() {
                self.installers.iter_mut().for_each(|i| i.selected = false);
            }
            egui::ComboBox::from_id_salt("isort").selected_text(["Size", "Date", "Name"][self.inst_sort as usize]).show_ui(ui, |ui| {
                for (i, t) in ["Size", "Date", "Name"].iter().enumerate() {
                    ui.selectable_value(&mut self.inst_sort, i as u8, *t);
                }
            });
        });
        match self.inst_sort {
            1 => self.installers.sort_by_key(|i| std::cmp::Reverse(i.mtime)),
            2 => self.installers.sort_by_key(|i| i.name.to_lowercase()),
            _ => self.installers.sort_by_key(|i| std::cmp::Reverse(i.size)),
        }
        ui.add_space(6.0);
        if self.installers.is_empty() {
            ui.label(RichText::new("No .dmg, .pkg or .zip files in Downloads.").color(pal.dim));
        }
        for i in self.installers.iter_mut() {
            ui.horizontal(|ui| {
                ui.checkbox(&mut i.selected, "");
                ui.vertical(|ui| {
                    ui.label(RichText::new(ellipsize(&i.name, 70)).strong());
                    let mut sub = format!("{} · {}", ops::human_size(i.size), ops::ago(i.mtime));
                    if let Some(m) = &i.matched {
                        sub += &format!(" · {m}");
                    }
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(sub).small().color(pal.dim));
                        if i.outdated {
                            badge(ui, "OUTDATED", pal.gold, pal.gold_bg);
                        }
                    });
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("Reveal").clicked() {
                        ops::reveal(&i.path);
                    }
                });
            });
            ui.separator();
        }
        let sel: Vec<&ops::Installer> = self.installers.iter().filter(|i| i.selected).collect();
        let total: u64 = sel.iter().map(|i| i.size).sum();
        let paths: Vec<PathBuf> = sel.iter().map(|i| i.path.clone()).collect();
        ui.horizontal(|ui| {
            ui.label(RichText::new(format!("{} selected · {}", paths.len(), ops::human_size(total))).strong());
            if ui.add_enabled(!paths.is_empty(), egui::Button::new(RichText::new(format!("Move {} to Trash", paths.len())).color(pal.red)).fill(pal.red_bg)).clicked() {
                match ops::trash(&paths) {
                    Ok(()) => self.toast(format!("Freed {}", ops::human_size(total))),
                    Err(e) => self.modal = Modal::Message(e),
                }
                self.installers = ops::scan_installers(&self.scan.products);
            }
        });
    }

    // ── Share ───────────────────────────────────────────────────────────────

    fn share_rows(&self) -> Vec<(String, String, String, String, String)> {
        let f = &self.tools.share;
        self.scan
            .products
            .iter()
            .filter(|p| !self.store.is_hidden(p) && !f.exclude.contains(&p.vendor) && p.files.iter().any(|x| f.fmt.matches(x.format)))
            .map(|p| {
                let fm: Vec<Format> = p.formats().into_iter().filter(|x| f.fmt.matches(*x)).collect();
                (
                    p.vendor.clone(),
                    p.name.clone(),
                    if f.version { p.version.clone() } else { String::new() },
                    if f.formats { ops::formats_label(&fm) } else { String::new() },
                    if f.date { ops::date(p.mtime) } else { String::new() },
                )
            })
            .collect()
    }

    fn share(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.label(
            RichText::new("Send a complete inventory of your plugins to a collaborator. This saves a file you can send — a web page anyone opens in a browser, a CSV, or text on the clipboard.")
                .color(pal.dim),
        );
        ui.add_space(8.0);
        let vendors: BTreeSet<String> = self.scan.products.iter().map(|p| p.vendor.clone()).collect();
        let f = &mut self.tools.share;
        egui::Grid::new("share").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
            ui.label("Label");
            ui.add(egui::TextEdit::singleline(&mut f.label).hint_text("e.g. Studio Mac").desired_width(280.0));
            ui.end_row();
            ui.label("Format");
            egui::ComboBox::from_id_salt("sfmt")
                .selected_text(match f.fmt {
                    FmtFilter::All => "All formats",
                    x => x.label(),
                })
                .show_ui(ui, |ui| {
                    for x in [FmtFilter::All, FmtFilter::Aax, FmtFilter::Au, FmtFilter::Vst, FmtFilter::Clap] {
                        ui.selectable_value(&mut f.fmt, x, if x == FmtFilter::All { "All formats" } else { x.label() });
                    }
                });
            ui.end_row();
            ui.label("Include");
            ui.horizontal(|ui| {
                ui.checkbox(&mut f.version, "Installed version");
                ui.checkbox(&mut f.formats, "Formats");
                ui.checkbox(&mut f.date, "Install date");
            });
            ui.end_row();
            ui.label("Exclude vendors");
            ui.vertical(|ui| {
                if ui.button(format!("{} excluded {}", f.exclude.len(), if f.show_exclude { "▾" } else { "▸" })).clicked() {
                    f.show_exclude = !f.show_exclude;
                }
                if f.show_exclude {
                    egui::ScrollArea::vertical().id_salt("sx").max_height(200.0).show(ui, |ui| {
                        for v in &vendors {
                            let mut on = f.exclude.contains(v);
                            if ui.checkbox(&mut on, v).changed() {
                                if on {
                                    f.exclude.insert(v.clone());
                                } else {
                                    f.exclude.remove(v);
                                }
                            }
                        }
                    });
                }
            });
            ui.end_row();
        });
        let rows = self.share_rows();
        let label = if self.tools.share.label.trim().is_empty() { "My plugins".to_string() } else { self.tools.share.label.trim().to_string() };
        ui.add_space(8.0);
        ui.label(RichText::new(format!("{} plugins will be listed", rows.len())).strong());
        ui.horizontal(|ui| {
            if ui.button("Save as web page…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{label}.html")).save_file() {
                    let _ = std::fs::write(p, share_html(&label, &rows));
                    self.toast("Saved");
                }
            }
            if ui.button("Export CSV…").clicked() {
                if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{label}.csv")).save_file() {
                    let mut s = String::from("Vendor,Plugin,Version,Formats,Installed\n");
                    for r in &rows {
                        s += &format!("{},{},{},{},{}\n", ops::csv_field(&r.0), ops::csv_field(&r.1), ops::csv_field(&r.2), r.3, r.4);
                    }
                    let _ = std::fs::write(p, s);
                    self.toast("Saved");
                }
            }
            if ui.button("Copy for Google Sheets").clicked() {
                let mut s = String::from("Vendor\tPlugin\tVersion\tFormats\tInstalled\n");
                for r in &rows {
                    s += &format!("{}\t{}\t{}\t{}\t{}\n", r.0, r.1, r.2, r.3, r.4);
                }
                ops::copy_to_clipboard(&s);
                self.toast("Copied");
            }
        });
    }

    // ── Compare ─────────────────────────────────────────────────────────────

    fn my_profile(&self) -> Profile {
        let host = ops::computer_name();
        Profile {
            label: if host.is_empty() { format!("This {}", ops::words::COMPUTER) } else { host },
            created: crate::store::now(),
            plugins: self
                .scan
                .products
                .iter()
                .map(|p| ProfileItem { vendor: p.vendor.clone(), name: p.name.clone(), version: p.version.clone(), formats: p.formats().iter().map(|f| f.label().to_string()).collect() })
                .collect(),
        }
    }

    fn compare(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.label(RichText::new(format!("Compare your plugin lineup with another computer. Save this {c}'s profile, open PluginHub on the other computer and choose Open other computer's profile with that file. Profiles work across macOS, Windows and Linux.", c = ops::words::COMPUTER)).color(pal.dim));
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            if ui.button(format!("Save this {}'s profile…", ops::words::COMPUTER)).clicked() {
                let prof = self.my_profile();
                if let Some(p) = rfd::FileDialog::new().set_file_name(format!("{}.phprofile", prof.label)).save_file() {
                    let _ = std::fs::write(p, serde_json::to_string_pretty(&prof).unwrap_or_default());
                    self.toast("Profile saved");
                }
            }
            if ui.button("Open other computer's profile…").clicked() {
                if let Some(p) = rfd::FileDialog::new().add_filter("PluginHub profile", &["phprofile", "json"]).pick_file() {
                    match std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str::<Profile>(&s).ok()) {
                        Some(pr) => self.tools.other = Some(pr),
                        None => self.modal = Modal::Message("That isn't a PluginHub profile.".into()),
                    }
                }
            }
        });
        let Some(other) = self.tools.other.clone() else { return };
        let mine = self.my_profile();
        let fmt = self.tools.cmp_fmt;
        let fmt_ok = |fs: &Vec<String>| fmt == FmtFilter::All || fs.iter().any(|f| Format::ALL.iter().any(|x| x.label() == f && fmt.matches(*x)));
        let key = |i: &ProfileItem| format!("{}|{}", compact(&i.vendor), compact(&i.name));
        let om: HashMap<String, &ProfileItem> = other.plugins.iter().filter(|i| fmt_ok(&i.formats)).map(|i| (key(i), i)).collect();
        let mm: HashMap<String, &ProfileItem> = mine.plugins.iter().filter(|i| fmt_ok(&i.formats)).map(|i| (key(i), i)).collect();
        let mut buckets: [Vec<(String, String, String, String, bool)>; 5] = Default::default();
        for (k, a) in &mm {
            match om.get(k) {
                Some(b) => {
                    let mut fa = a.formats.clone();
                    let mut fb = b.formats.clone();
                    fa.sort();
                    fb.sort();
                    if a.version != b.version && (ver_behind(&a.version, &b.version) || ver_behind(&b.version, &a.version)) {
                        buckets[1].push((a.vendor.clone(), a.name.clone(), a.version.clone(), b.version.clone(), ver_behind(&a.version, &b.version)));
                    } else if fa != fb {
                        buckets[4].push((a.vendor.clone(), a.name.clone(), fa.join(" "), fb.join(" "), false));
                    } else {
                        buckets[0].push((a.vendor.clone(), a.name.clone(), a.version.clone(), b.version.clone(), false));
                    }
                }
                None => buckets[2].push((a.vendor.clone(), a.name.clone(), a.version.clone(), String::new(), false)),
            }
        }
        for (k, b) in &om {
            if !mm.contains_key(k) {
                buckets[3].push((b.vendor.clone(), b.name.clone(), String::new(), b.version.clone(), false));
            }
        }
        for b in buckets.iter_mut() {
            b.sort_by(|x, y| x.0.to_lowercase().cmp(&y.0.to_lowercase()).then(x.1.cmp(&y.1)));
        }
        ui.add_space(8.0);
        ui.label(RichText::new(format!("This {} ↔ {} (profile from {})", ops::words::COMPUTER, other.label, ops::date(other.created))).strong());
        ui.horizontal(|ui| {
            let only_here = format!("Only on this {}", ops::words::COMPUTER);
            for (i, t) in ["In sync", "Version diverged", only_here.as_str(), "Only on the other computer", "Format mismatch"].iter().enumerate() {
                if ui.selectable_label(self.tools.cmp_bucket == i, format!("{t}  {}", buckets[i].len())).clicked() {
                    self.tools.cmp_bucket = i;
                }
            }
            egui::ComboBox::from_id_salt("cf").selected_text(self.tools.cmp_fmt.label()).show_ui(ui, |ui| {
                for x in [FmtFilter::All, FmtFilter::Aax, FmtFilter::Au, FmtFilter::Vst, FmtFilter::Clap] {
                    ui.selectable_value(&mut self.tools.cmp_fmt, x, x.label());
                }
            });
        });
        ui.separator();
        let b = self.tools.cmp_bucket;
        egui::Grid::new("cmp").num_columns(4).striped(true).spacing([20.0, 6.0]).show(ui, |ui| {
            for t in ["VENDOR", "PLUGIN", "THIS MAC", "OTHER MAC"] {
                ui.label(RichText::new(t).small().color(pal.faint));
            }
            ui.end_row();
            for (v, n, a, o, mine_older) in &buckets[b] {
                ui.label(v);
                ui.label(n);
                let (ca, co) = if b == 1 {
                    if *mine_older {
                        (pal.dim, pal.green)
                    } else {
                        (pal.green, pal.dim)
                    }
                } else {
                    (pal.text, pal.text)
                };
                ui.label(RichText::new(a).color(ca));
                ui.horizontal(|ui| {
                    ui.label(RichText::new(o).color(co));
                    if b == 1 && *mine_older {
                        if let Some(p) = self.scan.products.iter().find(|p| &p.vendor == v && &p.name == n) {
                            if let Some(d) = &p.domain {
                                if ui.small_button("Update mine ↗").clicked() {
                                    ops::open_url(&format!("https://{d}"));
                                }
                            }
                        }
                    }
                });
                ui.end_row();
            }
        });
    }

    // ── Duplicates ──────────────────────────────────────────────────────────

    fn duplicates(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let groups = self.duplicate_groups();
        ui.horizontal(|ui| {
            ui.label("Format");
            for x in [FmtFilter::All, FmtFilter::Aax, FmtFilter::Au, FmtFilter::Vst, FmtFilter::Clap] {
                ui.selectable_value(&mut self.tools.dup_fmt, x, x.label());
            }
            ui.separator();
            ui.label("Show");
            for (i, t) in ["All locations", "Active folders only", "(Unused) only"].iter().enumerate() {
                ui.selectable_value(&mut self.tools.dup_loc, i as u8, *t);
            }
            ui.separator();
            ui.checkbox(&mut self.store.settings.dup_alerts, "Show duplicate alerts on dashboard");
        });
        ui.add_space(6.0);
        if groups.is_empty() {
            ui.label(RichText::new("No duplicate plugins found.").color(pal.dim));
            return;
        }
        let mut unused_paths = Vec::new();
        let mut op: Option<(FileOp, PathBuf)> = None;
        for g in &groups {
            if !self.tools.dup_fmt.matches(g[0].format) {
                continue;
            }
            let rows: Vec<&PluginFile> = g
                .iter()
                .filter(|f| match self.tools.dup_loc {
                    1 => !f.unused,
                    2 => f.unused,
                    _ => true,
                })
                .collect();
            if rows.is_empty() {
                continue;
            }
            egui::Frame::none().fill(pal.card).rounding(8.0).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&g[0].name).strong().size(15.0));
                    let (fg, bg) = pal.fmt(g[0].format);
                    badge(ui, g[0].format.label(), fg, bg);
                    ui.label(RichText::new(format!("{} copies", g.len())).color(pal.dim));
                });
                for f in rows {
                    if f.unused {
                        unused_paths.push(f.path.clone());
                    }
                    let size = *self.tools.sizes.entry(f.path.clone()).or_insert_with(|| ops::dir_size(&f.path));
                    ui.horizontal(|ui| {
                        if f.unused {
                            badge(ui, "UNUSED", pal.gold, pal.gold_bg);
                        } else {
                            badge(ui, "ACTIVE", pal.green, pal.green_bg);
                        }
                        ui.label(RichText::new(crate::app::short_path(&f.path)).monospace().size(12.0));
                        ui.label(RichText::new(format!("v{} · {} · {}", f.version, ops::human_size(size), ops::date(f.mtime))).color(pal.dim));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(egui::Button::new(RichText::new("Move to Trash").color(pal.red)).fill(pal.red_bg)).clicked() {
                                op = Some((FileOp::Trash, f.path.clone()));
                            }
                            if !f.unused && ui.add(egui::Button::new(RichText::new("Move to Unused").color(pal.gold)).fill(pal.gold_bg)).clicked() {
                                op = Some((FileOp::Move, f.path.clone()));
                            }
                            if ui.button("Reveal").clicked() {
                                ops::reveal(&f.path);
                            }
                        });
                    });
                }
            });
            ui.add_space(6.0);
        }
        if !unused_paths.is_empty() && ui.add(egui::Button::new(RichText::new(format!("Remove all {} from (Unused) → Trash", unused_paths.len())).color(pal.red)).fill(pal.red_bg)).clicked() {
            self.pending_files = Some((FileOp::Trash, unused_paths));
        }
        if let Some((o, p)) = op {
            self.pending_files = Some((o, vec![p]));
        }
    }

    // ── Restore ─────────────────────────────────────────────────────────────

    fn restore_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let unused = self.scan.unused.clone();
        if unused.is_empty() {
            ui.label(RichText::new("Nothing is parked in an (Unused) folder.").color(pal.dim));
            return;
        }
        ui.horizontal(|ui| {
            if ui.button("SELECT ALL").clicked() {
                self.tools.restore_sel = unused.iter().map(|f| f.path.clone()).collect();
            }
            for (lab, fmts) in [("ALL AAX", vec![Format::Aax]), ("ALL AU", vec![Format::Au]), ("ALL VST", vec![Format::Vst3, Format::Vst2]), ("ALL CLAP", vec![Format::Clap])] {
                let (fg, bg) = pal.fmt(fmts[0]);
                if ui.add(egui::Button::new(RichText::new(lab).color(fg)).fill(bg)).clicked() {
                    if !ui.input(|i| i.modifiers.shift) {
                        self.tools.restore_sel.clear();
                    }
                    self.tools.restore_sel.extend(unused.iter().filter(|f| fmts.contains(&f.format)).map(|f| f.path.clone()));
                }
            }
            if ui.button("Clear").clicked() {
                self.tools.restore_sel.clear();
            }
        });
        let mut by_name: BTreeMap<(String, String), Vec<PluginFile>> = BTreeMap::new();
        for f in unused {
            by_name.entry((f.vendor.clone(), crate::scanner::compact(&f.name))).or_default().push(f);
        }
        for ((vendor, _), fs) in by_name {
            ui.horizontal(|ui| {
                ui.label(RichText::new(&fs[0].name).strong());
                ui.label(RichText::new(&vendor).color(pal.dim));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    for f in fs.iter().rev() {
                        let mut on = self.tools.restore_sel.contains(&f.path);
                        if ui.checkbox(&mut on, f.format.label()).on_hover_text(f.path.display().to_string()).changed() {
                            if on {
                                self.tools.restore_sel.insert(f.path.clone());
                            } else {
                                self.tools.restore_sel.remove(&f.path);
                            }
                        }
                    }
                });
            });
        }
        ui.add_space(8.0);
        let n = self.tools.restore_sel.len();
        if ui.add_enabled(n > 0, egui::Button::new(RichText::new(format!("Restore {n}")).color(pal.green)).fill(pal.green_bg)).clicked() {
            let sel: Vec<PathBuf> = std::mem::take(&mut self.tools.restore_sel).into_iter().collect();
            self.restore(sel);
        }
    }

    // ── Settings ────────────────────────────────────────────────────────────

    fn settings(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.label(RichText::new("General").strong().size(15.0));
        ui.checkbox(&mut self.store.settings.show_snoozed, "Show snoozed plugins");
        ui.checkbox(&mut self.store.settings.dup_alerts, "Show duplicate alerts on dashboard");
        ui.checkbox(&mut self.store.settings.show_paid, "Show paid upgrades");
        ui.horizontal(|ui| {
            ui.label("Appearance");
            ui.selectable_value(&mut self.store.settings.dark, true, "Dark");
            ui.selectable_value(&mut self.store.settings.dark, false, "Light");
        });
        ui.add_space(14.0);
        ui.label(RichText::new("Custom Install Paths").strong().size(15.0));
        ui.label(
            RichText::new("Extra plugin folders per format, on top of the defaults — the default location is always still scanned. Each folder gets its own (Unused) folder beside it.").color(pal.dim),
        );
        let mut changed = false;
        for &f in Format::native() {
            ui.add_space(6.0);
            ui.label(RichText::new(f.label()).strong());
            for d in f.default_dirs() {
                ui.label(RichText::new(format!("  {}  (default)", crate::app::short_path(&d))).color(pal.dim));
            }
            let list = self.store.settings.custom_paths.entry(f.key().to_string()).or_default();
            let mut rm = None;
            for (i, d) in list.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(format!("  {d}"));
                    if ui.small_button("Remove").clicked() {
                        rm = Some(i);
                    }
                });
            }
            if let Some(i) = rm {
                list.remove(i);
                changed = true;
            }
            ui.horizontal(|ui| {
                if ui.button(if list.is_empty() { "Add a folder…" } else { "Add another folder…" }).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        let s = p.display().to_string();
                        if !list.contains(&s) {
                            list.push(s);
                            changed = true;
                        }
                    }
                }
                if !list.is_empty() && ui.button("Reset to default").clicked() {
                    list.clear();
                    changed = true;
                }
                if f == Format::Aax {
                    ui.label(RichText::new("Pro Tools only loads AAX plugins from the default location.").small().color(pal.gold));
                }
            });
        }
        if changed {
            self.store.save();
            self.refresh();
        }
        ui.add_space(14.0);
        ui.label(RichText::new("Data").strong().size(15.0));
        ui.horizontal(|ui| {
            if ui.button("Open data folder").clicked() {
                ops::open_path(&crate::store::data_dir());
            }
            if ui.add(egui::Button::new(RichText::new("Reset PluginHub…").color(pal.red))).clicked() {
                self.modal = Modal::ResetConfirm(0);
            }
        });
        self.store.save();
        let _ = Color32::TRANSPARENT;
    }
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn share_html(label: &str, rows: &[(String, String, String, String, String)]) -> String {
    let mut by: BTreeMap<String, Vec<&(String, String, String, String, String)>> = BTreeMap::new();
    for r in rows {
        by.entry(r.0.clone()).or_default().push(r);
    }
    let mut body = String::new();
    for (v, rs) in by {
        body += &format!("<section><h2>{} <span>{}</span></h2><table>", html_escape(&v), rs.len());
        for r in rs {
            body += &format!("<tr><td>{}</td><td class=v>{}</td><td class=f>{}</td><td class=d>{}</td></tr>", html_escape(&r.1), html_escape(&r.2), html_escape(&r.3), html_escape(&r.4));
        }
        body += "</table></section>";
    }
    format!(
        "<!doctype html><meta charset=utf-8><title>{t}</title><style>body{{background:#1d1e22;color:#ececee;font:14px -apple-system,Helvetica,sans-serif;max-width:900px;margin:40px auto;padding:0 20px}}h1{{font-size:24px}}section{{background:#26272c;border-radius:10px;padding:12px 16px;margin:12px 0}}h2{{font-size:16px;margin:4px 0 8px}}h2 span{{color:#9a9ca3;font-weight:normal}}table{{width:100%;border-collapse:collapse}}td{{padding:4px 0}}.v{{color:#9a9ca3}}.f{{color:#a9a1f5}}.d{{color:#6c6e76;text-align:right}}</style><h1>{t}</h1><p style=color:#9a9ca3>{n} plugins · shared {d}</p>{body}",
        t = html_escape(label),
        n = rows.len(),
        d = ops::date(crate::store::now())
    )
}
