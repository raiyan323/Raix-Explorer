<div align="center">
  <img src="assets/raix-explorer.png" width="128" alt="Raix Explorer logo">
  <h1>Raix Explorer</h1>
  <p>A file manager for Linux, written in Rust with GPUI.</p>
</div>

## Screenshots

| Grid view                        | List view                    |
| -------------------------------- | ---------------------------- |
| ![Grid view](assets/ss1.png)     | ![List view](assets/ss2.png) |
| **Global search**                | **Settings**                 |
| ![Global search](assets/ss3.png) | ![Settings](assets/ss4.png)  |

## Features

- Fuzzy file search across your Home folder
- Grid and list views, tabs, and a resizable sidebar and details pane
- Multi-select, cut, copy, paste and rename
- Trash with restore and permanent delete
- External drives and phones in the sidebar
- Image thumbnails and your own icon theme
- Three themes: Moonlit, Dark and Light

## Install

### AppImage or binary

Download from the [latest release](../../releases/latest), then:

```bash
chmod +x raix-explorer-x86_64.AppImage
./raix-explorer-x86_64.AppImage
```

### Nix

```bash
git clone <repository-url>
cd <repository-folder>
nix profile install .
```

### Build from source

```bash
nix develop
cargo build --release
./target/release/raix-explorer
```

## Requirements

- x86_64 Linux with working Vulkan drivers
- `xdg-open` to open files
- `udisks2` for drives and `gvfs` for phones

## Icons

Raix Explorer uses the `Raix-Icons` theme if installed, and falls back to Adwaita and hicolor.
To use another theme:

```bash
RAIX_ICON_THEME=Papirus raix-explorer
```

## Keyboard shortcuts

| Shortcut                    | Action                         |
| --------------------------- | ------------------------------ |
| `Ctrl+K` / `Ctrl+P`         | Global search                  |
| `Ctrl+F`                    | Filter current folder          |
| `Ctrl+L`                    | Edit location                  |
| `Ctrl+T` / `Ctrl+W`         | New tab / close tab            |
| `Ctrl+Tab`                  | Next tab                       |
| `Ctrl+Shift+N`              | New folder                     |
| `F2`                        | Rename                         |
| `Ctrl+C` / `X` / `V`        | Copy / cut / paste             |
| `Ctrl+A`                    | Select all                     |
| `Delete`                    | Move to Trash                  |
| `Shift+Delete`              | Delete permanently             |
| `Alt+Left` / `Right` / `Up` | Back / forward / parent folder |
| `Ctrl+H`                    | Show hidden files              |
| `Ctrl+1` / `Ctrl+2`         | List / grid view               |
| `Ctrl` `+` / `-` / `0`      | Zoom in / out / reset          |
| `F9` / `Ctrl+I`             | Sidebar / details pane         |
| `F5`                        | Refresh                        |

## Known limitations

- The search index refreshes on startup and on `F5`, not live
- No drag and drop between folders, and no undo
- Restore works only for items at the top level of Trash
