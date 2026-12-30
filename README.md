# PluginHub

A desktop manager for installed audio plugins (AAX, AU, VST3, VST2, CLAP): see what's installed, track
which plugins have updates, park unused plugins, keep license keys in a vault and compare setups between
computers.

## Native, not wrapped

PluginHub is written in Rust and compiles to a real desktop app for macOS, Windows and Linux. It uses no
Electron and no web view.

- **UI:** [egui](https://github.com/emilk/egui), drawn straight to OpenGL by `eframe` (glow backend) in a
  native window from `winit`. There is no browser engine, no HTML and no JavaScript.
- **One binary:** about 6 MB on macOS (release build, stripped).
- **OS integration through Rust crates.** Each one uses the OS's own API:

| Job | Crate | macOS | Windows | Linux |
|---|---|---|---|---|
| Secret storage (vault) | `keyring` | Keychain | Credential Manager | Secret Service (GNOME Keyring / KWallet) |
| Delete to trash | `trash` | Trash (via Finder, so Put Back works) | Recycle Bin | freedesktop Trash |
| Clipboard | `arboard` | NSPasteboard | Win32 clipboard | X11 / Wayland |
| Open files & URLs | `open` | Launch Services | ShellExecute | xdg-open |
| File dialogs | `rfd` | NSOpenPanel | IFileDialog | XDG desktop portal |
| Vault unlock | `objc2` → LocalAuthentication | Touch ID / password | — | — |

A few things still go through a system tool, behind `#[cfg(target_os)]` in `src/ops.rs`:
- **Show a file in the file manager:** `open -R` on macOS, `explorer /select,` on Windows. Linux opens the
  folder that holds the file.
- **Moving plugins out of system folders** needs admin rights. macOS shows its own password prompt and
  Linux uses `pkexec`. On Windows, run PluginHub as administrator to move plugins out of Program Files.

## Build and run

You need a recent stable Rust toolchain (`rustup`).

```sh
cargo run --release          # build and launch
cargo test --release         # unit tests (version compare, name cleanup, vault round-trip)
```

The binary is `target/release/pluginhub` (`pluginhub.exe` on Windows).

**Linux** also needs the GL and keyboard headers, and a Secret Service provider for the vault:

```sh
sudo apt install libxkbcommon-dev libgl1-mesa-dev libwayland-dev   # Debian/Ubuntu
```

**Screenshot mode:** `pluginhub --screenshot out.png` renders one frame to a PNG and exits.

## macOS installer

```sh
packaging/macos/make-installer.sh
```

This builds the release binary, wraps it in `PluginHub Rebuild.app` and writes
`target/installer/PluginHub-Rebuild-<version>.dmg`. Open the disk image and drag the app to Applications.
The app is called "PluginHub Rebuild" so it installs next to the original `PluginHub.app` instead of
replacing it.

The bundle is signed with your Developer ID certificate but not notarized, so it opens without warnings
only on the Mac that built it. It is built for that Mac's CPU only. `packaging/macos/make-icon.sh` redraws
the icon (needs ImageMagick).

CI (`.github/workflows/build.yml`) runs fmt, clippy, tests and a release build on all three OSes.

## Where it looks for plugins

| Format | macOS | Windows | Linux |
|---|---|---|---|
| AAX | `/Library/Application Support/Avid/Audio/Plug-Ins` | `Common Files\Avid\Audio\Plug-Ins` | — |
| AU | `/Library/Audio/Plug-Ins/Components` | — | — |
| VST3 | `/Library/Audio/Plug-Ins/VST3` | `Common Files\VST3` | `/usr/lib/vst3`, `/usr/local/lib/vst3`, `~/.vst3` |
| VST2 | `/Library/Audio/Plug-Ins/VST` (`.vst`) | `Program Files\VSTPlugins`, `Steinberg\VSTPlugins`, `Common Files\VST2` (`.dll`) | `/usr/lib/vst`, `/usr/lib/lxvst`, `~/.vst` (`.so`) |
| CLAP | `/Library/Audio/Plug-Ins/CLAP` | `Common Files\CLAP` | `/usr/lib/clap`, `~/.clap` |

Each macOS folder is also scanned under `~/Library`. On Windows, per-user VST3/CLAP folders under
`%LOCALAPPDATA%\Programs\Common` are scanned too. You can add more folders per format in Settings.

Each plugin's version and vendor come from its `Info.plist`. If a VST3 bundle has no `Info.plist`, they
come from its `moduleinfo.json`; if there's neither, the version shows as `?`. "Move to Unused" moves a
plugin into a `<folder> (Unused)` folder next to its format folder, so your DAW stops scanning it.

## Your data

Settings, latest versions you've entered, marks, snoozes, tags and the vault index are saved to
`state.json` in:

- macOS: `~/Library/Application Support/PluginHub Rebuild/`
- Windows: `%APPDATA%\PluginHub Rebuild\`
- Linux: `~/.local/share/PluginHub Rebuild/`

Set `PLUGINHUB_DATA_DIR` to use another folder. License keys never go in `state.json`. They're stored in
the OS credential store under the service `PluginHub Rebuild License Vault`. Vault exports are AES-256-GCM
files with a PBKDF2-SHA256 key (300,000 rounds), and they open on any of the three OSes.

## Code layout

| File | What it does |
|---|---|
| `src/main.rs` | Entry point, window options, `--screenshot` |
| `src/app.rs` | App state, sidebar/top bar, modals, action queue, palette, fonts |
| `src/views.rs` | Plugin list views (Cards / List / Ledger) and the per-plugin menu |
| `src/tools.rs` | Tool pages: batch management, vault, installers, share, compare, duplicates, settings |
| `src/scanner.rs` | Finds plugins on disk, reads bundle metadata, groups files into products, compares versions |
| `src/store.rs` | Persisted state (`state.json`) and the status rules (update / up to date / manual / unchecked) |
| `src/vault.rs` | Vault export/import crypto and the macOS Touch ID unlock |
| `src/ops.rs` | All OS integration (see the table above) and the per-OS UI wording |
| `packaging/macos/` | Installer script, `Info.plist` template and icon for the macOS app bundle |

## Known limits

- **Latest versions are entered by you.** Vendor sites are not checked automatically. Each plugin has a
  "set latest version" action.
- **Categories are guessed** from plugin names. You can override them per plugin.
- **Share and Compare work through files, not links.** Share saves an HTML/CSV file or copies text;
  Compare reads another computer's saved profile file. Profiles work across all three OSes.
- **No extra vault prompt on Windows and Linux.** There, the vault relies on the OS credential store's
  own protection. Windows Credential Manager also limits entries to about 2.5 KB, so a large license
  *file* may not fit.
- **The Intel-only (Rosetta) warning is macOS only.**
- **Windows and Linux builds are compile-checked here, but not yet run on real machines.** CI builds
  them on each OS.

## License

MIT. See [LICENSE](LICENSE).
