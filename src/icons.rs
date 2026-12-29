use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

type Map = HashMap<String, (u32, PathBuf)>;

fn bases() -> Vec<PathBuf> {
    let home = std::env::var("HOME").unwrap_or_default();
    let user = std::env::var("USER").unwrap_or_default();
    let mut v = vec![
        format!("{home}/.local/share/icons"), format!("{home}/.icons"),
        format!("{home}/.nix-profile/share/icons"),
        format!("/etc/profiles/per-user/{user}/share/icons"),
        "/run/current-system/sw/share/icons".into(),
    ];
    let data = std::env::var("XDG_DATA_DIRS").unwrap_or_default();
    v.extend(data.split(':').map(|d| format!("{d}/icons")));
    v.into_iter().map(PathBuf::from).collect()
}

fn walk(dir: &Path, depth: u8, rank: u32, map: &mut Map) {
    let Ok(read) = std::fs::read_dir(dir) else { return };
    for e in read.flatten() {
        let p = e.path();
        if p.is_dir() {
            if depth < 4 { walk(&p, depth + 1, rank, map); }
            continue;
        }
        let ext = p.extension().and_then(|x| x.to_str()).unwrap_or("");
        if ext != "svg" && ext != "png" { continue; }
        let size = p.components()
            .filter_map(|c| c.as_os_str().to_str()?.split('x').next()?.parse::<u32>().ok())
            .max().unwrap_or(0);
        let score = rank * 10000 + if ext == "svg" { 5000 } else { size.min(4000) };
        let Some(name) = p.file_stem().and_then(|s| s.to_str()) else { continue };
        if map.get(name).map_or(true, |old| old.0 < score) {
            map.insert(name.to_string(), (score, p.clone()));
        }
    }
}

fn build() -> Map {
    let mut map = Map::new();
    let first = std::env::var("RAIX_ICON_THEME").unwrap_or_else(|_| "Raix-Icons".into());
    let mut themes = vec![first, "Adwaita".into(), "hicolor".into()];
    let mut i = 0;
    while i < themes.len() && i < 8 {
        for base in bases() {
            let dir = base.join(&themes[i]);
            if let Ok(index) = std::fs::read_to_string(dir.join("index.theme")) {
                if let Some(list) = index.lines().find_map(|l| l.strip_prefix("Inherits=")) {
                    for t in list.split(',') {
                        if !themes.iter().any(|x| x == t) { themes.push(t.to_string()); }
                    }
                }
            }
            walk(&dir, 0, 20 - i as u32, &mut map);
        }
        i += 1;
    }
    map
}

pub fn find(names: &[&str]) -> Option<PathBuf> {
    static MAP: OnceLock<Map> = OnceLock::new();
    let map = MAP.get_or_init(build);
    names.iter().find_map(|n| map.get(*n).map(|v| v.1.clone()))
}

pub fn for_path(path: &Path, is_dir: bool) -> Option<PathBuf> {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let names: &[&str] = if is_dir {
        match name {
            "Desktop" => &["user-desktop", "folder"],
            "Documents" => &["folder-documents", "folder"],
            "Downloads" => &["folder-download", "folder-downloads", "folder"],
            "Music" => &["folder-music", "folder"],
            "Pictures" => &["folder-pictures", "folder"],
            "Videos" => &["folder-videos", "folder"],
            _ => &["folder"],
        }
    } else {
        match ext.as_str() {
            "rs" => &["text-rust", "text-x-rust", "text-x-generic"],
            "toml" => &["application-toml", "text-x-toml", "text-x-generic"],
            "nix" => &["text-x-nix", "application-x-nix", "text-x-generic"],
            "md" => &["text-markdown", "text-x-markdown", "text-x-generic"],
            "png" | "jpg" | "jpeg" | "webp" => &["image-x-generic"],
            "mp3" | "flac" | "ogg" => &["audio-x-generic"],
            "mp4" | "mkv" | "webm" => &["video-x-generic"],
            "zip" | "gz" | "xz" | "zst" | "7z" => &["package-x-generic", "application-zip"],
            "pdf" => &["application-pdf", "text-x-generic"],
            _ => &["text-x-generic"],
        }
    };
    find(names)
}