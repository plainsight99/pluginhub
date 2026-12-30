# Clean up PluginHub: documented, native and cross-platform

Goal: make "pure Rust, native on macOS/Windows/Linux, no Electron, no web views" true, then document it.

The UI is already native (egui on OpenGL via eframe/glow). What stops it being cross-platform is
`src/ops.rs`, which shells out to macOS tools, plus a few hardcoded macOS paths.

## Replace shell-outs with Rust crates
- [x] `open` → `open` crate; reveal stays per-OS (`open -R` / `explorer /select,` / open parent folder)
- [x] `security` CLI keychain → `keyring` crate (macOS Keychain, Windows Credential Manager, Linux Secret Service). This also stops secrets showing up in `ps` argv
- [x] `osascript` Finder delete → `trash` crate (Put Back still works on macOS)
- [x] `pbcopy` / `pbpaste` → `arboard`
- [x] `scutil --get ComputerName` → `gethostname`
- [x] admin move: keep `osascript` on macOS, `pkexec` on Linux, plain error on Windows (cfg-gated)

## Per-OS details
- [x] Plugin folders per OS (Windows: Common Files\VST3/CLAP/Avid; Linux: ~/.vst3, /usr/lib/vst3 …). AU macOS only, AAX not on Linux
- [x] Single-file plugins (.dll/.so VST2, .clap/.vst3 files on Windows/Linux): name from file, no plist
- [x] Fonts: try per-OS system fonts, fall back to egui's built-ins
- [x] UI text that says "macOS"/"Finder"/"/Library" → platform-neutral wording

## Clean up and document
- [x] Module-level docs on every file; README.md (what it is, build/run per OS, layout, data location, limits)
- [x] Fix clippy warnings, `cargo fmt`
- [x] Release profile: opt-level 3, strip
- [x] GitHub Actions: build + test on macos/windows/ubuntu

## Verify
- [x] `cargo build --release` + `cargo test` on macOS
- [x] `cargo check --target x86_64-pc-windows-msvc` and `--target x86_64-unknown-linux-musl`
- [x] Launch with `--screenshot` and look at the result
