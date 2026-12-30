//! Plugin list views: status pages (Updates Available, Up to Date, Manual Check,
//! Unchecked), Pinned, All Plugins, Hidden and the Tag Manager, in Cards, List or
//! Ledger layout, plus the per-plugin context menu.

use egui::{Align, Color32, Layout, RichText, Stroke, Vec2};

use crate::app::{badge, rgb, Action, App, FileOp, Modal, Pal, View, CATEGORIES};
use crate::ops;
use crate::scanner::{Format, Product};
use crate::store::{Layout as ViewLayout, Status};

const MAX_ROWS: usize = 4;

impl App {
    pub fn central(&mut self, ui: &mut egui::Ui) {
        match self.view {
            View::Status(s) => self.status_view(ui, Some(s)),
            View::Pinned => self.status_view(ui, None),
            View::AllPlugins => self.all_plugins(ui),
            View::Hidden => self.hidden_view(ui),
            View::TagManager => self.tag_manager(ui),
            _ => self.tool_view(ui),
        }
    }

    pub fn header_strip(&mut self, ui: &mut egui::Ui, title: &str, color: Color32, right: impl FnOnce(&mut Self, &mut egui::Ui)) {
        let pal = self.pal();
        let fill = pal.bg.lerp_to_gamma(color, 0.07);
        egui::Frame::none().fill(fill).rounding(egui::Rounding { nw: 8.0, ne: 8.0, sw: 0.0, se: 0.0 }).inner_margin(egui::Margin::symmetric(22.0, 14.0)).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new(title.to_uppercase()).size(14.0).strong().color(color).extra_letter_spacing(1.6));
                let fmt = self.store.settings.fmt;
                if fmt != crate::store::FmtFilter::All {
                    badge(ui, fmt.label(), pal.accent, pal.accent_bg);
                }
                for c in self.cat_sel.clone() {
                    let col = CATEGORIES.iter().find(|(n, _)| *n == c).map(|(_, c)| rgb(*c)).unwrap_or(pal.dim);
                    if ui.add(egui::Button::new(RichText::new(format!("{c}  ✕")).size(12.0).color(col)).fill(pal.card2).rounding(10.0)).clicked() {
                        self.cat_sel.remove(&c);
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| right(self, ui));
            });
        });
    }

    fn chips_row(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let dups = self.duplicate_groups().len();
        let intel: Vec<String> = if cfg!(target_arch = "aarch64") { self.scan.products.iter().filter(|p| p.intel_only && !self.store.is_hidden(p)).map(|p| p.name.clone()).collect() } else { vec![] };
        let show_intel = !intel.is_empty() && !self.store.settings.intel_banner_dismissed && self.store.settings.show_intel;
        let moved = self.recently_moved.clone();
        if (dups > 0 && self.store.settings.dup_alerts) || moved.is_some() || show_intel {
            ui.add_space(6.0);
        }
        if show_intel {
            egui::Frame::none().fill(pal.gold_bg).rounding(8.0).inner_margin(egui::Margin::symmetric(14.0, 10.0)).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let names = intel.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
                    ui.label(
                        RichText::new(format!("⚠  {} plugins are Intel-only and stop working when Apple retires Rosetta (macOS 28): {names}{}", intel.len(), if intel.len() > 3 { "…" } else { "" }))
                            .color(pal.gold),
                    );
                    if ui.link("View in All Plugins").clicked() {
                        self.intel_only_filter = true;
                        self.view = View::AllPlugins;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.small_button("✕").clicked() {
                            self.store.settings.intel_banner_dismissed = true;
                            self.store.save();
                        }
                    });
                });
            });
            ui.add_space(6.0);
        }
        ui.horizontal(|ui| {
            if dups > 0 && self.store.settings.dup_alerts && ui.add(egui::Button::new(RichText::new(format!("⚠ {dups} duplicates")).color(pal.gold)).fill(pal.gold_bg).rounding(12.0)).clicked() {
                self.view = View::Duplicates;
            }
            if let Some((items, at)) = moved {
                let left = 20u64.saturating_sub(at.elapsed().as_secs());
                if ui.add(egui::Button::new(RichText::new(format!("↩ Recently moved ({}) · Restore all · {left}s", items.len())).color(pal.blue)).fill(pal.card2).rounding(12.0)).clicked() {
                    let paths = items.iter().map(|(p, _)| p.clone()).collect();
                    self.recently_moved = None;
                    // restore straight to where they came from
                    let pairs: Vec<_> = items.iter().map(|(now, orig)| (now.clone(), orig.clone())).collect();
                    let _: Vec<std::path::PathBuf> = paths;
                    match ops::move_many(&pairs) {
                        Ok(n) => self.toast(format!("Restored {n} file(s)")),
                        Err(e) => self.modal = Modal::Message(format!("Nothing was restored: {e}")),
                    }
                    self.refresh();
                }
                ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
            }
        });
    }

    fn status_view(&mut self, ui: &mut egui::Ui, status: Option<Status>) {
        let pal = self.pal();
        let (title, color) = match status {
            Some(s) => (s.label().to_string(), pal.status(s)),
            None => ("Pinned".to_string(), pal.gold),
        };
        let paid_pending = self.scan.products.iter().any(|p| self.visible(p) && self.store.status(p) == Status::Update && self.store.is_paid(p));
        let manual_marks = self.scan.products.iter().filter(|p| self.store.status(p) == Status::Manual && self.store.marks.contains_key(&p.key)).count();
        self.header_strip(ui, &title, color, |app, ui| {
            if status == Some(Status::Update) {
                toggle_label(ui, &pal, "INTEL ONLY", &mut app.store.settings.show_intel);
                if paid_pending {
                    toggle_label(ui, &pal, "PAID UPGRADES", &mut app.store.settings.show_paid);
                }
            }
            if status == Some(Status::Manual) && manual_marks > 0 {
                if ui.add(egui::Button::new(RichText::new("Export Marked Dates").color(Color32::WHITE)).fill(Color32::from_rgb(0x2f, 0x5f, 0xc8))).clicked() {
                    app.modal = Modal::ExportMarked;
                }
                if ui.button(format!("Reset marked ({manual_marks})")).clicked() {
                    let keys: Vec<String> = app.scan.products.iter().filter(|p| app.store.status(p) == Status::Manual).map(|p| p.key.clone()).collect();
                    for k in keys {
                        app.store.marks.remove(&k);
                    }
                    app.store.save();
                }
            }
        });
        self.chips_row(ui);
        ui.add_space(8.0);

        let scan = self.scan.clone();
        let visible: Vec<&Product> = scan.products.iter().filter(|p| self.visible(p)).collect();
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            match status {
                Some(s) => {
                    let items: Vec<&Product> = visible.iter().copied().filter(|p| self.store.status(p) == s).collect();
                    if items.is_empty() {
                        self.empty_state(ui, s);
                    } else {
                        self.render_groups(ui, s, items);
                    }
                }
                None => {
                    for s in [Status::Update, Status::UpToDate, Status::Manual, Status::Unchecked] {
                        let items: Vec<&Product> = visible.iter().copied().filter(|p| self.store.is_fav(p) && self.store.status(p) == s).collect();
                        if items.is_empty() {
                            continue;
                        }
                        ui.add_space(6.0);
                        ui.label(RichText::new(s.label().to_uppercase()).size(12.0).strong().color(pal.status(s)).extra_letter_spacing(1.4));
                        ui.add_space(4.0);
                        self.render_groups(ui, s, items);
                    }
                }
            }
            ui.add_space(30.0);
        });
    }

    fn empty_state(&mut self, ui: &mut egui::Ui, s: Status) {
        let pal = self.pal();
        ui.add_space(60.0);
        ui.vertical_centered(|ui| {
            if self.scanning.is_some() && self.scan.products.is_empty() {
                ui.spinner();
                ui.label(RichText::new("Scanning your plugin folders…").size(16.0).color(pal.dim));
                return;
            }
            let (head, body) = match s {
                Status::Update => (
                    "No updates known",
                    "PluginHub compares what you have with the latest version you enter. Open a plugin's ⋮ menu on Manual Check and choose \"Set latest version…\" — when it's newer than what's installed, the plugin shows up here.",
                ),
                Status::UpToDate => ("Nothing confirmed yet", "Plugins land here once you've entered their latest version (or marked them up to date) and you're on it."),
                Status::Manual => ("Nothing to check", "No plugins match the current filters."),
                Status::Unchecked => ("All plugins have a vendor site", "Plugins whose vendor PluginHub can't identify would appear here."),
            };
            ui.label(RichText::new(head).size(20.0).strong().color(pal.text));
            ui.add_space(6.0);
            ui.add_sized([520.0, 60.0], egui::Label::new(RichText::new(body).size(14.0).color(pal.dim)).wrap());
            if s == Status::Update && self.count(Status::Manual) > 0 && ui.button("Go to Manual Check").clicked() {
                self.view = View::Status(Status::Manual);
            }
        });
    }

    fn render_groups(&mut self, ui: &mut egui::Ui, s: Status, items: Vec<&Product>) {
        let groups = self.sorted_vendors(items);
        // vendor pins float to the top
        let (mut fav, rest): (Vec<_>, Vec<_>) = groups.into_iter().partition(|(_, ps)| self.store.fav_vendors.contains(&ps[0].vendor_key));
        fav.extend(rest);
        match self.store.settings.layout {
            ViewLayout::Cards => self.cards(ui, s, fav),
            ViewLayout::List => {
                for (v, ps) in fav {
                    self.vendor_block(ui, s, &v, &ps, true);
                    ui.add_space(10.0);
                }
            }
            ViewLayout::Ledger => self.ledger(ui, s, fav),
        }
    }

    fn cards(&mut self, ui: &mut egui::Ui, s: Status, groups: Vec<(String, Vec<Product>)>) {
        let gap = 16.0;
        let avail = ui.available_width() - 4.0;
        let ncols = (((avail + gap) / (330.0 + gap)).floor() as usize).clamp(1, 6);
        let colw = (avail - gap * (ncols as f32 - 1.0)) / ncols as f32;
        let mut cols: Vec<Vec<(String, Vec<Product>)>> = vec![Vec::new(); ncols];
        let mut heights = vec![0.0f32; ncols];
        for g in groups {
            let shown = if self.expanded.contains(&g.1[0].vendor_key) { g.1.len() } else { g.1.len().min(MAX_ROWS) };
            let h = 120.0 + shown as f32 * 32.0 + if g.1.len() > shown { 24.0 } else { 0.0 };
            let i = heights.iter().enumerate().min_by(|a, b| a.1.partial_cmp(b.1).unwrap()).map(|x| x.0).unwrap_or(0);
            heights[i] += h + gap;
            cols[i].push(g);
        }
        let top = ui.cursor().min;
        let mut max_h: f32 = 0.0;
        for (ci, col) in cols.into_iter().enumerate() {
            let x = top.x + ci as f32 * (colw + gap);
            let rect = egui::Rect::from_min_size(egui::pos2(x, top.y), Vec2::new(colw, 100_000.0));
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(Layout::top_down(Align::Min)));
            child.set_width(colw);
            child.spacing_mut().item_spacing.y = gap;
            for (v, ps) in col {
                self.vendor_block(&mut child, s, &v, &ps, false);
            }
            max_h = max_h.max(child.min_rect().height());
        }
        ui.allocate_space(Vec2::new(avail, max_h));
    }

    fn vendor_block(&mut self, ui: &mut egui::Ui, s: Status, vendor: &str, ps: &[Product], list: bool) {
        let pal = self.pal();
        let vk = ps[0].vendor_key.clone();
        let domain = ps.iter().find_map(|p| p.domain.clone());
        let snoozed: Vec<&Product> = ps.iter().filter(|p| s == Status::Update && self.store.is_snoozed(&p.key)).collect();
        let paid_hidden: Vec<&Product> = ps.iter().filter(|p| s == Status::Update && !self.store.settings.show_paid && self.store.is_paid(p)).collect();
        let rows: Vec<&Product> = ps
            .iter()
            .filter(|p| !(s == Status::Update && !self.store.settings.show_snoozed && self.store.is_snoozed(&p.key)))
            .filter(|p| !(s == Status::Update && !self.store.settings.show_paid && self.store.is_paid(p)))
            .collect();
        let counted = ps.iter().filter(|p| self.counts_for(p, s)).count();
        let all_paid = s == Status::Update && !rows.is_empty() && rows.iter().all(|p| self.store.is_paid(p));
        let mut formats: Vec<Format> = ps.iter().flat_map(|p| p.formats()).collect();
        formats.sort();
        formats.dedup();

        egui::Frame::none().fill(pal.card).rounding(10.0).stroke(Stroke::new(1.0_f32, pal.line.gamma_multiply(0.6))).inner_margin(egui::Margin::same(14.0)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.spacing_mut().item_spacing = Vec2::new(8.0, 4.0);
            // header
            ui.horizontal(|ui| {
                let fav = self.store.fav_vendors.contains(&vk);
                if ui
                    .add(egui::Label::new(RichText::new(if fav { "★" } else { "☆" }).size(17.0).color(if fav { pal.gold } else { pal.faint })).sense(egui::Sense::click()))
                    .on_hover_text("Pin vendor")
                    .clicked()
                {
                    self.actions.push(Action::FavVendor(vk.clone()));
                }
                avatar(ui, vendor);
                ui.vertical(|ui| {
                    ui.horizontal(|ui| {
                        let name = if vendor.chars().count() > 18 && !list { format!("{}…", vendor.chars().take(19).collect::<String>()) } else { vendor.to_string() };
                        ui.label(RichText::new(name).size(17.0).strong().color(pal.text)).on_hover_text(vendor);
                        let fmt = self.store.settings.fmt;
                        if fmt != crate::store::FmtFilter::All {
                            badge(ui, fmt.label(), pal.accent, pal.accent_bg);
                        } else if list {
                            for f in formats.iter() {
                                let (fg, bg) = pal.fmt(*f);
                                badge(ui, f.label(), fg, bg);
                            }
                        }
                    });
                    if let Some(d) = &domain {
                        if ui.add(egui::Label::new(RichText::new(format!("{d} ↗")).size(13.0).color(pal.faint)).sense(egui::Sense::click())).clicked() {
                            self.actions.push(Action::Open(format!("https://{d}")));
                        }
                    }
                });
                ui.with_layout(Layout::right_to_left(Align::Min), |ui| {
                    if ui.add(egui::Button::new(RichText::new("⚙").size(13.0)).fill(pal.card2).rounding(10.0)).on_hover_text("Manage plugins").clicked() {
                        self.actions.push(Action::Manage(vk.clone()));
                    }
                    let (fg, bg) = match s {
                        Status::Update => (pal.red, pal.red_bg),
                        Status::UpToDate => (pal.green, pal.green_bg),
                        Status::Manual => (pal.gold, pal.gold_bg),
                        Status::Unchecked => (pal.dim, pal.card2),
                    };
                    egui::Frame::none().fill(bg).rounding(10.0).inner_margin(egui::Margin::symmetric(9.0, 2.0)).show(ui, |ui| {
                        ui.label(RichText::new(counted.to_string()).size(13.0).color(fg));
                    });
                    if all_paid {
                        badge(ui, "PAID UPGRADE", pal.gold, pal.gold_bg);
                    }
                });
            });
            ui.add_space(8.0);
            // rows
            let expanded = self.expanded.contains(&vk);
            let shown = if expanded || list { rows.len() } else { rows.len().min(MAX_ROWS) };
            if list {
                let per = ((ui.available_width() / 360.0).floor() as usize).max(1);
                let w = ui.available_width() / per as f32 - 8.0;
                for chunk in rows.chunks(per) {
                    ui.horizontal(|ui| {
                        for p in chunk {
                            ui.allocate_ui(Vec2::new(w, 30.0), |ui| {
                                ui.set_width(w);
                                self.plugin_row(ui, s, p, all_paid);
                            });
                        }
                    });
                }
            } else {
                for p in rows.iter().take(shown) {
                    self.plugin_row(ui, s, p, all_paid);
                }
                if rows.len() > shown || (expanded && rows.len() > MAX_ROWS) {
                    let t = if expanded { "− show fewer".to_string() } else { format!("+ {} more plugins ▸", rows.len() - shown) };
                    if ui.add(egui::Label::new(RichText::new(t).size(13.0).color(pal.faint)).sense(egui::Sense::click())).clicked() && !self.expanded.remove(&vk) {
                        self.expanded.insert(vk.clone());
                    }
                }
            }
            if !self.store.settings.show_snoozed && !snoozed.is_empty() {
                ui.label(RichText::new(format!("{} snoozed plugin{} hidden", snoozed.len(), if snoozed.len() == 1 { "" } else { "s" })).size(12.0).color(pal.faint));
            }
            if !paid_hidden.is_empty() {
                ui.label(RichText::new(format!("{} paid upgrade{} hidden", paid_hidden.len(), if paid_hidden.len() == 1 { "" } else { "s" })).size(12.0).color(pal.gold));
            }
            if s == Status::Manual {
                if let Some(p) = rows.iter().find(|p| self.store.manual_mark(p).map(|(n, _)| n).unwrap_or(false)) {
                    ui.label(RichText::new(format!("{} has a newer version installed since you checked", p.name)).size(12.0).color(pal.blue));
                }
            }
            ui.add_space(8.0);
            // footer
            if let Some(d) = &domain {
                let b = egui::Button::new(RichText::new("Website ↗").size(14.0).color(pal.dim)).fill(pal.card2).rounding(6.0).min_size(Vec2::new(ui.available_width(), 32.0));
                if ui.add(b).clicked() {
                    self.actions.push(Action::Open(format!("https://{d}")));
                }
            }
            if s == Status::Update {
                let ready: Vec<_> = self.install_ready().into_iter().filter(|(k, _)| rows.iter().any(|p| &p.key == k)).collect();
                if !ready.is_empty() {
                    let b = egui::Button::new(RichText::new(format!("Open downloaded installer{} ↓ ({})", if ready.len() == 1 { "" } else { "s" }, ready.len())).size(14.0).color(pal.green))
                        .fill(pal.green_bg)
                        .stroke(Stroke::new(1.0_f32, pal.green.gamma_multiply(0.4)))
                        .rounding(6.0)
                        .min_size(Vec2::new(ui.available_width(), 32.0));
                    if ui.add(b).clicked() {
                        for (_, path) in ready {
                            ops::open_path(&path);
                        }
                    }
                }
            }
        });
    }

    fn plugin_row(&mut self, ui: &mut egui::Ui, s: Status, p: &Product, card_paid: bool) {
        let pal = self.pal();
        let snoozed = s == Status::Update && self.store.is_snoozed(&p.key);
        let latest = self.store.latest.get(&p.key).cloned();
        let mm = self.store.manual_mark(p).map(|(n, m)| (n, m.clone()));
        let marked = self.store.marked_note(p).cloned();
        let w = ui.available_width();
        let resp = ui
            .allocate_ui_with_layout(Vec2::new(w, 28.0), Layout::left_to_right(Align::Center), |ui| {
                ui.set_min_height(28.0);
                let mut name_col = if snoozed { pal.faint } else { pal.text };
                if let Some((newer, _)) = &mm {
                    name_col = if *newer { pal.blue } else { pal.green };
                }
                if self.store.fav_products.contains(&p.key) {
                    ui.label(RichText::new("★").color(pal.gold));
                }
                let max_chars = ((w - 150.0) / 8.0).max(8.0) as usize;
                let nm = if p.name.chars().count() > max_chars { format!("{}…", p.name.chars().take(max_chars - 1).collect::<String>()) } else { p.name.clone() };
                ui.label(RichText::new(nm).size(15.0).color(name_col)).on_hover_text(format!("{}\n{}", p.name, p.files.iter().map(|f| f.path.display().to_string()).collect::<Vec<_>>().join("\n")));
                if self.store.settings.category_labels {
                    ui.label(RichText::new(self.store.category(p)).size(11.0).color(pal.faint));
                }
                if self.store.settings.show_intel && p.intel_only && cfg!(target_arch = "aarch64") {
                    badge(ui, "INTEL ONLY", pal.gold, pal.gold_bg);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let menu = ui.add(egui::Button::new(RichText::new("⋮").size(15.0).color(pal.dim)).frame(false));
                    let pop = ui.make_persistent_id(("rowmenu", &p.key));
                    if menu.clicked() {
                        ui.memory_mut(|m| m.toggle_popup(pop));
                    }
                    egui::popup::popup_below_widget(ui, pop, &menu, egui::PopupCloseBehavior::CloseOnClickOutside, |ui| {
                        ui.set_min_width(250.0);
                        self.row_menu(ui, s, p);
                    });
                    match s {
                        Status::Update => {
                            if let Some(l) = &latest {
                                ui.label(RichText::new(&l.version).size(14.0).strong().color(if snoozed { pal.faint } else { pal.red }));
                                if l.paid && !card_paid {
                                    badge(ui, "PAID UPGRADE", pal.gold, pal.gold_bg);
                                }
                            }
                            ui.label(RichText::new(&p.version).size(14.0).color(pal.faint));
                            if snoozed {
                                let until = self.store.snoozes.get(&p.key).and_then(|z| z.until).map(|u| format!("until {}", ops::date(u))).unwrap_or_else(|| "until turned off".into());
                                ui.label(RichText::new(format!("zZ snoozed {until}")).size(11.0).color(pal.faint));
                            }
                        }
                        Status::UpToDate => {
                            ui.label(RichText::new(&p.version).size(14.0).color(pal.green));
                            if let Some(m) = &marked {
                                ui.label(RichText::new(format!("Marked up to date {} (v{})", ops::date(m.at), m.latest.clone().unwrap_or_default())).size(11.0).color(pal.faint));
                            }
                        }
                        Status::Manual => {
                            ui.label(RichText::new(&p.version).size(14.0).color(pal.gold));
                            if let Some((newer, m)) = &mm {
                                let t = if *newer { format!("newer installed · checked {}", ops::date(m.at)) } else { format!("checked {}", ops::date(m.at)) };
                                ui.label(RichText::new(t).size(11.0).color(if *newer { pal.blue } else { pal.green }));
                            }
                        }
                        Status::Unchecked => {
                            ui.label(RichText::new(&p.version).size(14.0).color(pal.dim));
                        }
                    }
                });
            })
            .response;
        let resp = ui.interact(resp.rect, ui.make_persistent_id(("row", &p.key)), egui::Sense::click());
        resp.context_menu(|ui| {
            ui.set_min_width(250.0);
            self.row_menu(ui, s, p);
        });
    }

    pub fn row_menu(&mut self, ui: &mut egui::Ui, s: Status, p: &Product) {
        let pal = self.pal();
        let k = p.key.clone();
        ui.label(RichText::new(&p.name).strong().color(pal.dim));
        ui.separator();
        let cat = self.store.category(p);
        ui.menu_button(format!("● Category · {cat}"), |ui| {
            for (c, col) in CATEGORIES {
                ui.horizontal(|ui| {
                    crate::app::dot(ui, rgb(col), 4.0);
                    if ui.selectable_label(cat == c, c).clicked() {
                        self.actions.push(Action::Category(k.clone(), c.to_string()));
                        ui.close_menu();
                    }
                });
            }
        });
        let my_tags: Vec<String> = self.store.tags.iter().filter(|t| t.members.contains(&k)).map(|t| t.name.clone()).collect();
        ui.menu_button(format!("■ Tags · {}", if my_tags.is_empty() { "none".into() } else { my_tags.join(", ") }), |ui| {
            for (i, t) in self.store.tags.clone().iter().enumerate() {
                let mut on = t.members.contains(&k);
                if ui.checkbox(&mut on, &t.name).changed() {
                    self.actions.push(Action::ToggleTag(i, k.clone()));
                }
            }
            if ui.button("＋ New tag…").clicked() {
                self.modal_next = Some(Modal::NewTag(String::new()));
                ui.close_menu();
            }
        });
        ui.separator();
        let mut out: Vec<Action> = Vec::new();
        let click = |ui: &mut egui::Ui, out: &mut Vec<Action>, t: &str, fill: Option<Color32>, a: Action| {
            let b = match fill {
                Some(f) => egui::Button::new(t).fill(f),
                None => egui::Button::new(t),
            };
            if ui.add(b.min_size(Vec2::new(240.0, 0.0))).clicked() {
                out.push(a);
                ui.close_menu();
            }
        };
        click(ui, &mut out, "Set latest version…", None, Action::SetLatest(k.clone()));
        if self.store.latest.contains_key(&k) {
            click(ui, &mut out, "Forget latest version", None, Action::ClearLatest(k.clone()));
        }
        match s {
            Status::Update => click(ui, &mut out, "Mark as up to date", Some(pal.green_bg), Action::Mark(k.clone())),
            Status::UpToDate if self.store.marked_note(p).is_some() => click(ui, &mut out, "Unmark up to date", None, Action::Unmark(k.clone())),
            Status::Manual | Status::Unchecked => {
                if self.store.marks.contains_key(&k) {
                    click(ui, &mut out, "Unmark checked", None, Action::Unmark(k.clone()));
                } else {
                    click(ui, &mut out, "Mark up to date (checked today)", Some(pal.green_bg), Action::Mark(k.clone()));
                }
            }
            _ => {}
        }
        click(ui, &mut out, "Move to Unused…", Some(pal.gold_bg), Action::FilesFor(FileOp::Move, vec![k.clone()]));
        click(ui, &mut out, &format!("Uninstall (Move to {})…", ops::words::TRASH), Some(pal.red_bg), Action::FilesFor(FileOp::Trash, vec![k.clone()]));
        ui.separator();
        click(ui, &mut out, &format!("Reveal in {}", ops::words::FILE_MANAGER), None, Action::Reveal(k.clone()));
        click(ui, &mut out, if self.store.fav_products.contains(&k) { "Unpin plugin" } else { "Pin plugin ★" }, None, Action::FavProduct(k.clone()));
        click(ui, &mut out, "Hide plugin", None, Action::HideProduct(k.clone()));
        click(ui, &mut out, "License Key Vault…", None, Action::Vault(p.vendor.clone()));
        if s == Status::Update {
            ui.separator();
            if self.store.is_snoozed(&k) {
                click(ui, &mut out, "Stop snoozing (show update)", None, Action::Unsnooze(k.clone()));
            } else {
                ui.menu_button("Snooze update", |ui| {
                    let week = crate::store::now() + 7 * 86400;
                    let month = crate::store::now() + 30 * 86400;
                    if ui.button("Snooze for 1 week").clicked() {
                        out.push(Action::Snooze(k.clone(), Some(week)));
                        ui.close_menu();
                    }
                    if ui.button("Snooze for 1 month").clicked() {
                        out.push(Action::Snooze(k.clone(), Some(month)));
                        ui.close_menu();
                    }
                    if ui.button("Snooze until… (choose date)").clicked() {
                        out.push(Action::SnoozeDate(k.clone()));
                        ui.close_menu();
                    }
                    if ui.button("Snooze until I turn it off").clicked() {
                        out.push(Action::Snooze(k.clone(), None));
                        ui.close_menu();
                    }
                });
            }
            click(ui, &mut out, if self.store.settings.show_snoozed { "Hide snoozed plugins" } else { "Show snoozed plugins" }, None, Action::ToggleShowSnoozed);
        }
        self.actions.extend(out);
    }

    fn ledger(&mut self, ui: &mut egui::Ui, s: Status, groups: Vec<(String, Vec<Product>)>) {
        let pal = self.pal();
        // per-vendor numbers across all statuses
        let scan = self.scan.clone();
        let mut rows: Vec<(String, String, usize, usize, usize, Vec<Format>, bool)> = groups
            .iter()
            .map(|(v, ps)| {
                let vk = ps[0].vendor_key.clone();
                let all: Vec<&Product> = scan.products.iter().filter(|p| p.vendor_key == vk && self.visible(p)).collect();
                let u = all.iter().filter(|p| self.counts_for(p, Status::Update)).count();
                let ok = all.iter().filter(|p| self.store.status(p) == Status::UpToDate).count();
                let m = all.iter().filter(|p| self.store.status(p) == Status::Manual).count();
                let mut f: Vec<Format> = all.iter().flat_map(|p| p.formats()).collect();
                f.sort();
                f.dedup();
                let paid = s == Status::Update && ps.iter().all(|p| self.store.is_paid(p));
                (v.clone(), vk, u, ok, m, f, paid)
            })
            .collect();
        let (col, desc) = self.ledger_sort;
        match col {
            1 => rows.sort_by_key(|r| r.2),
            2 => rows.sort_by_key(|r| r.3),
            3 => rows.sort_by_key(|r| r.4),
            _ => {}
        }
        if desc {
            rows.reverse();
        }
        let w = ui.available_width();
        let colx = [0.0, w - 640.0, w - 530.0, w - 420.0, w - 340.0];
        let header = |ui: &mut egui::Ui, app: &mut App| {
            let (r, _) = ui.allocate_exact_size(Vec2::new(w, 30.0), egui::Sense::hover());
            for (i, t) in ["VENDOR", "UPDATES", "UP TO DATE", "MANUAL", "FORMATS"].iter().enumerate() {
                let arrow = if app.ledger_sort.0 as usize == i {
                    if app.ledger_sort.1 {
                        " ▾"
                    } else {
                        " ▴"
                    }
                } else {
                    ""
                };
                let rect = egui::Rect::from_min_size(egui::pos2(r.left() + 40.0 + colx[i], r.top()), Vec2::new(100.0, 30.0));
                let resp = ui.interact(rect, ui.make_persistent_id(("lh", i)), egui::Sense::click());
                ui.painter().text(rect.left_center(), egui::Align2::LEFT_CENTER, format!("{t}{arrow}"), egui::FontId::proportional(12.0), if i == 0 { pal.text } else { pal.dim });
                if resp.clicked() && i < 4 {
                    if app.ledger_sort.0 as usize == i {
                        app.ledger_sort.1 = !app.ledger_sort.1;
                    } else {
                        app.ledger_sort = (i as u8, i > 0);
                    }
                }
            }
        };
        header(ui, self);
        ui.separator();
        for (v, vk, u, ok, m, fmts, paid) in rows {
            let open = self.ledger_open.contains(&vk);
            let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 50.0), egui::Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(r, 6.0, pal.card);
            }
            let fav = self.store.fav_vendors.contains(&vk);
            let star = egui::Rect::from_center_size(egui::pos2(r.left() + 22.0, r.center().y), Vec2::splat(20.0));
            ui.painter().text(star.center(), egui::Align2::CENTER_CENTER, if fav { "★" } else { "☆" }, egui::FontId::proportional(16.0), if fav { pal.gold } else { pal.faint });
            let g = ui.painter().layout_no_wrap(v.clone(), egui::FontId::proportional(16.0), pal.text);
            let gw = g.size().x;
            ui.painter().galley(egui::pos2(r.left() + 40.0, r.center().y - g.size().y / 2.0), g, pal.text);
            if paid {
                let br = egui::Rect::from_min_size(egui::pos2(r.left() + 52.0 + gw, r.center().y - 10.0), Vec2::new(110.0, 20.0));
                ui.painter().rect_filled(br, 4.0, pal.gold_bg);
                ui.painter().text(br.center(), egui::Align2::CENTER_CENTER, "PAID UPGRADE", egui::FontId::proportional(11.0), pal.gold);
            }
            for (i, (n, c)) in [(u, pal.red), (ok, pal.green), (m, pal.gold)].iter().enumerate() {
                if *n > 0 {
                    ui.painter().text(egui::pos2(r.left() + 70.0 + colx[i + 1], r.center().y), egui::Align2::CENTER_CENTER, n.to_string(), egui::FontId::proportional(15.0), *c);
                }
            }
            let mut x = r.left() + 40.0 + colx[4];
            for f in fmts {
                let (fg, bg) = pal.fmt(f);
                let g = ui.painter().layout_no_wrap(f.label().to_string(), egui::FontId::proportional(11.5), fg);
                let br = egui::Rect::from_min_size(egui::pos2(x, r.center().y - 10.0), Vec2::new(g.size().x + 12.0, 20.0));
                ui.painter().rect_filled(br, 4.0, bg);
                ui.painter().galley(egui::pos2(x + 6.0, r.center().y - g.size().y / 2.0), g, fg);
                x += br.width() + 5.0;
            }
            ui.painter().text(egui::pos2(r.right() - 24.0, r.center().y), egui::Align2::CENTER_CENTER, if open { "⌄" } else { "›" }, egui::FontId::proportional(18.0), pal.dim);
            ui.painter().hline(r.x_range(), r.bottom(), Stroke::new(1.0_f32, pal.line.gamma_multiply(0.6)));
            if resp.clicked() {
                if resp.interact_pointer_pos().map(|p| star.contains(p)).unwrap_or(false) {
                    self.actions.push(Action::FavVendor(vk.clone()));
                } else if !self.ledger_open.remove(&vk) {
                    self.ledger_open.insert(vk.clone());
                }
            }
            if open {
                if let Some((_, ps)) = groups.iter().find(|(_, ps)| ps[0].vendor_key == vk) {
                    let ps = ps.clone();
                    ui.indent(("lo", &vk), |ui| {
                        for p in &ps {
                            self.plugin_row(ui, s, p, false);
                        }
                    });
                }
            }
        }
    }

    fn all_plugins(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        let scan = self.scan.clone();
        let intel_n = scan.products.iter().filter(|p| p.intel_only && self.visible(p)).count();
        self.header_strip(ui, "All Plugins", pal.text, |app, ui| {
            if ui.button("Back to tabs").clicked() {
                app.view = View::Status(Status::Update);
            }
            if ui.button("Export Marked").clicked() {
                app.modal = Modal::ExportMarked;
            }
            if intel_n > 0 {
                let on = app.intel_only_filter;
                if ui.add(egui::Button::new(RichText::new(format!("Intel only ({intel_n})")).color(pal.gold)).fill(if on { pal.gold_bg } else { pal.card2 })).clicked() {
                    app.intel_only_filter = !on;
                }
            }
        });
        self.chips_row(ui);
        let items: Vec<&Product> = scan.products.iter().filter(|p| self.visible(p) && (!self.intel_only_filter || p.intel_only)).collect();
        ui.add_space(6.0);
        ui.label(RichText::new(format!("{} plugins", items.len())).color(pal.dim));
        let w = ui.available_width();
        let cols = [0.0, w * 0.34, w * 0.55, w * 0.72, w * 0.84];
        let (hr, _) = ui.allocate_exact_size(Vec2::new(w, 26.0), egui::Sense::hover());
        for (i, t) in ["NAME", "VENDOR", "FORMATS", "VERSION", "STATUS"].iter().enumerate() {
            ui.painter().text(egui::pos2(hr.left() + 10.0 + cols[i], hr.center().y), egui::Align2::LEFT_CENTER, *t, egui::FontId::proportional(12.0), pal.dim);
        }
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show_rows(ui, 32.0, items.len(), |ui, range| {
            for p in &items[range] {
                let st = self.store.status(p);
                let (r, resp) = ui.allocate_exact_size(Vec2::new(w, 32.0), egui::Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(r, 4.0, pal.card);
                }
                let y = r.center().y;
                let f = egui::FontId::proportional(14.0);
                ui.painter().text(egui::pos2(r.left() + 10.0, y), egui::Align2::LEFT_CENTER, ellipsize(&p.name, 40), f.clone(), pal.text);
                ui.painter().text(egui::pos2(r.left() + 10.0 + cols[1], y), egui::Align2::LEFT_CENTER, ellipsize(&p.vendor, 26), f.clone(), pal.dim);
                let mut x = r.left() + 10.0 + cols[2];
                for fm in p.formats() {
                    let (fg, bg) = pal.fmt(fm);
                    let g = ui.painter().layout_no_wrap(fm.label().to_string(), egui::FontId::proportional(11.0), fg);
                    let br = egui::Rect::from_min_size(egui::pos2(x, y - 9.0), Vec2::new(g.size().x + 10.0, 18.0));
                    ui.painter().rect_filled(br, 4.0, bg);
                    ui.painter().galley(egui::pos2(x + 5.0, y - g.size().y / 2.0), g, fg);
                    x += br.width() + 4.0;
                }
                ui.painter().text(egui::pos2(r.left() + 10.0 + cols[3], y), egui::Align2::LEFT_CENTER, &p.version, f.clone(), pal.dim);
                let mut stt = st.label().to_string();
                if p.intel_only && cfg!(target_arch = "aarch64") {
                    stt += " · Intel only";
                }
                ui.painter().text(egui::pos2(r.left() + 10.0 + cols[4], y), egui::Align2::LEFT_CENTER, stt, egui::FontId::proportional(13.0), pal.status(st));
                let p2 = (*p).clone();
                resp.context_menu(|ui| {
                    ui.set_min_width(250.0);
                    self.row_menu(ui, st, &p2);
                });
            }
        });
    }

    fn hidden_view(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        self.header_strip(ui, "Hidden", pal.blue, |_, _| {});
        ui.add_space(10.0);
        egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
            ui.label(RichText::new("Hidden vendors").strong());
            let vendors: Vec<String> = self.store.hidden_vendors.iter().cloned().collect();
            if vendors.is_empty() {
                ui.label(RichText::new("None").color(pal.dim));
            }
            for vk in vendors {
                let name = self.scan.products.iter().find(|p| p.vendor_key == vk).map(|p| p.vendor.clone()).unwrap_or(vk.clone());
                ui.horizontal(|ui| {
                    ui.label(&name);
                    if ui.button("Unhide").clicked() {
                        self.store.hidden_vendors.remove(&vk);
                        self.store.save();
                    }
                });
            }
            ui.add_space(12.0);
            ui.label(RichText::new("Hidden plugins").strong());
            let prods: Vec<String> = self.store.hidden_products.iter().cloned().collect();
            if prods.is_empty() {
                ui.label(RichText::new("None").color(pal.dim));
            }
            for k in prods {
                let name = self.product(&k).map(|p| format!("{} — {}", p.name, p.vendor)).unwrap_or(k.clone());
                ui.horizontal(|ui| {
                    ui.label(&name);
                    if ui.button("Unhide").clicked() {
                        self.store.hidden_products.remove(&k);
                        self.store.save();
                    }
                });
            }
        });
    }

    fn tag_manager(&mut self, ui: &mut egui::Ui) {
        let pal = self.pal();
        self.header_strip(ui, "Tag Manager", pal.gold, |app, ui| {
            if ui.button("＋ New tag").clicked() {
                app.modal = Modal::NewTag(String::new());
            }
        });
        ui.add_space(10.0);
        let sel = self.tools.tag_selected;
        ui.columns(2, |cols| {
            let ui = &mut cols[0];
            ui.label(RichText::new("YOUR TAGS").small().color(pal.faint));
            let mut remove = None;
            let mut swap = None;
            let n = self.store.tags.len();
            for i in 0..n {
                ui.horizontal(|ui| {
                    let mut on = sel == Some(i);
                    if ui.checkbox(&mut on, "").changed() {
                        self.tools.tag_selected = if on { Some(i) } else { None };
                    }
                    let t = &mut self.store.tags[i];
                    let mut c = rgb(t.color);
                    if ui.color_edit_button_srgba(&mut c).changed() {
                        t.color = [c.r(), c.g(), c.b()];
                    }
                    ui.add(egui::TextEdit::singleline(&mut t.name).desired_width(160.0));
                    ui.label(RichText::new(t.members.len().to_string()).color(pal.dim));
                    if ui.small_button("↑").clicked() && i > 0 {
                        swap = Some((i, i - 1));
                    }
                    if ui.small_button("↓").clicked() && i + 1 < n {
                        swap = Some((i, i + 1));
                    }
                    if ui.small_button("Delete").clicked() {
                        remove = Some(i);
                    }
                });
            }
            if let Some((a, b)) = swap {
                self.store.tags.swap(a, b);
                self.tools.tag_selected = Some(b);
            }
            if let Some(i) = remove {
                self.store.tags.remove(i);
                self.tools.tag_selected = None;
            }
            if n == 0 {
                ui.label(RichText::new("No tags yet. A tag is any group you want: a mix chain, a client's rig, your favourites.").color(pal.dim));
            }
            if ui.button("Save tags").clicked() {
                self.store.save();
            }

            let ui = &mut cols[1];
            match self.tools.tag_selected.filter(|i| *i < self.store.tags.len()) {
                None => {
                    ui.label(RichText::new("Check a tag on the left to see and edit what's in it.").color(pal.dim));
                }
                Some(ti) => {
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(format!("Plugins in “{}”", self.store.tags[ti].name)).strong());
                        ui.add(egui::TextEdit::singleline(&mut self.tools.tag_search).hint_text("Filter…").desired_width(180.0));
                    });
                    let q = self.tools.tag_search.to_lowercase();
                    let scan = self.scan.clone();
                    let items: Vec<&Product> =
                        scan.products.iter().filter(|p| !self.store.is_hidden(p) && (q.is_empty() || p.name.to_lowercase().contains(&q) || p.vendor.to_lowercase().contains(&q))).collect();
                    let groups = self.sorted_vendors(items);
                    egui::ScrollArea::vertical().auto_shrink([false; 2]).show(ui, |ui| {
                        for (v, ps) in groups {
                            ui.horizontal(|ui| {
                                ui.label(RichText::new(&v).strong());
                                if ui.small_button("Add all").clicked() {
                                    for p in &ps {
                                        self.store.tags[ti].members.insert(p.key.clone());
                                    }
                                    self.store.save();
                                }
                            });
                            for p in &ps {
                                ui.horizontal(|ui| {
                                    ui.add_space(14.0);
                                    let added = self.store.tags[ti].members.contains(&p.key);
                                    let label = if added { RichText::new("Added ✓").color(pal.green) } else { RichText::new("Add").color(pal.dim) };
                                    if ui.add(egui::Button::new(label).min_size(Vec2::new(70.0, 0.0))).clicked() {
                                        if added {
                                            self.store.tags[ti].members.remove(&p.key);
                                        } else {
                                            self.store.tags[ti].members.insert(p.key.clone());
                                        }
                                        self.store.save();
                                    }
                                    ui.label(&p.name);
                                });
                            }
                        }
                    });
                }
            }
        });
    }
}

pub fn ellipsize(s: &str, n: usize) -> String {
    if s.chars().count() > n {
        format!("{}…", s.chars().take(n - 1).collect::<String>())
    } else {
        s.to_string()
    }
}

fn toggle_label(ui: &mut egui::Ui, pal: &Pal, label: &str, on: &mut bool) {
    let r = ui.add(egui::Label::new(RichText::new(if *on { "●" } else { "○" }).color(if *on { pal.gold } else { pal.dim })).sense(egui::Sense::click()));
    let r2 = ui.add(egui::Label::new(RichText::new(label).size(13.0).strong().color(pal.text).extra_letter_spacing(1.4)).sense(egui::Sense::click()));
    if r.clicked() || r2.clicked() {
        *on = !*on;
    }
    ui.add_space(14.0);
}

fn avatar(ui: &mut egui::Ui, vendor: &str) {
    let initials: String = {
        let words: Vec<&str> = vendor.split_whitespace().filter(|w| w.chars().next().map(|c| c.is_alphanumeric()).unwrap_or(false)).collect();
        let mut s: String = words.iter().take(2).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase();
        if s.is_empty() {
            s = "?".into();
        }
        s
    };
    let h = vendor.bytes().fold(7u32, |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let hues = [
        Color32::from_rgb(0x4a, 0x3a, 0x2a),
        Color32::from_rgb(0x2e, 0x30, 0x52),
        Color32::from_rgb(0x4a, 0x2a, 0x2e),
        Color32::from_rgb(0x2a, 0x45, 0x38),
        Color32::from_rgb(0x2a, 0x3c, 0x52),
        Color32::from_rgb(0x45, 0x2a, 0x4a),
    ];
    let fgs = [
        Color32::from_rgb(0xe8, 0xb0, 0x60),
        Color32::from_rgb(0xa9, 0xa1, 0xf5),
        Color32::from_rgb(0xf2, 0x8b, 0x82),
        Color32::from_rgb(0x6d, 0xd8, 0x97),
        Color32::from_rgb(0x7c, 0xb8, 0xff),
        Color32::from_rgb(0xe0, 0x9b, 0xf0),
    ];
    let i = (h as usize) % hues.len();
    let (r, _) = ui.allocate_exact_size(Vec2::splat(40.0), egui::Sense::hover());
    ui.painter().rect_filled(r, 8.0, hues[i]);
    ui.painter().text(r.center(), egui::Align2::CENTER_CENTER, initials, egui::FontId::proportional(14.0), fgs[i]);
}
