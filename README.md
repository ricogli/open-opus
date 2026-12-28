<p align="center">
  <img src="assets/logo.png" width="112" alt="OpenOpus Logo" />
</p>

# OpenOpus — Open-Source Dual-Pane File Manager (Rust + egui)

**OpenOpus** is a clean-room, open-source, high-performance dual-pane file manager inspired by **Directory Opus 13**, written in pure **Rust** with `egui`. Compiles into a single ~7 MB native Windows executable with zero runtime dependencies.

> **Clean-Room Notice**: OpenOpus is implemented from scratch in Rust without decompiling or copying any proprietary binaries or copyrighted assets. It optionally reads the user's own local Directory Opus XML configuration files (`prefs.oxc`, `colorgroups.oxc`, `foldercolors.oxc`, `userprefs.oxc`) for seamless theme and color-label compatibility.

## Features

- **Dual-Pane / Single-Pane Lister**: Full-width Source (green) / Destination (orange) location bars with sunken dark breadcrumb path fields, hover segment pills, and one-click path sync.
- **Expandable Folders**: Click the cyan `>` chevron on any folder row to expand/collapse subdirectories inline with tree indentation.
- **Multi-Tab Workspace, Locked Tabs & Tab Groups**: Bottom folder tab bar with drive prefixes, middle-click close, right-click tab locking, and saved dual-pane Tab Groups (`Tools -> 标签组`).
- **Favorites Bar & Folder Tree**: Browser-style horizontal Favorites Bar with hover pills, middle-click new tab, right-click remove, plus collapsible sidebar directory tree.
- **Flat View (`Ctrl+B`)**: Recursively flatten subdirectory files into a single filterable list.
- **Duplicate File Finder (`Ctrl+Shift+D`)**: Two-stage size + 64-bit FNV-1a content hash duplicate detection with one-click cleanup to Recycle Bin.
- **Instant Search / Everything Integration (`Ctrl+Shift+F`)**: Automatically uses Voidtools Everything CLI (`es.exe`) when available, falling back to fast Rust `WalkDir` search, with jump-to-file and save-to-Collection.
- **File Collections**: Group files from across drives into virtual Collections (`Marked`, `Search`, etc.) and run copy/move/ZIP/batch rename directly inside any pane.
- **Batch Rename with Regex (`Ctrl+R`)**: Live before/after diff preview supporting plain find/replace, prefix/suffix, padded numbering, case conversion, and zero-dependency Regex (`^ $ . * + ? \d \w \s [...] (...) $0..$9`).
- **Directory Sync Compare (`Ctrl+S`)**: Side-by-side diff (`Left Only`, `Right Only`, `Left Newer`, `Right Newer`, `Diff Size`, `Same`) with one-click sync.
- **ZIP Archive Support**: Create `.zip`, extract to opposite pane, and double-click `.zip` files for read-only virtual browsing.
- **Drag & Drop + Async Queue**: Drag between panes (copy / `Shift` move), drop files from Windows Explorer, and Pause / Resume / Cancel running background operations.
- **Preview Pane (`Ctrl+P`) & Status Bar Pie Chart**: Preview text/code/images/hex; click the status bar size summary for a vector file-type breakdown donut chart, alongside live native disk free space bars.
- **Dynamic DOpus XML Config Import**: Automatically loads `%APPDATA%\GPSoftware\Directory Opus\ConfigFiles` (or custom path via `OPEN_OPUS_DOPUS_CONFIG` environment variable).

## Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Tab` | Switch active Source/Destination pane |
| `F5` / `F6` | Copy / Move selected items to opposite pane |
| `F7` | Create new folder |
| `F2` | Rename single item / Batch Rename for multi-select |
| `F8` / `Delete` | Delete selected items (Recycle Bin by default) |
| `Ctrl+C / X / V` | Copy / Cut / Paste |
| `Ctrl+R` | Batch Rename (with Regex mode) |
| `Ctrl+B` | Toggle Flat View |
| `Ctrl+S` | Directory Sync Compare |
| `Ctrl+Shift+F` | Instant Search (Everything / WalkDir) |
| `Ctrl+Shift+D` | Duplicate File Finder |
| `Ctrl+F` | Live Quick Filter (`Esc` to clear & hide) |
| `Ctrl+L` | Edit path inline |
| `Ctrl+T` / `Ctrl+W` | New / Close tab |
| `Ctrl+P` | Toggle Preview Pane |
| `Ctrl+H` | Toggle hidden & system files |
| `Ctrl+D` | Pin current folder to Favorites |
| `Ctrl+E` | Open PowerShell in current directory |
| `Alt+Enter` | Properties dialog |
| `Space` | Calculate folder sizes |
| `Mouse Back / Forward` | History back / forward |

## Build & Run

```powershell
# Run unit tests
cargo test

# Build release executable
cargo build --release
# Output: target/release/open-opus.exe
```

*(On Windows with MinGW instead of MSVC Build Tools, use `cargo +stable-x86_64-pc-windows-gnu build --release`.)*

## Architecture

```text
open-opus/
├── Cargo.toml
├── LICENSE
├── README.md
├── PARITY_CHECKLIST.md
├── assets/
│   ├── logo.svg         # Vector source logo
│   ├── logo.png         # 512x512 transparent logo
│   └── open-opus.ico    # Multi-size Windows app icon (16..256)
└── src/
    ├── main.rs          # App entry point & CJK font setup
    ├── models.rs        # Core state models (Pane, Tab, FileEntry, Config, Rules)
    ├── dopus_config.rs  # Clean-room runtime XML importer for DOpus configs
    ├── theme.rs         # Dark/light theme palettes & color-group resolution
    ├── icons.rs         # Pure-vector egui painter icons (zero emoji dependency)
    ├── fs_ops.rs        # Filesystem engine, Flat View, Regex, ZIP, Sync, Duplicates, Search
    └── app.rs           # Dual-pane GUI, virtual tables, modals & interactions
```

## License

MIT — see [LICENSE](LICENSE).
