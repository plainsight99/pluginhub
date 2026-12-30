//! App shell: the `App` state, the sidebar and top bar, modals, the action queue
//! (`Action`) that every view pushes to, the colour palette and font setup.
//! The main content area is drawn by `views.rs` (plugin lists) and `tools.rs` (tool pages).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align, Color32, Key, Layout, RichText, Rounding, Stroke, Vec2};

use crate::ops;
use crate::scanner::{self, Format, Product, ScanResult};
use crate::store::{FmtFilter, Latest, Layout as ViewLayout, SortMode, Status, Store};

pub const APP_VERSION: &str = "v2.0";
/// How long the "recently moved" chip stays visible
pub const RECENTLY_MOVED_TTL_MS: u64 = 20 * 1000;

pub const CATEGORIES: [(&str, [u8; 3]); 11] = [
    ("EQ & Filter", [0x4f, 0xa3, 0xff]),
    ("Dynamics", [0xff, 0x6b, 0x6b]),
    ("Pitch & Modulation", [0xc4, 0x8b, 0xff]),
    ("Reverb", [0x7b, 0xd7, 0xc8]),
    ("Delay", [0x5f, 0xd3, 0x8d]),
    ("Distortion & Amps", [0xff, 0x9f, 0x43]),
    ("Utility & Metering", [0xb8, 0xc1, 0xcc]),
    ("Imaging", [0x48, 0xc6, 0xef]),
    ("Instruments & MIDI", [0xa3, 0xe6, 0x35]),
    ("Restoration", [0x9a, 0xa5, 0xb1]),
    ("Channel Strips & Multi-FX", [0xf7, 0x8f, 0xb3]),
];

pub const TAG_COLORS: [[u8; 3]; 8] = [[0xf5, 0xb9, 0x4a], [0x4f, 0xa3, 0xff], [0x5f, 0xd3, 0x8d], [0xff, 0x6b, 0x6b], [0xc4, 0x8b, 0xff], [0x48, 0xc6, 0xef], [0xf7, 0x8f, 0xb3], [0xb8, 0xc1, 0xcc]];

#[derive(Clone, Copy)]
pub struct Pal {
    pub bg: Color32,
    pub side: Color32,
    pub card: Color32,
    pub card2: Color32,
    pub line: Color32,
    pub text: Color32,
    pub dim: Color32,
    pub faint: Color32,
    pub red: Color32,
    pub red_bg: Color32,
    pub green: Color32,
    pub green_bg: Color32,
    pub gold: Color32,
    pub gold_bg: Color32,
    pub blue: Color32,
    pub accent: Color32,
    pub accent_bg: Color32,
}

impl Pal {
    pub fn get(dark: bool) -> Pal {
        if dark {
            Pal {
                bg: Color32::from_rgb(0x1d, 0x1e, 0x22),
                side: Color32::from_rgb(0x19, 0x1a, 0x1d),
                card: Color32::from_rgb(0x26, 0x27, 0x2c),
                card2: Color32::from_rgb(0x2e, 0x2f, 0x35),
                line: Color32::from_rgb(0x36, 0x37, 0x3d),
                text: Color32::from_rgb(0xec, 0xec, 0xee),
                dim: Color32::from_rgb(0x9a, 0x9c, 0xa3),
                faint: Color32::from_rgb(0x6c, 0x6e, 0x76),
                red: Color32::from_rgb(0xf2, 0x6d, 0x6a),
                red_bg: Color32::from_rgb(0x4a, 0x26, 0x28),
                green: Color32::from_rgb(0x5f, 0xd3, 0x8d),
                green_bg: Color32::from_rgb(0x1f, 0x3a, 0x2c),
                gold: Color32::from_rgb(0xd8, 0xa8, 0x5a),
                gold_bg: Color32::from_rgb(0x4a, 0x3d, 0x1c),
                blue: Color32::from_rgb(0x6a, 0xa8, 0xff),
                accent: Color32::from_rgb(0xa9, 0xa1, 0xf5),
                accent_bg: Color32::from_rgb(0x34, 0x32, 0x5e),
            }
        } else {
            Pal {
                bg: Color32::from_rgb(0xf2, 0xf2, 0xf2),
                side: Color32::from_rgb(0xe8, 0xe8, 0xea),
                card: Color32::from_rgb(0xff, 0xff, 0xff),
                card2: Color32::from_rgb(0xf0, 0xf0, 0xf3),
                line: Color32::from_rgb(0xdc, 0xdc, 0xe0),
                text: Color32::from_rgb(0x16, 0x16, 0x1a),
                dim: Color32::from_rgb(0x5c, 0x5e, 0x66),
                faint: Color32::from_rgb(0x8c, 0x8e, 0x96),
                red: Color32::from_rgb(0xc0, 0x39, 0x2b),
                red_bg: Color32::from_rgb(0xfb, 0xe3, 0xe1),
                green: Color32::from_rgb(0x16, 0x8a, 0x4a),
                green_bg: Color32::from_rgb(0xdc, 0xf3, 0xe5),
                gold: Color32::from_rgb(0x8a, 0x5c, 0x08),
                gold_bg: Color32::from_rgb(0xf8, 0xec, 0xcf),
                blue: Color32::from_rgb(0x1f, 0x5f, 0xc8),
                accent: Color32::from_rgb(0x42, 0x36, 0xa2),
                accent_bg: Color32::from_rgb(0xe4, 0xe1, 0xfa),
            }
        }
    }
    pub fn status(&self, s: Status) -> Color32 {
        match s {
            Status::Update => self.red,
            Status::UpToDate => self.green,
            Status::Manual => self.gold,
            Status::Unchecked => self.faint,
        }
    }
    pub fn fmt(&self, f: Format) -> (Color32, Color32) {
        match f {
            Format::Aax => (Color32::from_rgb(0xa9, 0xa1, 0xf5), Color32::from_rgb(0x34, 0x32, 0x5e)),
            Format::Au => (Color32::from_rgb(0x6d, 0xd8, 0x97), Color32::from_rgb(0x1f, 0x3d, 0x2c)),
            Format::Vst3 | Format::Vst2 => (Color32::from_rgb(0xf5, 0xa4, 0x62), Color32::from_rgb(0x45, 0x2e, 0x1a)),
            Format::Clap => (Color32::from_rgb(0xf4, 0x8f, 0xb8), Color32::from_rgb(0x45, 0x22, 0x33)),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Pinned,
    Status(Status),
    AllPlugins,
    Hidden,
    TagManager,
    Batch,
    Vault,
    InstallManager,
    OldInstallers,
    Share,
    Compare,
    Duplicates,
    Restore,
    Settings,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FileOp {
    Move,
    Trash,
}

pub enum Modal {
    None,
    SetLatest { key: String, name: String, installed: String, version: String, paid: bool },
    SnoozeDate { key: String, text: String },
    Manage { vendor_key: String },
    ChooseHide { vendor_key: String, sel: BTreeSet<String> },
    Files { op: FileOp, title: String, items: Vec<(String, Vec<(PathBuf, Format, bool)>)> },
    ExportMarked,
    Message(String),
    ResetConfirm(u8),
    NewTag(String),
}

pub enum Action {
    Mark(String),
    Unmark(String),
    Snooze(String, Option<i64>),
    SnoozeDate(String),
    Unsnooze(String),
    ToggleShowSnoozed,
    SetLatest(String),
    ClearLatest(String),
    Reveal(String),
    FilesFor(FileOp, Vec<String>),
    Vault(String),
    FavProduct(String),
    FavVendor(String),
    Category(String, String),
    ToggleTag(usize, String),
    HideVendor(String),
    HideProduct(String),
    Manage(String),
    Open(String),
}

pub struct App {
    pub store: Store,
    pub scan: Arc<ScanResult>,
    pub by_key: Arc<HashMap<String, usize>>,
    pub scanning: Option<Receiver<ScanResult>>,
    pub view: View,
    pub search: String,
    pub focus_search: bool,
    pub cat_sel: BTreeSet<String>,
    pub tag_sel: BTreeSet<String>,
    pub expanded: HashSet<String>,
    pub ledger_open: HashSet<String>,
    pub ledger_sort: (u8, bool),
    pub modal: Modal,
    pub modal_next: Option<Modal>,
    pub pending_files: Option<(FileOp, Vec<PathBuf>)>,
    pub actions: Vec<Action>,
    pub toast: Option<(String, Instant)>,
    pub recently_moved: Option<(Vec<(PathBuf, PathBuf)>, Instant)>,
    pub intel_only_filter: bool,
    pub installers: Vec<ops::Installer>,
    pub inst_sort: u8,
    pub tools: crate::tools::ToolState,
    pub cat_open: bool,
    pub screenshot: Option<PathBuf>,
    pub frame: u32,
    pub shot_requested: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext, screenshot: Option<PathBuf>) -> App {
        install_fonts(&cc.egui_ctx);
        let store = Store::load();
        let mut app = App {
            store,
            scan: Arc::new(ScanResult::default()),
            by_key: Arc::new(HashMap::new()),
            scanning: None,
            view: View::Status(Status::Update),
            search: String::new(),
            focus_search: false,
            cat_sel: BTreeSet::new(),
            tag_sel: BTreeSet::new(),
            expanded: HashSet::new(),
            ledger_open: HashSet::new(),
            ledger_sort: (0, false),
            modal: Modal::None,
            modal_next: None,
            pending_files: None,
            actions: Vec::new(),
            toast: None,
            recently_moved: None,
            intel_only_filter: false,
            installers: Vec::new(),
            inst_sort: 0,
            tools: Default::default(),
            cat_open: true,
            screenshot,
            frame: 0,
            shot_requested: false,
        };
        if app.screenshot.is_some() {
            // a deterministic first look: run the scan synchronously
            let r = scanner::scan(&app.store.settings.custom_paths.clone().into_iter().collect());
            app.apply_scan(r);
        } else {
            app.refresh();
        }
        app
    }

    pub fn pal(&self) -> Pal {
        Pal::get(self.store.settings.dark)
    }

    pub fn refresh(&mut self) {
        if self.scanning.is_some() {
            return;
        }
        let (tx, rx) = channel();
        let custom = self.store.settings.custom_paths.clone().into_iter().collect();
        std::thread::spawn(move || {
            let _ = tx.send(scanner::scan(&custom));
        });
        self.scanning = Some(rx);
    }

    pub fn apply_scan(&mut self, r: ScanResult) {
        let first = self.store.last_scan.is_none() || self.scan.products.is_empty();
        let mut m = HashMap::new();
        for (i, p) in r.products.iter().enumerate() {
            m.insert(p.key.clone(), i);
        }
        self.by_key = Arc::new(m);
        self.installers = ops::scan_installers(&r.products);
        self.scan = Arc::new(r);
        self.store.last_scan = Some(crate::store::now());
        self.store.save();
        if first && self.view == View::Status(Status::Update) && self.count(Status::Update) == 0 {
            self.view = View::Status(Status::Manual);
        }
    }

    pub fn product(&self, key: &str) -> Option<&Product> {
        self.by_key.get(key).map(|&i| &self.scan.products[i])
    }

    pub fn toast(&mut self, s: impl Into<String>) {
        self.toast = Some((s.into(), Instant::now()));
    }

    // ── filtering ───────────────────────────────────────────────────────────

    pub fn fmt_ok(&self, p: &Product) -> bool {
        let f = self.store.settings.fmt;
        p.files.iter().any(|x| f.matches(x.format))
    }

    pub fn search_ok(&self, p: &Product) -> bool {
        if self.search.trim().is_empty() {
            return true;
        }
        let q = self.search.to_lowercase();
        p.name.to_lowercase().contains(&q) || p.vendor.to_lowercase().contains(&q) || self.store.category(p).to_lowercase().contains(&q)
    }

    pub fn tags_ok(&self, p: &Product) -> bool {
        if self.tag_sel.is_empty() {
            return true;
        }
        self.store.tags.iter().any(|t| self.tag_sel.contains(&t.name) && t.members.contains(&p.key))
    }

    pub fn cats_ok(&self, p: &Product) -> bool {
        self.cat_sel.is_empty() || self.cat_sel.contains(&self.store.category(p))
    }

    /// Visible on the dashboard (everything except the status split).
    pub fn visible(&self, p: &Product) -> bool {
        !self.store.is_hidden(p) && self.fmt_ok(p) && self.search_ok(p) && self.tags_ok(p) && self.cats_ok(p)
    }

    /// Does this product count toward a status number?
    pub fn counts_for(&self, p: &Product, s: Status) -> bool {
        let st = self.store.status(p);
        if st != s {
            return false;
        }
        if s == Status::Update {
            if self.store.is_snoozed(&p.key) {
                return false;
            }
            if !self.store.settings.show_paid && self.store.is_paid(p) {
                return false;
            }
        }
        true
    }

    pub fn count(&self, s: Status) -> usize {
        self.scan.products.iter().filter(|p| self.visible(p) && self.counts_for(p, s)).count()
    }

    pub fn sorted_vendors(&self, items: Vec<&Product>) -> Vec<(String, Vec<Product>)> {
        let mut groups: Vec<(String, Vec<Product>)> = Vec::new();
        let mut idx: HashMap<String, usize> = HashMap::new();
        for p in items {
            match idx.get(&p.vendor_key) {
                Some(&i) => groups[i].1.push(p.clone()),
                None => {
                    idx.insert(p.vendor_key.clone(), groups.len());
                    groups.push((p.vendor.clone(), vec![p.clone()]));
                }
            }
        }
        match self.store.settings.sort {
            SortMode::AZ => groups.sort_by_key(|a| a.0.to_lowercase()),
            SortMode::Newest => groups.sort_by_key(|g| std::cmp::Reverse(g.1.iter().map(|p| p.mtime).max().unwrap_or(0))),
            SortMode::Oldest => groups.sort_by_key(|g| g.1.iter().map(|p| p.mtime).max().unwrap_or(0)),
        }
        groups
    }

    // ── actions ────────────────────────────────────────────────────────────

    pub fn run_actions(&mut self) {
        let acts: Vec<Action> = std::mem::take(&mut self.actions);
        if acts.is_empty() {
            return;
        }
        for a in acts {
            match a {
                Action::Mark(k) => {
                    if let Some(p) = self.product(&k).cloned() {
                        self.store.mark(&p);
                        self.toast(format!("{} marked up to date", p.name));
                    }
                }
                Action::Unmark(k) => {
                    self.store.marks.remove(&k);
                }
                Action::Snooze(k, until) => {
                    self.store.snooze(&k, until);
                    self.toast("Update snoozed");
                }
                Action::SnoozeDate(k) => {
                    let d = chrono::Local::now() + chrono::Duration::days(14);
                    self.modal = Modal::SnoozeDate { key: k, text: d.format("%Y-%m-%d").to_string() };
                }
                Action::Unsnooze(k) => {
                    self.store.snoozes.remove(&k);
                }
                Action::ToggleShowSnoozed => self.store.settings.show_snoozed = !self.store.settings.show_snoozed,
                Action::SetLatest(k) => {
                    if let Some(p) = self.product(&k).cloned() {
                        let l = self.store.latest.get(&k).cloned().unwrap_or_default();
                        self.modal = Modal::SetLatest { key: k, name: p.name.clone(), installed: p.version.clone(), version: l.version, paid: l.paid };
                    }
                }
                Action::ClearLatest(k) => {
                    self.store.latest.remove(&k);
                    self.store.marks.remove(&k);
                }
                Action::Reveal(k) => {
                    if let Some(p) = self.product(&k) {
                        let f = self.store.settings.fmt;
                        let files: Vec<PathBuf> = p.files.iter().filter(|x| f.matches(x.format)).map(|x| x.path.clone()).collect();
                        let files = if files.is_empty() { p.files.iter().map(|x| x.path.clone()).collect() } else { files };
                        for path in files.iter().take(6) {
                            ops::reveal(path);
                        }
                    }
                }
                Action::FilesFor(op, keys) => {
                    let mut items = Vec::new();
                    for k in &keys {
                        if let Some(p) = self.product(k) {
                            let f = self.store.settings.fmt;
                            items.push((p.name.clone(), p.files.iter().map(|x| (x.path.clone(), x.format, keys.len() == 1 || f.matches(x.format))).collect()));
                        }
                    }
                    let title = match op {
                        FileOp::Move => "Move to Unused",
                        FileOp::Trash => "Uninstall (Move to Trash)",
                    };
                    self.modal = Modal::Files { op, title: title.into(), items };
                }
                Action::Vault(vendor) => {
                    self.tools.vault_vendor = Some(vendor);
                    self.view = View::Vault;
                }
                Action::FavProduct(k) => {
                    if !self.store.fav_products.remove(&k) {
                        self.store.fav_products.insert(k);
                    }
                }
                Action::FavVendor(v) => {
                    if !self.store.fav_vendors.remove(&v) {
                        self.store.fav_vendors.insert(v);
                    }
                }
                Action::Category(k, c) => {
                    self.store.cat_override.insert(k, c);
                }
                Action::ToggleTag(i, k) => {
                    if let Some(t) = self.store.tags.get_mut(i) {
                        if !t.members.remove(&k) {
                            t.members.insert(k);
                        }
                    }
                }
                Action::HideVendor(v) => {
                    self.store.hidden_vendors.insert(v);
                    self.modal = Modal::None;
                    self.toast("Vendor hidden — see Hidden in the sidebar to undo");
                }
                Action::HideProduct(k) => {
                    self.store.hidden_products.insert(k);
                }
                Action::Manage(v) => self.modal = Modal::Manage { vendor_key: v },
                Action::Open(u) => ops::open_url(&u),
            }
        }
        self.store.save();
    }

    pub fn do_file_op(&mut self, op: FileOp, paths: Vec<PathBuf>) {
        if paths.is_empty() {
            return;
        }
        let roots = self.scan.roots.clone();
        match op {
            FileOp::Move => {
                let pairs: Vec<(PathBuf, PathBuf)> = paths
                    .iter()
                    .map(|p| {
                        let root = roots.iter().filter(|(_, r)| p.starts_with(r)).map(|(_, r)| r.clone()).max_by_key(|r| r.as_os_str().len()).unwrap_or_else(|| p.parent().unwrap().to_path_buf());
                        (p.clone(), ops::unused_target(p, &root))
                    })
                    .collect();
                match ops::move_many(&pairs) {
                    Ok(n) => {
                        let moved = pairs.iter().map(|(s, d)| (d.join(s.file_name().unwrap_or_default()), s.parent().unwrap().to_path_buf())).collect();
                        self.recently_moved = Some((moved, Instant::now()));
                        self.toast(format!("Moved {n} file(s) to (Unused)"));
                    }
                    Err(e) => self.modal = Modal::Message(format!("Nothing was moved: {e}")),
                }
            }
            FileOp::Trash => match ops::trash(&paths) {
                Ok(()) => self.toast(format!("Moved {} file(s) to the Trash", paths.len())),
                Err(e) => self.modal = Modal::Message(format!("Couldn't move to the Trash: {e}")),
            },
        }
        self.refresh();
    }

    pub fn restore(&mut self, paths: Vec<PathBuf>) {
        let unused = self.scan.unused.clone();
        let pairs: Vec<(PathBuf, PathBuf)> = paths
            .iter()
            .map(|p| {
                let root = unused.iter().find(|f| &f.path == p).map(|f| f.root.clone()).unwrap_or_else(|| p.parent().unwrap().to_path_buf());
                (p.clone(), ops::restore_target(p, &root))
            })
            .collect();
        match ops::move_many(&pairs) {
            Ok(n) => self.toast(format!("Restored {n} file(s)")),
            Err(e) => self.modal = Modal::Message(format!("Nothing was restored: {e}")),
        }
        self.refresh();
    }

    // ── keyboard ───────────────────────────────────────────────────────────

    fn keys(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();
        let (cmd_k, cmd_r, esc, tilde, tab, shift) = ctx.input(|i| {
            (
                i.modifiers.command && i.key_pressed(Key::K),
                i.modifiers.command && i.key_pressed(Key::R),
                i.key_pressed(Key::Escape),
                i.events.iter().any(|e| matches!(e, egui::Event::Text(t) if t == "~" || t == "`")),
                i.key_pressed(Key::Tab),
                i.modifiers.shift,
            )
        });
        if cmd_k {
            self.focus_search = true;
        }
        if cmd_r {
            self.refresh();
        }
        if esc && !self.search.is_empty() {
            self.search.clear();
        }
        if esc && !matches!(self.modal, Modal::None) {
            self.modal = Modal::None;
        }
        if !typing && tilde {
            let has_clap = self.scan.products.iter().any(|p| p.files.iter().any(|f| f.format == Format::Clap));
            let mut order = vec![FmtFilter::All, FmtFilter::Aax, FmtFilter::Au, FmtFilter::Vst3, FmtFilter::Vst2];
            if has_clap {
                order.push(FmtFilter::Clap);
            }
            let cur = order.iter().position(|f| *f == self.store.settings.fmt).unwrap_or(0);
            self.store.settings.fmt = order[(cur + 1) % order.len()];
            self.store.save();
        }
        if !typing && tab && matches!(self.modal, Modal::None) {
            let mut order = vec![];
            if !self.store.fav_products.is_empty() || !self.store.fav_vendors.is_empty() {
                order.push(View::Pinned);
            }
            order.extend([View::Status(Status::Update), View::Status(Status::UpToDate), View::Status(Status::Manual), View::Status(Status::Unchecked)]);
            let cur = order.iter().position(|v| *v == self.view).unwrap_or(0);
            let n = order.len();
            self.view = order[if shift { (cur + n - 1) % n } else { (cur + 1) % n }];
        }
    }

    // ── top bar ─────────────────────────────────────────────────────────────

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            // count pill
            let total = self.scan.products.iter().filter(|p| !self.store.is_hidden(p)).count();
            let fmt = self.store.settings.fmt;
            egui::Frame::none().fill(pal.card).rounding(18.0).stroke(Stroke::new(1.0_f32, pal.line)).inner_margin(egui::Margin::symmetric(14.0, 8.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(group_thousands(total)).strong().size(15.0).color(pal.text));
                    if fmt != FmtFilter::All {
                        let n = self.scan.products.iter().filter(|p| !self.store.is_hidden(p) && self.fmt_ok(p)).count();
                        ui.label(RichText::new(format!("| {} {}", group_thousands(n), fmt.label())).size(15.0).color(pal.dim));
                    }
                });
            });
            // format segments
            egui::Frame::none().fill(pal.card).rounding(8.0).stroke(Stroke::new(1.0_f32, pal.line)).inner_margin(egui::Margin::same(3.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    for f in [FmtFilter::All, FmtFilter::Aax, FmtFilter::Au, FmtFilter::Vst, FmtFilter::Clap] {
                        let on = fmt == f || (f == FmtFilter::Vst && matches!(fmt, FmtFilter::Vst3 | FmtFilter::Vst2));
                        let label = if f == FmtFilter::Vst && matches!(fmt, FmtFilter::Vst3 | FmtFilter::Vst2) { fmt.label() } else { f.label() };
                        let label = if f == FmtFilter::Vst { format!("{label} ▾") } else { label.to_string() };
                        let b = egui::Button::new(RichText::new(label).size(14.0).color(if on { pal.accent } else { pal.dim }))
                            .fill(if on { pal.accent_bg } else { Color32::TRANSPARENT })
                            .stroke(Stroke::NONE)
                            .rounding(6.0)
                            .min_size(Vec2::new(54.0, 32.0));
                        let r = ui.add(b);
                        if r.clicked() {
                            self.store.settings.fmt = f;
                            self.store.save();
                        }
                        if f == FmtFilter::Vst {
                            r.context_menu(|ui| {
                                for s in [FmtFilter::Vst, FmtFilter::Vst3, FmtFilter::Vst2] {
                                    if ui.button(s.label()).clicked() {
                                        self.store.settings.fmt = s;
                                        ui.close_menu();
                                    }
                                }
                            });
                        }
                    }
                });
            });
            // Folders
            chip_menu(ui, &pal, "🗀 Folders ▾", |ui| self.folders_menu(ui));
            // My Tags
            let tag_label =
                if self.tag_sel.is_empty() { format!("🏷 My Tags {} ▾", self.store.tags.len()) } else { format!("🏷 {} ▾", self.tag_sel.iter().cloned().collect::<Vec<_>>().join(", ")) };
            chip_menu(ui, &pal, &tag_label, |ui| self.tags_menu(ui));
            if (!self.store.fav_products.is_empty() || !self.store.fav_vendors.is_empty())
                && ui.add(egui::Button::new(RichText::new("★ Clear pinned").color(pal.gold)).fill(pal.card).rounding(8.0).min_size(Vec2::new(0.0, 38.0))).clicked()
            {
                self.store.fav_products.clear();
                self.store.fav_vendors.clear();
                if self.view == View::Pinned {
                    self.view = View::Status(Status::Update);
                }
                self.store.save();
            }
            // search fills what's left; View and Refresh keep fixed widths
            let w = (ui.available_width() - 290.0).max(140.0);
            egui::Frame::none().fill(pal.card).rounding(8.0).stroke(Stroke::new(1.0_f32, pal.line)).inner_margin(egui::Margin::symmetric(10.0, 9.0)).show(ui, |ui| {
                ui.set_width(w - 20.0);
                ui.horizontal(|ui| {
                    let r = ui.add(egui::TextEdit::singleline(&mut self.search).hint_text("Search plugins…").frame(false).desired_width(w - 60.0).font(egui::FontId::proportional(14.0)));
                    if self.focus_search {
                        r.request_focus();
                        self.focus_search = false;
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Escape)) {
                        self.search.clear();
                    }
                    ui.label(RichText::new("⌘K").size(11.0).color(pal.faint));
                });
            });
            chip_menu(ui, &pal, "☰ View ▾", |ui| self.view_menu(ui));
            ui.vertical(|ui| {
                let busy = self.scanning.is_some();
                let txt = if busy { "⟳ Scanning…" } else { "⟳ Refresh" };
                let b = egui::Button::new(RichText::new(txt).size(15.0).strong().color(Color32::from_rgb(0xc9, 0xd8, 0xff)))
                    .fill(Color32::from_rgb(0x2b, 0x35, 0x52))
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(0x3d, 0x4b, 0x75)))
                    .rounding(8.0)
                    .min_size(Vec2::new(160.0, 38.0));
                if ui.add(b).on_hover_text("Rescan plugins (⌘R)").clicked() {
                    self.refresh();
                }
                if let Some(t) = self.store.last_scan {
                    ui.add_sized([160.0, 12.0], egui::Label::new(RichText::new(ops::ago(t)).size(11.0).color(pal.faint)));
                }
            });
        });
        ui.add_space(10.0);
    }

    fn folders_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(320.0);
        ui.label(RichText::new("📂 Plugins").strong());
        for (f, r) in self.scan.roots.clone() {
            if r.exists() && ui.button(format!("{} · {}", f.label(), short_path(&r))).clicked() {
                ops::open_path(&r);
                ui.close_menu();
            }
        }
        ui.separator();
        ui.label(RichText::new("📂 (Unused)").strong());
        let mut any = false;
        for (f, r) in self.scan.roots.clone() {
            let u = scanner::unused_root(&r);
            if u.exists() {
                any = true;
                if ui.button(format!("{} · {}", f.label(), short_path(&u))).clicked() {
                    ops::open_path(&u);
                    ui.close_menu();
                }
            }
        }
        if !any {
            ui.label(RichText::new("Nothing moved to (Unused) yet").weak());
        }
        ui.separator();
        if ui.button("Restore plugins from \"(Unused)\"…").clicked() {
            self.view = View::Restore;
            ui.close_menu();
        }
        if ui.button("Custom Install Paths…").clicked() {
            self.view = View::Settings;
            ui.close_menu();
        }
    }

    fn tags_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(220.0);
        let shift = ui.input(|i| i.modifiers.shift);
        for t in self.store.tags.clone() {
            let on = self.tag_sel.contains(&t.name);
            ui.horizontal(|ui| {
                dot(ui, rgb(t.color), 5.0);
                if ui.selectable_label(on, format!("{}  ({})", t.name, t.members.len())).clicked() {
                    if shift {
                        if !self.tag_sel.remove(&t.name) {
                            self.tag_sel.insert(t.name.clone());
                        }
                    } else if on && self.tag_sel.len() == 1 {
                        self.tag_sel.clear();
                    } else {
                        self.tag_sel = [t.name.clone()].into();
                    }
                }
            });
        }
        if self.store.tags.is_empty() {
            ui.label(RichText::new("No tags yet").weak());
        }
        ui.separator();
        if !self.tag_sel.is_empty() && ui.button("Clear tag filter").clicked() {
            self.tag_sel.clear();
            ui.close_menu();
        }
        if ui.button("＋ New tag…").clicked() {
            self.modal = Modal::NewTag(String::new());
            ui.close_menu();
        }
        if ui.button("Open Tag Manager").clicked() {
            self.view = View::TagManager;
            ui.close_menu();
        }
    }

    fn view_menu(&mut self, ui: &mut egui::Ui) {
        ui.set_min_width(240.0);
        let s = &mut self.store.settings;
        ui.label(RichText::new("APPEARANCE").small().weak());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.dark, true, "Dark");
            ui.selectable_value(&mut s.dark, false, "Light");
        });
        ui.label(RichText::new("TEXT SIZE  (⌘+ / ⌘- / ⌘0)").small().weak());
        ui.horizontal(|ui| {
            for (l, z) in [("S", 0.9), ("M", 1.0), ("L", 1.15), ("XL", 1.3)] {
                if ui.selectable_label((s.text_scale - z).abs() < 0.01, l).clicked() {
                    s.text_scale = z;
                    ui.ctx().set_zoom_factor(z);
                }
            }
        });
        ui.label(RichText::new("LAYOUT").small().weak());
        ui.horizontal(|ui| {
            ui.selectable_value(&mut s.layout, ViewLayout::Cards, "Cards");
            ui.selectable_value(&mut s.layout, ViewLayout::List, "List");
            ui.selectable_value(&mut s.layout, ViewLayout::Ledger, "Ledger");
        });
        ui.label(RichText::new("SORT").small().weak());
        ui.selectable_value(&mut s.sort, SortMode::AZ, "A → Z");
        ui.selectable_value(&mut s.sort, SortMode::Newest, "Newest install / update first");
        ui.selectable_value(&mut s.sort, SortMode::Oldest, "Oldest first");
        ui.separator();
        ui.checkbox(&mut s.category_labels, "Category labels on rows");
        ui.checkbox(&mut s.show_snoozed, "Show snoozed plugins");
        ui.checkbox(&mut s.show_paid, "Show paid upgrades");
        ui.checkbox(&mut s.show_intel, "Show Intel only badges");
        self.store.save();
    }

    // ── sidebar ────────────────────────────────────────────────────────────

    fn sidebar(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        ui.add_space(18.0);
        ui.horizontal(|ui| {
            ui.add_space(8.0);
            let (r, _) = ui.allocate_exact_size(Vec2::new(18.0, 16.0), egui::Sense::hover());
            for (i, c) in [pal.green, pal.green, pal.green].iter().enumerate() {
                let y = r.top() + 2.0 + i as f32 * 5.0;
                ui.painter().rect_filled(egui::Rect::from_min_size(egui::pos2(r.left(), y), Vec2::new(16.0, 3.0)), 1.0, *c);
            }
            ui.label(RichText::new("PluginHub").size(17.0).strong().color(pal.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add_space(8.0);
                ui.label(RichText::new(APP_VERSION).size(12.0).color(pal.faint));
            });
        });
        ui.add_space(14.0);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            section_label(ui, &pal, "STATUS");
            let pinned = !self.store.fav_products.is_empty() || !self.store.fav_vendors.is_empty();
            if pinned {
                let pins: Vec<&Product> = self.scan.products.iter().filter(|p| self.store.is_fav(p) && self.visible(p)).collect();
                let up = pins.iter().filter(|p| self.counts_for(p, Status::Update)).count();
                let ok = pins.len() - up;
                self.side_row(ui, View::Pinned, Some(pal.gold), "Pinned", vec![(format!("{up}"), pal.gold), (" / ".into(), pal.faint), (format!("{ok}"), pal.gold)]);
            }
            for s in [Status::Update, Status::UpToDate, Status::Manual, Status::Unchecked] {
                let n = self.count(s);
                let counts = if s == Status::Manual {
                    let checked = self.scan.products.iter().filter(|p| self.visible(p) && self.store.status(p) == Status::Manual && self.store.marks.contains_key(&p.key)).count();
                    vec![(n.to_string(), pal.gold), (" / ".into(), pal.faint), (checked.to_string(), pal.green)]
                } else {
                    vec![(n.to_string(), if n == 0 { pal.faint } else { pal.status(s) })]
                };
                self.side_row(ui, View::Status(s), Some(pal.status(s)), s.label(), counts);
            }
            ui.add_space(14.0);
            section_label(ui, &pal, "TOOLS");
            let inst = self.install_ready().len();
            for (v, icon, label, c) in [
                (View::Batch, "☰", "Batch Plugin Management", None),
                (View::Vault, "🔑", "License Key Vault", None),
                (View::InstallManager, "⬇", "Install Manager", if inst > 0 { Some(inst) } else { None }),
                (View::OldInstallers, "🗑", "Remove Old Installers", None),
                (View::Share, "⬆", "Share Plugin List", None),
                (View::Compare, "◫", "Compare Plugin Profiles", None),
                (View::Duplicates, "⚠", "Check for Duplicates", None),
                (View::Settings, "⚙", "Settings", None),
            ] {
                let counts = c.map(|n| vec![(n.to_string(), pal.red)]).unwrap_or_default();
                self.side_row(ui, v, None, &format!("{icon}  {label}"), counts);
            }
            ui.add_space(14.0);
            section_label(ui, &pal, "LIBRARY");
            let hidden = self.store.hidden_vendors.len() + self.store.hidden_products.len();
            self.side_row(ui, View::AllPlugins, None, "☰  All Plugins", vec![]);
            self.side_row(ui, View::Hidden, None, &format!("◌  Hidden ({hidden})"), vec![]);
            self.side_row(ui, View::TagManager, None, "🏷  Tag Manager", vec![]);
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                section_label(ui, &pal, "CATEGORIES");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(10.0);
                    if ui.add(egui::Label::new(RichText::new(if self.cat_open { "⌄" } else { "›" }).size(16.0).color(pal.dim)).sense(egui::Sense::click())).clicked() {
                        self.cat_open = !self.cat_open;
                    }
                });
            });
            if self.cat_open {
                let scan = self.scan.clone();
                let base: Vec<&Product> = scan.products.iter().filter(|p| !self.store.is_hidden(p) && self.fmt_ok(p) && self.search_ok(p) && self.tags_ok(p)).collect();
                let all_on = self.cat_sel.is_empty();
                if self.cat_row(ui, &pal, None, "All", base.len(), all_on) {
                    self.cat_sel.clear();
                }
                let mut counts: HashMap<String, usize> = HashMap::new();
                for p in &base {
                    *counts.entry(self.store.category(p)).or_default() += 1;
                }
                let shift = ui.input(|i| i.modifiers.shift);
                for (name, col) in CATEGORIES {
                    let col = self.store.cat_colors.get(name).copied().unwrap_or(col);
                    let on = self.cat_sel.contains(name);
                    if self.cat_row(ui, &pal, Some(rgb(col)), name, counts.get(name).copied().unwrap_or(0), on) {
                        if shift {
                            if !self.cat_sel.remove(name) {
                                self.cat_sel.insert(name.to_string());
                            }
                        } else if on {
                            self.cat_sel.clear();
                        } else {
                            self.cat_sel = [name.to_string()].into();
                        }
                    }
                }
            }
            ui.add_space(20.0);
        });
    }

    fn side_row(&mut self, ui: &mut egui::Ui, v: View, dotc: Option<Color32>, label: &str, counts: Vec<(String, Color32)>) {
        let pal = self.pal();
        let on = self.view == v;
        let w = ui.available_width() - 8.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 30.0), egui::Sense::click());
        let rect = rect.translate(Vec2::new(4.0, 0.0));
        if on {
            let fill = match v {
                View::Status(Status::Update) => pal.red_bg,
                View::Status(Status::UpToDate) => pal.green_bg,
                View::Status(Status::Manual) | View::Pinned => pal.gold_bg,
                _ => pal.card2,
            };
            ui.painter().rect_filled(rect, 6.0, fill);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, pal.card);
        }
        let mut x = rect.left() + 12.0;
        if let Some(c) = dotc {
            ui.painter().circle_filled(egui::pos2(x + 3.0, rect.center().y), 4.0, c);
            x += 15.0;
        }
        let text_col = if on {
            match v {
                View::Status(s) => pal.status(s).gamma_multiply(1.0).lerp_to_gamma(pal.text, 0.25),
                View::Pinned => pal.gold,
                _ => pal.text,
            }
        } else {
            pal.text
        };
        ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(15.0), text_col);
        let mut rx = rect.right() - 10.0;
        for (t, c) in counts.iter().rev() {
            let g = ui.painter().layout_no_wrap(t.clone(), egui::FontId::proportional(14.0), *c);
            rx -= g.size().x;
            ui.painter().galley(egui::pos2(rx, rect.center().y - g.size().y / 2.0), g, *c);
        }
        if resp.clicked() {
            self.view = v;
        }
    }

    fn cat_row(&mut self, ui: &mut egui::Ui, pal: &Pal, col: Option<Color32>, label: &str, n: usize, on: bool) -> bool {
        let w = ui.available_width() - 8.0;
        let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), egui::Sense::click());
        let rect = rect.translate(Vec2::new(4.0, 0.0));
        if on {
            ui.painter().rect_filled(rect, 6.0, pal.card2);
        } else if resp.hovered() {
            ui.painter().rect_filled(rect, 6.0, pal.card);
        }
        let mut x = rect.left() + 10.0;
        if let Some(c) = col {
            ui.painter().circle_filled(egui::pos2(x + 4.0, rect.center().y), 5.0, c);
            x += 16.0;
        }
        ui.painter().text(egui::pos2(x, rect.center().y), egui::Align2::LEFT_CENTER, label, egui::FontId::proportional(15.0), pal.text);
        ui.painter().text(egui::pos2(rect.right() - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, n.to_string(), egui::FontId::proportional(13.0), pal.dim);
        resp.clicked()
    }

    /// Pending updates that have an installer waiting in Downloads.
    pub fn install_ready(&self) -> Vec<(String, PathBuf)> {
        let mut out = Vec::new();
        for p in self.scan.products.iter().filter(|p| self.counts_for(p, Status::Update) && !self.store.is_hidden(p)) {
            let pn = scanner::compact(&p.name);
            if pn.len() < 4 {
                continue;
            }
            if let Some(i) = self.installers.iter().find(|i| scanner::compact(&i.name).contains(&pn)) {
                out.push((p.key.clone(), i.path.clone()));
            }
        }
        out
    }

    // ── modals ─────────────────────────────────────────────────────────────

    fn modals(&mut self, ctx: &egui::Context) {
        if matches!(self.modal, Modal::None) {
            return;
        }
        let pal = self.pal();
        // scrim
        egui::Area::new(egui::Id::new("scrim")).order(egui::Order::Middle).fixed_pos(egui::Pos2::ZERO).show(ctx, |ui| {
            let r = ctx.screen_rect();
            ui.painter().rect_filled(r, 0.0, Color32::from_black_alpha(140));
            ui.allocate_rect(r, egui::Sense::click());
        });
        let mut close = false;
        let mut modal = std::mem::replace(&mut self.modal, Modal::None);
        let window = |title: &str| {
            egui::Window::new(RichText::new(title).strong().size(16.0))
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .order(egui::Order::Foreground)
                .frame(egui::Frame::window(&ctx.style()).fill(pal.card).rounding(12.0).inner_margin(18.0))
        };
        match &mut modal {
            Modal::None => {}
            Modal::Message(m) => {
                window("PluginHub").show(ctx, |ui| {
                    ui.set_max_width(420.0);
                    ui.label(m.as_str());
                    ui.add_space(10.0);
                    if ui.button("OK").clicked() {
                        close = true;
                    }
                });
            }
            Modal::SetLatest { key, name, installed, version, paid } => {
                window("Latest version").show(ctx, |ui| {
                    ui.set_width(380.0);
                    ui.label(RichText::new(name.as_str()).strong().size(15.0));
                    ui.label(RichText::new(format!("Installed: {installed}")).color(pal.dim));
                    ui.add_space(8.0);
                    ui.label("Latest version on the vendor's site:");
                    let r = ui.add(egui::TextEdit::singleline(version).hint_text("e.g. 2.1.4").desired_width(200.0));
                    r.request_focus();
                    ui.checkbox(paid, "This is a paid upgrade");
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("PluginHub can't reach vendor sites in this version, so you type what the vendor lists. The row moves to Updates Available when it's newer than what you have.")
                            .small()
                            .color(pal.dim),
                    );
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let enter = ui.input(|i| i.key_pressed(Key::Enter));
                        if ui.button("Save").clicked() || enter {
                            if version.trim().is_empty() {
                                self.store.latest.remove(key.as_str());
                            } else {
                                self.store.latest.insert(key.clone(), Latest { version: version.trim().to_string(), paid: *paid, set_at: crate::store::now() });
                            }
                            self.store.save();
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::SnoozeDate { key, text } => {
                window("Snooze until…").show(ctx, |ui| {
                    ui.set_width(320.0);
                    ui.label("Date the update comes back (YYYY-MM-DD):");
                    ui.text_edit_singleline(text);
                    ui.horizontal(|ui| {
                        if ui.button("Snooze").clicked() {
                            if let Ok(d) = chrono::NaiveDate::parse_from_str(text.trim(), "%Y-%m-%d") {
                                let ts = d.and_hms_opt(0, 0, 0).unwrap().and_utc().timestamp();
                                self.store.snooze(key, Some(ts));
                                self.store.save();
                                close = true;
                            }
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::NewTag(name) => {
                window("New tag").show(ctx, |ui| {
                    ui.set_width(300.0);
                    let r = ui.text_edit_singleline(name);
                    r.request_focus();
                    ui.horizontal(|ui| {
                        if (ui.button("Create").clicked() || ui.input(|i| i.key_pressed(Key::Enter))) && !name.trim().is_empty() {
                            let color = TAG_COLORS[self.store.tags.len() % TAG_COLORS.len()];
                            if !self.store.tags.iter().any(|t| t.name == name.trim()) {
                                self.store.tags.push(crate::store::Tag { name: name.trim().to_string(), color, members: BTreeSet::new() });
                                self.store.save();
                            }
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::Manage { vendor_key } => {
                let vk = vendor_key.clone();
                let prods: Vec<Product> = self.scan.products.iter().filter(|p| p.vendor_key == vk).cloned().collect();
                let vname = prods.first().map(|p| p.vendor.clone()).unwrap_or_default();
                window("Manage plugins").show(ctx, |ui| {
                    ui.set_width(400.0);
                    ui.label(RichText::new(&vname).strong().size(17.0));
                    ui.label(RichText::new(format!("{} plugins installed", prods.len())).color(pal.dim));
                    ui.add_space(10.0);
                    let big = |ui: &mut egui::Ui, t: &str, sub: &str, fill: Color32, fg: Color32| {
                        ui.add(egui::Button::new(RichText::new(format!("{t}\n{sub}")).color(fg)).fill(fill).rounding(8.0).min_size(Vec2::new(380.0, 46.0)).wrap()).clicked()
                    };
                    if big(ui, "Hide vendor", "Removes the card; nothing on disk changes", Color32::from_rgb(0x22, 0x33, 0x4d), pal.blue) {
                        self.actions.push(Action::HideVendor(vk.clone()));
                    }
                    if big(ui, "Choose plugins to hide…", "Hide single plugins instead", Color32::from_rgb(0x22, 0x33, 0x4d), pal.blue) {
                        self.modal_next = Some(Modal::ChooseHide { vendor_key: vk.clone(), sel: BTreeSet::new() });
                    }
                    if big(ui, "Move plugins to Unused…", "Your DAW stops seeing them; files stay on disk", pal.gold_bg, pal.gold) {
                        self.actions.push(Action::FilesFor(FileOp::Move, prods.iter().map(|p| p.key.clone()).collect()));
                    }
                    if big(ui, "Uninstall plugins (Move to Trash)…", "Recoverable until you empty the Trash", pal.red_bg, pal.red) {
                        self.actions.push(Action::FilesFor(FileOp::Trash, prods.iter().map(|p| p.key.clone()).collect()));
                    }
                    ui.add_space(6.0);
                    if ui.link("Batch Plugin Management ›").clicked() {
                        self.view = View::Batch;
                        close = true;
                    }
                    ui.add_space(6.0);
                    if ui.button("Close").clicked() {
                        close = true;
                    }
                });
            }
            Modal::ChooseHide { vendor_key, sel } => {
                let prods: Vec<Product> = self.scan.products.iter().filter(|p| &p.vendor_key == vendor_key).cloned().collect();
                window("Choose plugins to hide").show(ctx, |ui| {
                    ui.set_width(380.0);
                    egui::ScrollArea::vertical().max_height(360.0).show(ui, |ui| {
                        for p in &prods {
                            let mut on = sel.contains(&p.key) || self.store.hidden_products.contains(&p.key);
                            if ui.checkbox(&mut on, &p.name).changed() {
                                if on {
                                    sel.insert(p.key.clone());
                                } else {
                                    sel.remove(&p.key);
                                    self.store.hidden_products.remove(&p.key);
                                }
                            }
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button(format!("Hide {}", sel.len())).clicked() {
                            self.store.hidden_products.extend(sel.iter().cloned());
                            self.store.save();
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::Files { op, title, items } => {
                let op = *op;
                window(title).show(ctx, |ui| {
                    ui.set_width(560.0);
                    let shift = ui.input(|i| i.modifiers.shift);
                    ui.horizontal_wrapped(|ui| {
                        if ui.button("SELECT ALL").clicked() {
                            items.iter_mut().for_each(|(_, fs)| fs.iter_mut().for_each(|f| f.2 = true));
                        }
                        for (lab, fmts) in [("ALL AAX", vec![Format::Aax]), ("ALL AU", vec![Format::Au]), ("ALL VST", vec![Format::Vst3, Format::Vst2]), ("ALL CLAP", vec![Format::Clap])] {
                            let (fg, bg) = pal.fmt(fmts[0]);
                            if ui.add(egui::Button::new(RichText::new(lab).color(fg)).fill(bg)).clicked() {
                                let full = items.iter().all(|(_, fs)| fs.iter().filter(|f| fmts.contains(&f.1)).all(|f| f.2));
                                for (_, fs) in items.iter_mut() {
                                    for f in fs.iter_mut() {
                                        let m = fmts.contains(&f.1);
                                        if shift {
                                            if m {
                                                f.2 = !full;
                                            }
                                        } else {
                                            f.2 = m;
                                        }
                                    }
                                }
                            }
                        }
                        if ui.button("Clear").clicked() {
                            items.iter_mut().for_each(|(_, fs)| fs.iter_mut().for_each(|f| f.2 = false));
                        }
                    });
                    ui.separator();
                    egui::ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                        for (name, fs) in items.iter_mut() {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(name.as_str()).strong());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    for f in fs.iter_mut().rev() {
                                        ui.checkbox(&mut f.2, f.1.label()).on_hover_text(f.0.display().to_string());
                                    }
                                });
                            });
                        }
                    });
                    ui.separator();
                    let chosen: Vec<PathBuf> = items.iter().flat_map(|(_, fs)| fs.iter().filter(|f| f.2).map(|f| f.0.clone())).collect();
                    let sys = chosen.iter().any(|p| ops::is_system_path(p));
                    let note = match op {
                        FileOp::Move => {
                            "Files go to an (Unused) folder beside their plugin folder, so your DAW stops scanning them. Restore puts them back. Finish open DAW sessions first.".to_string()
                        }
                        FileOp::Trash => format!("Files go to the {} — recoverable until you empty it. Nothing is permanently deleted.", ops::words::TRASH),
                    };
                    ui.label(RichText::new(note).small().color(pal.dim));
                    if sys {
                        ui.label(RichText::new("Some files are in a system folder: you will be asked for an administrator password once.").small().color(pal.gold));
                    }
                    ui.horizontal(|ui| {
                        let (label, fill) = match op {
                            FileOp::Move => (format!("Move {} to Unused", chosen.len()), pal.gold_bg),
                            FileOp::Trash => (format!("Move {} to {}", chosen.len(), ops::words::TRASH), pal.red_bg),
                        };
                        if ui.add_enabled(!chosen.is_empty(), egui::Button::new(label).fill(fill)).clicked() {
                            self.pending_files = Some((op, chosen.clone()));
                            close = true;
                        }
                        if ui.button("Cancel").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::ExportMarked => {
                window("Marked dates").show(ctx, |ui| {
                    ui.set_width(520.0);
                    let mut rows: Vec<(String, String, String, i64, bool)> = Vec::new();
                    for (k, m) in &self.store.marks {
                        if let Some(p) = self.product(k) {
                            rows.push((p.vendor.clone(), p.name.clone(), m.installed.clone(), m.at, crate::scanner::ver_behind(&m.installed, &p.version)));
                        }
                    }
                    rows.sort_by_key(|r| r.3);
                    egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                        let mut last = String::new();
                        for r in &rows {
                            if r.0 != last {
                                ui.add_space(6.0);
                                ui.label(RichText::new(&r.0).strong());
                                last = r.0.clone();
                            }
                            ui.horizontal(|ui| {
                                ui.label(&r.1);
                                ui.label(RichText::new(format!("v{} · {}", r.2, ops::date(r.3))).color(pal.dim));
                                if r.4 {
                                    ui.label(RichText::new("newer installed").color(pal.blue));
                                }
                            });
                        }
                        if rows.is_empty() {
                            ui.label("Nothing marked yet.");
                        }
                    });
                    ui.horizontal(|ui| {
                        if ui.button("Copy as CSV").clicked() {
                            let mut s = String::from("Vendor,Plugin,Version marked,Date,Newer installed\n");
                            for r in &rows {
                                s += &format!("{},{},{},{},{}\n", ops::csv_field(&r.0), ops::csv_field(&r.1), r.2, ops::date(r.3), if r.4 { "yes" } else { "" });
                            }
                            ops::copy_to_clipboard(&s);
                        }
                        if ui.button("Copy for Google Sheets").clicked() {
                            let mut s = String::from("Vendor\tPlugin\tVersion marked\tDate\tNewer installed\n");
                            for r in &rows {
                                s += &format!("{}\t{}\t{}\t{}\t{}\n", r.0, r.1, r.2, ops::date(r.3), if r.4 { "yes" } else { "" });
                            }
                            ops::copy_to_clipboard(&s);
                        }
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    });
                });
            }
            Modal::ResetConfirm(step) => {
                window("Reset PluginHub").show(ctx, |ui| {
                    ui.set_width(380.0);
                    if *step == 0 {
                        ui.label("This clears every PluginHub setting, mark, snooze, tag and list. Plugins on disk and License Key Vault keys stay.");
                        if ui.button("Continue…").clicked() {
                            *step = 1;
                        }
                    } else {
                        ui.label(RichText::new("Are you sure? This can't be undone.").color(pal.red));
                        if ui.add(egui::Button::new("Reset everything").fill(pal.red_bg)).clicked() {
                            let vault = std::mem::take(&mut self.store.vault);
                            self.store = Store::default();
                            self.store.vault = vault;
                            self.store.save();
                            close = true;
                        }
                    }
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                });
            }
        }
        if !close && matches!(self.modal, Modal::None) {
            self.modal = modal;
        }
        if let Some(m) = self.modal_next.take() {
            self.modal = m;
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame += 1;
        if let Some(rx) = &self.scanning {
            if let Ok(r) = rx.try_recv() {
                self.scanning = None;
                self.apply_scan(r);
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
            }
        }
        let pal = self.pal();
        let mut vis = if self.store.settings.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        vis.panel_fill = pal.bg;
        vis.window_fill = pal.card;
        vis.extreme_bg_color = pal.side;
        vis.widgets.inactive.weak_bg_fill = pal.card2;
        vis.widgets.inactive.bg_fill = pal.card2;
        vis.widgets.hovered.weak_bg_fill = pal.line;
        vis.widgets.inactive.fg_stroke.color = pal.text;
        vis.widgets.noninteractive.fg_stroke.color = pal.text;
        vis.widgets.inactive.rounding = Rounding::same(6.0);
        vis.widgets.hovered.rounding = Rounding::same(6.0);
        vis.widgets.active.rounding = Rounding::same(6.0);
        vis.selection.bg_fill = pal.accent_bg;
        vis.selection.stroke.color = pal.accent;
        vis.hyperlink_color = pal.blue;
        ctx.set_visuals(vis);

        self.keys(ctx);

        egui::SidePanel::left("side")
            .exact_width(self.store.settings.sidebar_width)
            .resizable(false)
            .frame(egui::Frame::none().fill(pal.side).stroke(Stroke::new(1.0_f32, pal.line)))
            .show(ctx, |ui| self.sidebar(ui));
        egui::TopBottomPanel::top("top").frame(egui::Frame::none().fill(pal.bg).inner_margin(egui::Margin { left: 40.0, right: 40.0, top: 0.0, bottom: 0.0 })).show(ctx, |ui| self.top_bar(ui));
        egui::CentralPanel::default().frame(egui::Frame::none().fill(pal.bg).inner_margin(egui::Margin { left: 16.0, right: 16.0, top: 0.0, bottom: 0.0 })).show(ctx, |ui| self.central(ui));

        self.modals(ctx);
        self.run_actions();
        if let Some((op, paths)) = self.pending_files.take() {
            self.do_file_op(op, paths);
        }

        // toast
        if let Some((t, at)) = &self.toast {
            if at.elapsed() < Duration::from_secs(3) {
                egui::Area::new(egui::Id::new("toast")).anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0]).order(egui::Order::Tooltip).show(ctx, |ui| {
                    egui::Frame::none().fill(pal.card2).rounding(8.0).stroke(Stroke::new(1.0_f32, pal.line)).inner_margin(egui::Margin::symmetric(16.0, 10.0)).show(ui, |ui| {
                        ui.label(RichText::new(t.as_str()).color(pal.text));
                    });
                });
                ctx.request_repaint_after(Duration::from_millis(250));
            } else {
                self.toast = None;
            }
        }
        if self.recently_moved.as_ref().map(|(_, at)| at.elapsed() > Duration::from_millis(RECENTLY_MOVED_TTL_MS)).unwrap_or(false) {
            self.recently_moved = None;
        }
        self.tools.tick(ctx);

        // --screenshot
        if let Some(path) = self.screenshot.clone() {
            ctx.request_repaint();
            if self.frame >= 120 && !self.shot_requested {
                self.shot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            let shot = ctx.input(|i| {
                i.raw.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                if let Err(e) = crate::save_png(&path, &img) {
                    eprintln!("screenshot failed: {e}");
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if self.frame > 600 {
                std::process::exit(2);
            }
        }
    }
}

// ── small widgets ─────────────────────────────────────────────────────────

pub fn rgb(c: [u8; 3]) -> Color32 {
    Color32::from_rgb(c[0], c[1], c[2])
}

pub fn dot(ui: &mut egui::Ui, c: Color32, r: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(r * 2.0 + 2.0), egui::Sense::hover());
    ui.painter().circle_filled(rect.center(), r, c);
}

pub fn section_label(ui: &mut egui::Ui, pal: &Pal, t: &str) {
    ui.horizontal(|ui| {
        ui.add_space(14.0);
        ui.label(RichText::new(t).size(12.0).strong().color(pal.faint).extra_letter_spacing(1.5));
    });
    ui.add_space(4.0);
}

pub fn badge(ui: &mut egui::Ui, text: &str, fg: Color32, bg: Color32) -> egui::Response {
    egui::Frame::none()
        .fill(bg)
        .rounding(4.0)
        .inner_margin(egui::Margin::symmetric(6.0, 2.0))
        .show(ui, |ui| ui.label(RichText::new(text).size(11.5).strong().color(fg).extra_letter_spacing(1.0)))
        .response
}

pub fn chip_menu(ui: &mut egui::Ui, pal: &Pal, label: &str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::none().fill(pal.card).rounding(8.0).stroke(Stroke::new(1.0_f32, pal.line)).show(ui, |ui| {
        ui.style_mut().spacing.button_padding = Vec2::new(14.0, 10.0);
        ui.menu_button(RichText::new(label).size(14.0).color(pal.text), add);
    });
}

pub fn short_path(p: &std::path::Path) -> String {
    let s = p.display().to_string();
    if let Some(h) = dirs::home_dir() {
        if let Some(rest) = s.strip_prefix(&h.display().to_string()) {
            return format!("~{rest}");
        }
    }
    s
}

pub fn group_thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn install_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    let load = |path: &str, index: u32| -> Option<egui::FontData> {
        std::fs::read(path).ok().map(|b| {
            let mut d = egui::FontData::from_owned(b);
            d.index = index;
            d
        })
    };
    // System UI font first, then wide-coverage fallbacks for symbols. The first file that
    // exists wins; with none, egui's bundled fonts are used.
    #[cfg(target_os = "macos")]
    let (ui_fonts, fallbacks): (&[&str], [(&str, &[&str]); 2]) =
        (&["/System/Library/Fonts/HelveticaNeue.ttc"], [("arialuni", &["/System/Library/Fonts/Supplemental/Arial Unicode.ttf"]), ("symbols", &["/System/Library/Fonts/Apple Symbols.ttf"])]);
    #[cfg(target_os = "windows")]
    let (ui_fonts, fallbacks): (&[&str], [(&str, &[&str]); 2]) =
        (&[r"C:\Windows\Fonts\segoeui.ttf"], [("arialuni", &[r"C:\Windows\Fonts\arialuni.ttf", r"C:\Windows\Fonts\seguiemj.ttf"]), ("symbols", &[r"C:\Windows\Fonts\seguisym.ttf"])]);
    #[cfg(all(unix, not(target_os = "macos")))]
    let (ui_fonts, fallbacks): (&[&str], [(&str, &[&str]); 2]) = (
        &[
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/noto/NotoSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
            "/usr/share/fonts/TTF/DejaVuSans.ttf",
        ],
        [
            ("arialuni", &["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", "/usr/share/fonts/TTF/DejaVuSans.ttf"]),
            ("symbols", &["/usr/share/fonts/truetype/noto/NotoSansSymbols2-Regular.ttf", "/usr/share/fonts/noto/NotoSansSymbols2-Regular.ttf"]),
        ],
    );
    let mut prop = Vec::new();
    if let Some(d) = ui_fonts.iter().find_map(|p| load(p, 0)) {
        fonts.font_data.insert("hn".into(), d);
        prop.push("hn".to_string());
    }
    for (name, paths) in fallbacks {
        if let Some(d) = paths.iter().find_map(|p| load(p, 0)) {
            fonts.font_data.insert(name.into(), d);
        }
    }
    let fam = fonts.families.entry(egui::FontFamily::Proportional).or_default();
    for (i, n) in prop.iter().enumerate() {
        fam.insert(i, n.clone());
    }
    for n in ["arialuni", "symbols"] {
        if fonts.font_data.contains_key(n) {
            fam.push(n.to_string());
        }
    }
    if let Some(m) = fonts.families.get_mut(&egui::FontFamily::Monospace) {
        if fonts.font_data.contains_key("arialuni") {
            m.push("arialuni".into());
        }
    }
    ctx.set_fonts(fonts);
}
