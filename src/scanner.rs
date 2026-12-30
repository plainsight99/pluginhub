//! Finds installed audio plugins on disk and reads their bundle metadata.

use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Format {
    Aax,
    Au,
    Vst3,
    Vst2,
    Clap,
}

impl Format {
    pub const ALL: [Format; 5] = [Format::Aax, Format::Au, Format::Vst3, Format::Vst2, Format::Clap];
    pub fn label(self) -> &'static str {
        match self {
            Format::Aax => "AAX",
            Format::Au => "AU",
            Format::Vst3 => "VST3",
            Format::Vst2 => "VST2",
            Format::Clap => "CLAP",
        }
    }
    pub fn key(self) -> &'static str {
        self.label()
    }
    /// Formats that exist on this OS (AU is macOS only; AAX has no Linux build).
    pub fn native() -> &'static [Format] {
        #[cfg(target_os = "macos")]
        return &Format::ALL;
        #[cfg(target_os = "windows")]
        return &[Format::Aax, Format::Vst3, Format::Vst2, Format::Clap];
        #[cfg(all(unix, not(target_os = "macos")))]
        return &[Format::Vst3, Format::Vst2, Format::Clap];
    }

    /// File/bundle extension of this format on this OS.
    pub fn ext(self) -> &'static str {
        match self {
            Format::Aax => "aaxplugin",
            Format::Au => "component",
            Format::Vst3 => "vst3",
            Format::Vst2 if cfg!(target_os = "windows") => "dll",
            Format::Vst2 if cfg!(target_os = "macos") => "vst",
            Format::Vst2 => "so",
            Format::Clap => "clap",
        }
    }

    /// Standard install folders for this format on this OS: system-wide first, then per-user.
    pub fn default_dirs(self) -> Vec<PathBuf> {
        let home = dirs::home_dir().unwrap_or_default();
        #[cfg(target_os = "macos")]
        let v = {
            let rel = match self {
                Format::Aax => "Library/Application Support/Avid/Audio/Plug-Ins",
                Format::Au => "Library/Audio/Plug-Ins/Components",
                Format::Vst3 => "Library/Audio/Plug-Ins/VST3",
                Format::Vst2 => "Library/Audio/Plug-Ins/VST",
                Format::Clap => "Library/Audio/Plug-Ins/CLAP",
            };
            vec![PathBuf::from("/").join(rel), home.join(rel)]
        };
        #[cfg(target_os = "windows")]
        let v = {
            let env = |k: &str, d: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_else(|| PathBuf::from(d));
            let common = env("COMMONPROGRAMFILES", r"C:\Program Files\Common Files");
            let progs = env("PROGRAMFILES", r"C:\Program Files");
            let local = dirs::data_local_dir().unwrap_or_else(|| home.join(r"AppData\Local")).join(r"Programs\Common");
            match self {
                Format::Aax => vec![common.join(r"Avid\Audio\Plug-Ins")],
                Format::Au => vec![],
                Format::Vst3 => vec![common.join("VST3"), local.join("VST3")],
                // VST2 has no official folder on Windows; these are the usual ones.
                Format::Vst2 => vec![progs.join("VSTPlugins"), progs.join(r"Steinberg\VSTPlugins"), common.join("VST2"), common.join(r"Steinberg\VST2")],
                Format::Clap => vec![common.join("CLAP"), local.join("CLAP")],
            }
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        let v = {
            let sys = |d: &str| ["/usr/lib", "/usr/local/lib"].iter().map(|r| PathBuf::from(r).join(d)).collect::<Vec<_>>();
            match self {
                Format::Aax | Format::Au => vec![],
                Format::Vst3 => [sys("vst3"), vec![home.join(".vst3")]].concat(),
                Format::Vst2 => [sys("vst"), sys("lxvst"), vec![home.join(".vst"), home.join(".lxvst")]].concat(),
                Format::Clap => [sys("clap"), vec![home.join(".clap")]].concat(),
            }
        };
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arch {
    Universal,
    Arm,
    Intel,
    Unknown,
}

/// One plugin file (bundle) on disk.
#[derive(Clone, Debug)]
pub struct PluginFile {
    pub name: String,
    pub format: Format,
    pub path: PathBuf,
    pub bundle_id: Option<String>,
    pub version: String,
    pub vendor: String,
    pub domain: Option<String>,
    pub mtime: i64,
    pub arch: Arch,
    pub unused: bool,
    pub root: PathBuf,
}

/// One product: the same plugin name from one vendor across formats.
#[derive(Clone, Debug)]
pub struct Product {
    pub key: String,
    pub name: String,
    pub vendor: String,
    pub vendor_key: String,
    pub domain: Option<String>,
    pub version: String,
    pub files: Vec<PluginFile>,
    pub mtime: i64,
    pub intel_only: bool,
}

impl Product {
    pub fn formats(&self) -> Vec<Format> {
        let mut f: Vec<Format> = self.files.iter().map(|f| f.format).collect();
        f.sort();
        f.dedup();
        f
    }
}

#[derive(Default, Clone)]
pub struct ScanResult {
    pub products: Vec<Product>,
    pub unused: Vec<PluginFile>,
    pub all_files: Vec<PluginFile>,
    pub roots: Vec<(Format, PathBuf)>,
}

pub fn compact(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

/// The numeric parts of a version string.
pub fn nums(s: &str) -> Vec<u64> {
    s.split(|c: char| !c.is_ascii_digit()).filter(|x| !x.is_empty()).filter_map(|x| x.parse().ok()).collect()
}

/// True when `installed` is older than `latest`. Missing parts count as 0, but an installed
/// version that is just a shorter form of the latest (2+ parts) is not behind.
pub fn ver_behind(installed: &str, latest: &str) -> bool {
    let a = nums(installed);
    let b = nums(latest);
    if a.is_empty() || b.is_empty() {
        return false;
    }
    if a.len() >= 2 && a.len() < b.len() && b[..a.len()] == a[..] {
        return false;
    }
    for i in 0..a.len().max(b.len()) {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        if x < y {
            return true;
        }
        if x > y {
            return false;
        }
    }
    false
}

/// Arturia stamps AU/VST versions as a packed integer major<<16|minor<<8|patch.
fn arturia_unpack(v: &str, bundle_id: Option<&str>) -> String {
    if bundle_id.map(|b| b.to_lowercase().contains("arturia")).unwrap_or(false) && !v.is_empty() && v.chars().all(|c| c.is_ascii_digit()) {
        if let Ok(n) = v.parse::<u32>() {
            if (0x10000..=0x63FFFF).contains(&n) {
                let (ma, mi, pa) = (n >> 16, (n >> 8) & 0xFF, n & 0xFF);
                if mi <= 99 && pa <= 99 {
                    return format!("{ma}.{mi}.{pa}");
                }
            }
        }
    }
    v.to_string()
}

/// Display name cleanup: iZotope hook bundles and Valhalla architecture suffixes.
fn clean_name(name: &str) -> String {
    for fmt in ["AAXHook", "AUHook"] {
        if let Some(core) = name.strip_prefix("iZ").and_then(|n| n.strip_suffix(fmt)) {
            let mut out = String::new();
            let cs: Vec<char> = core.chars().collect();
            for (i, c) in cs.iter().enumerate() {
                if i > 0 {
                    let p = cs[i - 1];
                    if (p.is_lowercase() && c.is_uppercase()) || (p.is_alphabetic() && c.is_ascii_digit()) || (p.is_ascii_digit() && c.is_uppercase()) {
                        out.push(' ');
                    }
                }
                out.push(*c);
            }
            return out;
        }
    }
    if name.starts_with("Valhalla") {
        for suf in ["_x64", "_x86", "AU64"] {
            if let Some(b) = name.strip_suffix(suf) {
                return b.to_string();
            }
        }
    }
    name.to_string()
}

/// Helper bundles that are not plugins in their own right
fn excluded(bundle_id: Option<&str>) -> bool {
    let Some(b) = bundle_id.map(|b| b.to_lowercase()) else { return false };
    ["com.introspecter.sendtoorion", "com.thecargocult.matchboxhelper", "com.shepmater.a52codec"].contains(&b.as_str())
        || ["com.wavesaudio.insert.", "com.izotope.iztonalbalancecontrol"].iter().any(|p| b.starts_with(p))
}

fn normalize_version(v: &str) -> String {
    let mut v = v.trim().to_string();
    if v.starts_with('v') || v.starts_with('V') {
        v.remove(0);
    }
    if let Some(i) = v.to_lowercase().find(" authorization:") {
        v.truncate(i);
    }
    // drop trailing "(b123 abcdef)" style build stamps
    if let Some(i) = v.find(" (b") {
        if v.ends_with(')') {
            v.truncate(i);
        }
    }
    v.trim().to_string()
}

const VENDOR_ALIASES: &[(&str, &str)] = &[
    ("fabfilter", "FabFilter"),
    ("izotope", "iZotope"),
    ("nativeinstruments", "Native Instruments"),
    ("native-instruments", "Native Instruments"),
    ("waves", "Waves"),
    ("uaudio", "Universal Audio"),
    ("uad", "Universal Audio"),
    ("universalaudio", "Universal Audio"),
    ("soundtoys", "Soundtoys"),
    ("valhalladsp", "Valhalla DSP"),
    ("valhalla", "Valhalla DSP"),
    ("xferrecords", "Xfer Records"),
    ("xfer", "Xfer Records"),
    ("arturia", "Arturia"),
    ("softube", "Softube"),
    ("eventide", "Eventide Audio"),
    ("eventideaudio", "Eventide Audio"),
    ("mcdsp", "McDSP"),
    ("sonnox", "Sonnox"),
    ("slatedigital", "Slate Digital"),
    ("pluginalliance", "Plugin Alliance"),
    ("plugin-alliance", "Plugin Alliance"),
    ("brainworx", "Brainworx"),
    ("kilohearts", "Kilohearts"),
    ("bluecataudio", "Blue Cat Audio"),
    ("goodhertz", "Goodhertz"),
    ("oeksound", "Oeksound"),
    ("soundradix", "Sound Radix"),
    ("wavesfactory", "Wavesfactory"),
    ("lennardigital", "LennarDigital"),
    ("meldaproduction", "MeldaProduction"),
    ("u-he", "u-he"),
    ("uhe", "u-he"),
    ("avid", "Avid"),
    ("apple", "Apple"),
    ("steinberg", "Steinberg"),
    ("toontrack", "Toontrack"),
    ("spectrasonics", "Spectrasonics"),
    ("audiodamage", "Audio Damage"),
    ("tokyodawn", "Tokyo Dawn Labs"),
    ("tokyodawnlabs", "Tokyo Dawn Labs"),
    ("dreamtonics", "Dreamtonics"),
    ("audiomovers", "Audiomovers"),
    ("pspaudioware", "PSP Audioware"),
    ("acondigital", "Acon Digital"),
    ("accentize", "Accentize"),
    ("sonible", "sonible"),
    ("baby-audio", "BABY Audio"),
    ("babyaudio", "BABY Audio"),
    ("cableguys", "Cableguys"),
    ("output", "Output"),
    ("celemony", "Celemony"),
    ("antares", "Antares"),
    ("ssl", "Solid State Logic"),
    ("solidstatelogic", "Solid State Logic"),
    ("nugenaudio", "NUGEN Audio"),
    ("leapwing", "Leapwing Audio"),
    ("relab", "Relab"),
    ("boz", "Boz Digital Labs"),
];

fn alias(code: &str) -> Option<&'static str> {
    let k = code.to_lowercase();
    let kc = compact(&k);
    VENDOR_ALIASES.iter().find(|(a, _)| *a == k || compact(a) == kc).map(|(_, d)| *d)
}

/// Vendor segment of a bundle id.
fn vendor_segment(bundle_id: &str) -> Option<(String, usize)> {
    let parts: Vec<&str> = bundle_id.split('.').collect();
    if parts.len() < 2 {
        return None;
    }
    let mut idx = 1;
    if parts.len() >= 4 {
        let p0 = parts[0].to_lowercase();
        let p1 = parts[1].to_lowercase();
        let country_first = parts[0].len() == 2 && parts[0].chars().all(|c| c.is_alphabetic()) && (p1 == "co" || p1 == "com");
        let commercial_first = (p0 == "co" || p0 == "com") && parts[1].len() == 2 && parts[1].chars().all(|c| c.is_alphabetic());
        if country_first || commercial_first {
            idx = 2;
        }
    }
    Some((parts[idx].to_string(), idx))
}

fn domain_from_bundle(bundle_id: &str) -> Option<String> {
    let parts: Vec<&str> = bundle_id.split('.').collect();
    let (seg, idx) = vendor_segment(bundle_id)?;
    let tld = parts[0].to_lowercase();
    if !matches!(tld.as_str(), "com" | "net" | "org" | "de" | "fr" | "uk" | "co" | "io" | "audio" | "nl" | "se" | "it" | "ch" | "eu" | "dk" | "fi" | "no" | "at" | "es" | "jp" | "au" | "ca") {
        return None;
    }
    let seg = seg.to_lowercase();
    if seg.is_empty() || seg.len() < 2 || seg.contains(' ') || matches!(seg.as_str(), "yourcompany" | "mycompany" | "audiounit" | "musicdevice" | "aaxplugin") {
        return None;
    }
    if idx == 2 {
        Some(format!("{}.{}.{}", seg, parts[1].to_lowercase(), tld))
    } else {
        Some(format!("{}.{}", seg, tld))
    }
}

/// "Copyright © 2023 FabFilter. All rights reserved." -> "FabFilter"
fn vendor_from_copyright(raw: &str) -> Option<String> {
    let low = raw.to_lowercase();
    let start = ["©", "(c)", "copyright"].iter().filter_map(|m| low.find(m).map(|i| i + m.len())).max()?;
    let mut rest: String = raw.get(start..)?.to_string();
    for cut in [",", ".", " all rights", " - ", ";", "\n"] {
        if let Some(i) = rest.to_lowercase().find(cut) {
            rest.truncate(i);
        }
    }
    let words: Vec<&str> = rest
        .split_whitespace()
        .filter(|w| !w.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '–' || c == '©'))
        .filter(|w| !matches!(w.to_lowercase().as_str(), "by" | "copyright" | "(c)"))
        .collect();
    let mut s = words.join(" ");
    for suf in [" GmbH", " Inc", " LLC", " Ltd", " Limited", " AB", " Oy", " S.L", " SAS", " AG", " BV"] {
        if s.ends_with(suf) {
            s.truncate(s.len() - suf.len());
        }
    }
    let s = s.trim().trim_end_matches(',').to_string();
    if s.len() >= 2 && s.len() <= 32 && s.chars().any(|c| c.is_alphabetic()) {
        Some(s)
    } else {
        None
    }
}

fn title_case(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

fn file_mtime(p: &Path) -> i64 {
    fs::metadata(p).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64).unwrap_or(0)
}

const CPU_X86_64: u32 = 0x0100_0007;
const CPU_ARM64: u32 = 0x0100_000C;

fn read_arch(bin: &Path) -> Arch {
    let mut buf = vec![0u8; 4096];
    let n = match fs::File::open(bin).and_then(|mut f| f.read(&mut buf)) {
        Ok(n) => n,
        Err(_) => return Arch::Unknown,
    };
    if n < 8 {
        return Arch::Unknown;
    }
    let be = |o: usize| u32::from_be_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
    let le = |o: usize| u32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]);
    let mut cpus = Vec::new();
    let magic = be(0);
    if magic == 0xCAFE_BABE || magic == 0xCAFE_BABF {
        let count = be(4) as usize;
        let size = if magic == 0xCAFE_BABE { 20 } else { 32 };
        for i in 0..count.min(16) {
            let o = 8 + i * size;
            if o + 4 <= n {
                cpus.push(be(o));
            }
        }
    } else if buf[..4] == [0xcf, 0xfa, 0xed, 0xfe] || buf[..4] == [0xce, 0xfa, 0xed, 0xfe] {
        cpus.push(le(4));
    } else {
        return Arch::Unknown;
    }
    let arm = cpus.contains(&CPU_ARM64);
    let x86 = cpus.contains(&CPU_X86_64);
    match (arm, x86) {
        (true, true) => Arch::Universal,
        (true, false) => Arch::Arm,
        (false, true) => Arch::Intel,
        _ => Arch::Unknown,
    }
}

/// (version, vendor) from a VST3 bundle's Contents/Resources/moduleinfo.json, if present and plain JSON.
fn read_moduleinfo(path: &Path) -> (Option<String>, Option<String>) {
    let Ok(text) = fs::read_to_string(path.join("Contents/Resources/moduleinfo.json")) else { return (None, None) };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else { return (None, None) };
    let s = |x: &serde_json::Value| x.as_str().filter(|s| !s.is_empty()).map(|s| s.to_string());
    (v.get("Version").and_then(s).map(|v| normalize_version(&v)), v.get("Factory Info").and_then(|f| f.get("Vendor")).and_then(s))
}

/// Read one plugin (a bundle folder, or a single .dll/.so/.clap file) into a PluginFile.
fn read_bundle(path: &Path, format: Format, root: &Path, unused: bool) -> PluginFile {
    let name = clean_name(&path.file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default());
    let info = path.join("Contents/Info.plist");
    let dict = plist::Value::from_file(&info).ok().and_then(|v| v.into_dictionary());
    let get = |k: &str| dict.as_ref().and_then(|d| d.get(k)).and_then(|v| v.as_string()).map(|s| s.to_string());
    let bundle_id = get("CFBundleIdentifier");
    let long = get("CFBundleVersion").map(|v| arturia_unpack(&normalize_version(&v), bundle_id.as_deref()));
    let mut short = get("CFBundleShortVersionString").map(|v| arturia_unpack(&normalize_version(&v), bundle_id.as_deref()));
    if let (Some(s), Some(l)) = (&short, &long) {
        if s.ends_with('.') && l.starts_with(s.as_str()) && l != s {
            short = Some(l.clone());
        }
    }
    // No Info.plist (Windows/Linux VST3 bundles): fall back to the VST3 moduleinfo.json.
    let (module_version, module_vendor) = if dict.is_none() { read_moduleinfo(path) } else { (None, None) };
    let version = short.filter(|s| !s.is_empty()).or(long).or(module_version).unwrap_or_else(|| "?".into());
    let copyright = get("NSHumanReadableCopyright").or_else(|| get("CFBundleGetInfoString"));

    let seg = bundle_id.as_deref().and_then(vendor_segment).map(|(s, _)| s);
    let vendor = seg
        .as_deref()
        .and_then(alias)
        .map(|s| s.to_string())
        .or_else(|| copyright.as_deref().and_then(vendor_from_copyright).map(|c| alias(&c).map(|s| s.to_string()).unwrap_or(c)))
        .or_else(|| module_vendor.clone())
        .or_else(|| {
            // vendor subfolder inside the format root
            path.parent().filter(|p| *p != root).and_then(|p| p.file_name()).map(|s| s.to_string_lossy().to_string())
        })
        .or_else(|| seg.filter(|s| s.len() > 1).map(|s| title_case(&s)))
        .unwrap_or_else(|| "Unknown vendor".into());
    let domain = bundle_id.as_deref().and_then(domain_from_bundle);

    let mut mtime = file_mtime(path).max(file_mtime(&info));
    let macos = path.join("Contents/MacOS");
    let exe = get("CFBundleExecutable").map(|e| macos.join(e));
    if let Ok(rd) = fs::read_dir(&macos) {
        for e in rd.flatten() {
            mtime = mtime.max(file_mtime(&e.path()));
        }
    }
    let arch = match exe {
        Some(e) if e.exists() => read_arch(&e),
        _ => fs::read_dir(&macos).ok().and_then(|mut rd| rd.find_map(|e| e.ok().map(|e| e.path()))).map(|p| read_arch(&p)).unwrap_or(if path.is_file() { read_arch(path) } else { Arch::Unknown }),
    };
    PluginFile { name, format, path: path.to_path_buf(), bundle_id, version, vendor, domain, mtime, arch, unused, root: root.to_path_buf() }
}

fn walk(dir: &Path, format: Format, root: &Path, unused: bool, depth: usize, out: &mut Vec<PluginFile>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        let fname = p.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        if fname.starts_with('.') {
            continue;
        }
        let is_plugin = p.extension().map(|x| x.to_string_lossy().eq_ignore_ascii_case(format.ext())).unwrap_or(false);
        if is_plugin {
            let f = read_bundle(&p, format, root, unused);
            if !excluded(f.bundle_id.as_deref()) {
                out.push(f);
            }
        } else if p.is_dir() && depth < 4 && !fname.ends_with(" (Unused)") && !fname.ends_with(".app") {
            walk(&p, format, root, unused, depth + 1, out);
        }
    }
}

pub fn unused_root(root: &Path) -> PathBuf {
    let name = root.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
    root.with_file_name(format!("{name} (Unused)"))
}

/// Category guess from keywords in the plugin name; it can be overridden per plugin.
pub fn guess_category(name: &str) -> &'static str {
    let n = name.to_lowercase();
    let has = |ks: &[&str]| ks.iter().any(|k| n.contains(k));
    if has(&["de-noise", "denoise", "declick", "de-click", "dereverb", "de-reverb", "rx ", "restor", "hum", "clarity", "spectralayers", "decrackle"]) {
        "Restoration"
    } else if has(&["reverb", "verb", "room", "hall", "plate", "space", "chamber", "spring", "blackhole", "shimmer", "ambience"]) {
        "Reverb"
    } else if has(&["delay", "echo", "timeless", "tape echo", "dual delay", "h-delay"]) {
        "Delay"
    } else if has(&["eq", "filter", "pro-q", "pultec", "volcano", "simplon", "tilt"]) {
        "EQ & Filter"
    } else if has(&[
        "comp",
        "limit",
        "gate",
        "pro-c",
        "pro-l",
        "pro-mb",
        "pro-g",
        "ott",
        "dynam",
        "transient",
        "expander",
        "leveler",
        "agc",
        "de-ess",
        "pro-ds",
        "soothe",
        "trackspacer",
        "clipper",
        "la-2a",
        "1176",
        "maxim",
    ]) {
        "Dynamics"
    } else if has(&["satur", "distort", "drive", "saturn", "tube", "amp", "fuzz", "crush", "decapitator", "tape", "warm", "bitcrush"]) {
        "Distortion & Amps"
    } else if has(&["tune", "pitch", "chorus", "flang", "phase", "tremolo", "vibrato", "mod", "swing", "doubler", "harmon", "shift", "rotary", "tailspin", "auto-pan", "panner"]) {
        "Pitch & Modulation"
    } else if has(&["width", "stereo", "imager", "spatial", "surround", "binaural", "micro shift", "panorama", "dolby", "atmos", "mid/side"]) {
        "Imaging"
    } else if has(&[
        "synth",
        "serum",
        "sylenth",
        "piano",
        "drum",
        "kontakt",
        "sampler",
        "keys",
        "organ",
        "bass",
        "string",
        "orchestra",
        "vocal",
        "synthesizer",
        "instrument",
        "midi",
        "arp",
        "chord",
        "battery",
        "massive",
        "pigments",
        "omnisphere",
        "m1",
        "jup",
        "mini",
        "prophet",
    ]) {
        "Instruments & MIDI"
    } else if has(&["strip", "channel", "console", "multi", "suite", "rack", "chain", "neutron", "ozone", "master"]) {
        "Channel Strips & Multi-FX"
    } else {
        "Utility & Metering"
    }
}

pub fn product_key(vendor: &str, name: &str) -> String {
    format!("{}|{}", compact(vendor), compact(&strip_format_suffix(name)))
}

fn strip_format_suffix(name: &str) -> String {
    let mut n = name.replace('_', " ");
    loop {
        let low = n.to_lowercase();
        let mut changed = false;
        for suf in [" aax", " au", " vst3", " vst2", " vst", " clap", " x64", "-aax", "-vst3", "-au", " (m)", " (s)", " mono", " stereo"] {
            if low.ends_with(suf) && n.len() > suf.len() {
                n.truncate(n.len() - suf.len());
                changed = true;
                break;
            }
        }
        if !changed {
            break;
        }
    }
    n.trim().to_string()
}

pub fn scan(custom: &HashMap<String, Vec<String>>) -> ScanResult {
    let mut roots: Vec<(Format, PathBuf)> = Vec::new();
    for &f in Format::native() {
        for d in f.default_dirs() {
            roots.push((f, d));
        }
        if let Some(extra) = custom.get(f.key()) {
            for d in extra {
                let p = PathBuf::from(d);
                if !roots.iter().any(|(_, r)| *r == p) {
                    roots.push((f, p));
                }
            }
        }
    }
    let mut active = Vec::new();
    let mut unused = Vec::new();
    for (f, root) in &roots {
        walk(root, *f, root, false, 0, &mut active);
        let ur = unused_root(root);
        walk(&ur, *f, &ur, true, 0, &mut unused);
    }
    let all_files: Vec<PluginFile> = active.iter().chain(unused.iter()).cloned().collect();

    // same bundle id + format + filename -> keep the highest version
    let mut winners: Vec<PluginFile> = Vec::new();
    let mut idx: HashMap<(String, Format, String), usize> = HashMap::new();
    for p in active {
        let fname = p.path.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let k = (p.bundle_id.clone().unwrap_or_else(|| p.path.to_string_lossy().to_string()), p.format, fname);
        match idx.get(&k) {
            Some(&i) => {
                if nums(&p.version) > nums(&winners[i].version) {
                    winners[i] = p;
                }
            }
            None => {
                idx.insert(k, winners.len());
                winners.push(p);
            }
        }
    }

    // group into products
    let mut products: Vec<Product> = Vec::new();
    let mut pidx: HashMap<String, usize> = HashMap::new();
    for f in winners {
        let key = product_key(&f.vendor, &f.name);
        match pidx.get(&key) {
            Some(&i) => products[i].files.push(f),
            None => {
                pidx.insert(key.clone(), products.len());
                products.push(Product {
                    key,
                    name: strip_format_suffix(&f.name),
                    vendor: f.vendor.clone(),
                    vendor_key: compact(&f.vendor),
                    domain: f.domain.clone(),
                    version: String::new(),
                    files: vec![f],
                    mtime: 0,
                    intel_only: false,
                });
            }
        }
    }
    for p in &mut products {
        p.version = p.files.iter().map(|f| f.version.clone()).max_by(|a, b| nums(a).cmp(&nums(b))).unwrap_or_default();
        p.mtime = p.files.iter().map(|f| f.mtime).max().unwrap_or(0);
        let known: Vec<Arch> = p.files.iter().map(|f| f.arch).filter(|a| *a != Arch::Unknown).collect();
        p.intel_only = !known.is_empty() && known.iter().all(|a| *a == Arch::Intel);
        if p.domain.is_none() {
            p.domain = p.files.iter().find_map(|f| f.domain.clone());
        }
    }
    products.sort_by(|a, b| a.vendor.to_lowercase().cmp(&b.vendor.to_lowercase()).then(a.name.to_lowercase().cmp(&b.name.to_lowercase())));
    ScanResult { products, unused, all_files, roots }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn compare() {
        assert!(ver_behind("1.1.3", "1.1.4"));
        assert!(!ver_behind("2.2", "2.2.0"));
        assert!(!ver_behind("1.2", "1.2.1"));
        assert!(ver_behind("1", "1.0.1"));
        assert!(!ver_behind("3.0", "2.9"));
        assert_eq!(arturia_unpack("68864", Some("com.arturia.dx7")), "1.13.0");
        assert_eq!(clean_name("iZOzone9DynamicEQAUHook"), "Ozone 9 Dynamic EQ");
        assert_eq!(clean_name("ValhallaVintageVerb_x64"), "ValhallaVintageVerb");
        assert_eq!(vendor_from_copyright("Copyright © 2023 FabFilter. All rights reserved.").as_deref(), Some("FabFilter"));
    }
}
