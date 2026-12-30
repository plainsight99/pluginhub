//! Everything the person sets (latest versions, marks, snoozes, tags…) saved as JSON.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use crate::scanner::{ver_behind, Product};

pub fn now() -> i64 {
    chrono::Utc::now().timestamp()
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Latest {
    pub version: String,
    #[serde(default)]
    pub paid: bool,
    #[serde(default)]
    pub set_at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Mark {
    /// latest version known when marked (update rows) – the mark lapses when a newer one appears
    pub latest: Option<String>,
    /// installed version when marked (manual-check rows) – a newer install flags the row blue
    pub installed: String,
    pub at: i64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Snooze {
    /// None = until turned off
    pub until: Option<i64>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Tag {
    pub name: String,
    pub color: [u8; 3],
    pub members: BTreeSet<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct BatchList {
    pub name: String,
    pub paths: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct VaultEntry {
    pub id: String,
    pub vendor: String,
    pub product: String,
    #[serde(default)]
    pub notes: String,
    #[serde(default)]
    pub purchased: String,
    #[serde(default)]
    pub file_name: Option<String>,
    pub added: i64,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    Cards,
    List,
    Ledger,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SortMode {
    #[default]
    AZ,
    Newest,
    Oldest,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum FmtFilter {
    #[default]
    All,
    Aax,
    Au,
    Vst,
    Vst3,
    Vst2,
    Clap,
}

impl FmtFilter {
    pub fn label(self) -> &'static str {
        match self {
            FmtFilter::All => "All",
            FmtFilter::Aax => "AAX",
            FmtFilter::Au => "AU",
            FmtFilter::Vst => "VST",
            FmtFilter::Vst3 => "VST3",
            FmtFilter::Vst2 => "VST2",
            FmtFilter::Clap => "CLAP",
        }
    }
    pub fn matches(self, f: crate::scanner::Format) -> bool {
        use crate::scanner::Format::*;
        match self {
            FmtFilter::All => true,
            FmtFilter::Aax => f == Aax,
            FmtFilter::Au => f == Au,
            FmtFilter::Vst => f == Vst3 || f == Vst2,
            FmtFilter::Vst3 => f == Vst3,
            FmtFilter::Vst2 => f == Vst2,
            FmtFilter::Clap => f == Clap,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Settings {
    pub layout: Layout,
    pub sort: SortMode,
    pub fmt: FmtFilter,
    pub show_paid: bool,
    pub show_intel: bool,
    pub show_snoozed: bool,
    pub dark: bool,
    pub text_scale: f32,
    pub category_labels: bool,
    pub dup_alerts: bool,
    pub intel_banner_dismissed: bool,
    pub custom_paths: BTreeMap<String, Vec<String>>,
    pub sidebar_width: f32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            layout: Layout::Cards,
            sort: SortMode::AZ,
            fmt: FmtFilter::All,
            show_paid: true,
            show_intel: true,
            show_snoozed: true,
            dark: true,
            text_scale: 1.0,
            category_labels: false,
            dup_alerts: true,
            intel_banner_dismissed: false,
            custom_paths: BTreeMap::new(),
            sidebar_width: 240.0,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Store {
    pub latest: BTreeMap<String, Latest>,
    pub marks: BTreeMap<String, Mark>,
    pub snoozes: BTreeMap<String, Snooze>,
    pub hidden_vendors: BTreeSet<String>,
    pub hidden_products: BTreeSet<String>,
    pub fav_vendors: BTreeSet<String>,
    pub fav_products: BTreeSet<String>,
    pub tags: Vec<Tag>,
    pub cat_override: BTreeMap<String, String>,
    pub cat_colors: BTreeMap<String, [u8; 3]>,
    pub batch_lists: Vec<BatchList>,
    pub vault: Vec<VaultEntry>,
    pub settings: Settings,
    pub last_scan: Option<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Update,
    UpToDate,
    Manual,
    Unchecked,
}

impl Status {
    pub fn label(self) -> &'static str {
        match self {
            Status::Update => "Updates Available",
            Status::UpToDate => "Up to Date",
            Status::Manual => "Manual Check",
            Status::Unchecked => "Unchecked",
        }
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(d) = std::env::var("PLUGINHUB_DATA_DIR") {
        return PathBuf::from(d);
    }
    dirs::data_dir().unwrap_or_else(|| PathBuf::from(".")).join("PluginHub Rebuild")
}

impl Store {
    pub fn load() -> Store {
        let p = data_dir().join("state.json");
        std::fs::read_to_string(p).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }

    pub fn save(&self) {
        let d = data_dir();
        let _ = std::fs::create_dir_all(&d);
        if let Ok(s) = serde_json::to_string_pretty(self) {
            let tmp = d.join("state.json.tmp");
            if std::fs::write(&tmp, s).is_ok() {
                let _ = std::fs::rename(tmp, d.join("state.json"));
            }
        }
    }

    pub fn status(&self, p: &Product) -> Status {
        if let Some(l) = self.latest.get(&p.key) {
            if ver_behind(&p.version, &l.version) {
                if let Some(m) = self.marks.get(&p.key) {
                    if let Some(ml) = &m.latest {
                        if !ver_behind(ml, &l.version) {
                            return Status::UpToDate;
                        }
                    }
                }
                Status::Update
            } else {
                Status::UpToDate
            }
        } else if p.domain.is_some() {
            Status::Manual
        } else {
            Status::Unchecked
        }
    }

    /// The marked note on an Up-to-date row that only got there via a mark.
    pub fn marked_note(&self, p: &Product) -> Option<&Mark> {
        let l = self.latest.get(&p.key)?;
        if ver_behind(&p.version, &l.version) {
            self.marks.get(&p.key)
        } else {
            None
        }
    }

    /// Manual-check mark: Some(true) = newer installed since checked.
    pub fn manual_mark(&self, p: &Product) -> Option<(bool, &Mark)> {
        if self.latest.contains_key(&p.key) {
            return None;
        }
        let m = self.marks.get(&p.key)?;
        Some((ver_behind(&m.installed, &p.version), m))
    }

    pub fn is_snoozed(&self, key: &str) -> bool {
        match self.snoozes.get(key) {
            Some(s) => s.until.map(|u| u > now()).unwrap_or(true),
            None => false,
        }
    }

    pub fn is_paid(&self, p: &Product) -> bool {
        self.latest.get(&p.key).map(|l| l.paid).unwrap_or(false)
    }

    pub fn mark(&mut self, p: &Product) {
        self.snoozes.remove(&p.key);
        let latest = self.latest.get(&p.key).map(|l| l.version.clone());
        self.marks.insert(p.key.clone(), Mark { latest, installed: p.version.clone(), at: now() });
    }

    pub fn snooze(&mut self, key: &str, until: Option<i64>) {
        self.marks.remove(key);
        self.snoozes.insert(key.to_string(), Snooze { until });
    }

    pub fn is_hidden(&self, p: &Product) -> bool {
        self.hidden_vendors.contains(&p.vendor_key) || self.hidden_products.contains(&p.key)
    }

    pub fn is_fav(&self, p: &Product) -> bool {
        self.fav_vendors.contains(&p.vendor_key) || self.fav_products.contains(&p.key)
    }

    pub fn category(&self, p: &Product) -> String {
        self.cat_override.get(&p.key).cloned().unwrap_or_else(|| crate::scanner::guess_category(&p.name).to_string())
    }
}
