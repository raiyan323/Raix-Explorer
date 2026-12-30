mod fsops;
mod icons;
mod search;
mod trashbin;
mod ui;

use gpui::{prelude::*, *};
use search::Entry;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{atomic::{AtomicBool, Ordering}, Arc};

#[derive(PartialEq, Clone, Copy)]
enum Mode { Browse, Filter, Palette, NewFolder, Rename, Location, Confirm }

struct Item { path: PathBuf, name: String, is_dir: bool, size: u64 }

struct Files {
    focus: FocusHandle, scroll: UniformListScrollHandle,
    home: PathBuf, dir: PathBuf, tabs: Vec<PathBuf>, tab: usize,
    back: Vec<PathBuf>, forward: Vec<PathBuf>,
    items: Vec<Item>, shown: Vec<usize>, selected: usize, cols: usize,
    grid: bool, hidden: bool, zoom: f32,
    mode: Mode, input: String, target: Option<PathBuf>,
    clip: Option<(PathBuf, bool)>, status: String,
    index: Arc<Vec<Entry>>, results: Vec<(PathBuf, bool)>, picked: usize, cancel: Arc<AtomicBool>,
    side_on: bool, info_on: bool, side_w: f32, info_w: f32, drag: Option<bool>,
}

/// The index stays in memory only while someone is using it.
static CACHE: std::sync::Mutex<std::sync::Weak<Vec<Entry>>> =
    std::sync::Mutex::new(std::sync::Weak::new());

fn shared_index(file: &Path) -> Arc<Vec<Entry>> {
    let mut cache = CACHE.lock().unwrap();
    if let Some(index) = cache.upgrade() { return index; }
    let index = Arc::new(search::load(file).unwrap_or_default());
    *cache = Arc::downgrade(&index);
    index
}

fn index_file(home: &Path) -> PathBuf { home.join(".cache/raix-files/search/index.bin") }

fn human(n: u64) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1048575 => format!("{:.1} KB", n as f64 / 1024.),
        1048576..=1073741823 => format!("{:.1} MB", n as f64 / 1048576.),
        _ => format!("{:.1} GB", n as f64 / 1073741824.),
    }
}

fn spawn(cmd: &mut Command) -> Result<(), String> {
    let mut child = cmd.spawn().map_err(|e| e.to_string())?;
    std::thread::spawn(move || child.wait());
    Ok(())
}

impl Files {
    fn load(&mut self) {
        self.items.clear();
        match std::fs::read_dir(&self.dir) {
            Ok(read) => for e in read.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                if !self.hidden && name.starts_with('.') { continue; }
                let path = e.path();
                let meta = std::fs::metadata(&path).ok();
                self.items.push(Item {
                    is_dir: meta.as_ref().is_some_and(|m| m.is_dir()),
                    size: meta.map_or(0, |m| m.len()), path, name,
                });
            },
            Err(e) => self.status = e.to_string(),
        }
        self.items.sort_by_key(|i| (!i.is_dir, i.name.to_lowercase()));
        self.refilter();
    }

    fn refilter(&mut self) {
        let q = if self.mode == Mode::Filter { self.input.to_lowercase() } else { String::new() };
        self.shown = (0..self.items.len())
            .filter(|&i| self.items[i].name.to_lowercase().contains(&q)).collect();
        self.select(0);
    }

    fn select(&mut self, i: usize) {
        self.selected = i.min(self.shown.len().saturating_sub(1));
        self.scroll.scroll_to_item(self.selected / self.cols.max(1), ScrollStrategy::Center);
    }

    fn current(&self) -> Option<&Item> { self.shown.get(self.selected).map(|&i| &self.items[i]) }
    fn path(&self) -> Option<PathBuf> { self.current().map(|i| i.path.clone()) }

    fn drop_index(&mut self) {
        self.index = Arc::default();
        self.results = Vec::new();
    }

    fn show(&mut self, dir: PathBuf) {
        self.drop_index();
        self.dir = dir;
        self.mode = Mode::Browse;
        self.status.clear();
        self.load();
    }

    fn go(&mut self, dir: PathBuf) {
        if dir != self.dir {
            self.back.push(self.dir.clone());
            self.forward.clear();
        }
        self.show(dir);
    }

    fn up(&mut self) {
        if let Some(p) = self.dir.parent() { self.go(p.to_path_buf()) }
    }

    fn history(&mut self, forward: bool) {
        let next = if forward { self.forward.pop() } else { self.back.pop() };
        if let Some(d) = next {
            let old = self.dir.clone();
            if forward { self.back.push(old) } else { self.forward.push(old) }
            self.show(d);
        }
    }

    fn switch_tab(&mut self, i: usize) {
        self.tabs[self.tab] = self.dir.clone();
        self.tab = i;
        self.back.clear();
        self.forward.clear();
        self.show(self.tabs[i].clone());
    }

    fn new_tab(&mut self) {
        self.tabs.push(self.dir.clone());
        self.switch_tab(self.tabs.len() - 1);
    }

    fn close_tab(&mut self) {
        if self.tabs.len() > 1 {
            self.tabs.remove(self.tab);
            self.tab = self.tab.min(self.tabs.len() - 1);
            self.back.clear();
            self.forward.clear();
            self.show(self.tabs[self.tab].clone());
        }
    }

    fn open(&mut self, path: PathBuf) {
        self.drop_index();
        if path.is_dir() {
            self.go(path);
        } else if let Err(e) = spawn(Command::new("xdg-open").arg(path)) {
            self.status = e;
        }
    }

    fn terminal(&mut self) {
        let term = std::env::var("TERMINAL").unwrap_or_else(|_| "kitty".into());
        if let Err(e) = spawn(Command::new(term).current_dir(&self.dir)) { self.status = e; }
    }

    fn job(&mut self, cx: &mut Context<Self>, work: impl FnOnce() -> Result<(), String> + Send + 'static) {
        self.status = "Working...".into();
        let task = cx.background_executor().spawn(async move { work() });
        cx.spawn(async move |this, cx| {
            let result = task.await;
            this.update(cx, |t, cx| {
                t.load();
                t.status = result.err().unwrap_or_default();
                cx.notify();
            }).ok();
        }).detach();
    }

    fn copy(&mut self, cut: bool) {
        if let Some(p) = self.path() {
            self.status = format!("{}: {}", if cut { "Cut" } else { "Copied" }, p.display());
            self.clip = Some((p, cut));
        }
    }

    fn paste(&mut self, cx: &mut Context<Self>) {
        let Some((src, cut)) = self.clip.clone() else { return };
        if cut { self.clip = None; }
        let dir = self.dir.clone();
        self.job(cx, move || fsops::paste(&src, &dir, cut).map_err(|e| e.to_string()));
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if let Some(p) = self.path() {
            self.job(cx, move || trash::delete(p).map_err(|e| e.to_string()));
        }
    }

    fn start(&mut self, mode: Mode) {
        self.target = self.path();
        if matches!(mode, Mode::Rename | Mode::Confirm) && self.target.is_none() { return; }
        self.input = match mode {
            Mode::Rename => self.current().map(|i| i.name.clone()).unwrap_or_default(),
            Mode::Location => self.dir.display().to_string(),
            _ => String::new(),
        };
        self.mode = mode;
        self.drop_index();
        self.picked = 0;
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let mode = std::mem::replace(&mut self.mode, Mode::Browse);
        let text = self.input.trim().to_string();
        if mode == Mode::Location {
            let path = match text.strip_prefix("~") {
                Some(rest) => self.home.join(rest.trim_start_matches('/')),
                None => self.dir.join(&text),
            };
            if path.is_dir() { self.go(path) } else { self.status = "Not a folder".into() }
            return;
        }
        if mode == Mode::Confirm {
            if let Some(p) = self.target.take() {
                self.job(cx, move || trashbin::destroy(vec![p]));
            }
            return;
        }
        let new = self.dir.join(&text);
        let result = if text.is_empty() || text.contains('/') || text == "." || text == ".." {
            Err(std::io::Error::other("invalid name"))
        } else if new.symlink_metadata().is_ok() {
            Err(std::io::Error::other("that name already exists"))
        } else if mode == Mode::NewFolder {
            std::fs::create_dir(new)
        } else if let Some(old) = self.target.take() {
            std::fs::rename(old, new)
        } else {
            Ok(())
        };
        self.load();
        self.status = result.err().map(|e| e.to_string()).unwrap_or_default();
    }

    /// Rebuilds the file on disk. Nothing is kept in memory afterwards.
    fn reindex(&mut self, cx: &mut Context<Self>) {
        let home = self.home.clone();
        let file = index_file(&home);
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move {
                let result = search::save(&file, &search::scan(&[home], false));
                *CACHE.lock().unwrap() = std::sync::Weak::new();
                result
            }).await;
            this.update(cx, |t, cx| {
                t.index = Arc::default();
                if let Err(e) = done { t.status = e.to_string(); }
                t.find(cx);
                cx.notify();
            }).ok();
        }).detach();
    }

    fn find(&mut self, cx: &mut Context<Self>) {
        if self.mode != Mode::Palette { return; }
        self.cancel.store(true, Ordering::Relaxed);
        self.cancel = Arc::new(AtomicBool::new(false));
        let (query, cancel) = (self.input.clone(), self.cancel.clone());
        let file = index_file(&self.home);
        cx.spawn(async move |this, cx| {
            let flag = cancel.clone();
            let (index, found) = cx.background_executor().spawn(async move {
                let index = shared_index(&file);
                let found = search::search(&index, &query, 100, &flag);
                (index, found)
            }).await;
            this.update(cx, |t, cx| {
                if t.mode != Mode::Palette || cancel.load(Ordering::Relaxed) { return; }
                t.index = index;
                t.results = found;
                t.picked = 0;
                cx.notify();
            }).ok();
        }).detach();
    }

    fn typed(&mut self, cx: &mut Context<Self>) {
        if self.mode == Mode::Filter { self.refilter(); }
        self.find(cx);
    }

    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let (ctrl, shift, alt) = (k.modifiers.control, k.modifiers.shift, k.modifiers.alt);
        let key = k.key.as_str();
        let typing = self.mode != Mode::Browse;
        let count = self.tabs.len();
        match key {
            "escape" => { self.drop_index(); self.mode = Mode::Browse; self.refilter(); }
            "k" | "p" if ctrl => self.start(Mode::Palette),
            "f" if ctrl => self.start(Mode::Filter),
            "l" if ctrl => self.start(Mode::Location),
            "t" if ctrl => self.new_tab(),
            "w" if ctrl => self.close_tab(),
            "q" if ctrl => cx.quit(),
            "n" if ctrl && shift => self.start(Mode::NewFolder),
            "n" if ctrl => if let Ok(exe) = std::env::current_exe() {
                if let Err(e) = spawn(&mut Command::new(exe)) { self.status = e; }
            },
            "tab" | "pagedown" if ctrl && !shift => self.switch_tab((self.tab + 1) % count),
            "tab" | "pageup" if ctrl => self.switch_tab((self.tab + count - 1) % count),
            "h" if ctrl => { self.hidden = !self.hidden; self.load(); }
            "r" if ctrl => { self.load(); self.reindex(cx); }
            "f5" => { self.load(); self.reindex(cx); }
            "f9" => self.side_on = !self.side_on,
            "b" if ctrl => self.side_on = !self.side_on,
            "i" if ctrl => self.info_on = !self.info_on,
            "1" if ctrl => self.grid = false,
            "2" if ctrl => self.grid = true,
            "=" | "+" if ctrl => self.zoom = (self.zoom + 0.15).min(1.9),
            "-" if ctrl => self.zoom = (self.zoom - 0.15).max(0.7),
            "0" if ctrl => self.zoom = 1.,
            "left" if alt => self.history(false),
            "right" if alt => self.history(true),
            "up" if alt => self.up(),
            "down" if alt => if let Some(p) = self.path() { self.open(p) },
            "home" if alt => self.go(self.home.clone()),
            "up" | "down" if self.mode == Mode::Palette => {
                self.picked = if key == "down" {
                    (self.picked + 1).min(self.results.len().saturating_sub(1))
                } else {
                    self.picked.saturating_sub(1)
                };
            }
            "up" => self.select(self.selected.saturating_sub(self.cols)),
            "down" => self.select(self.selected + self.cols),
            "left" => self.select(self.selected.saturating_sub(1)),
            "right" => self.select(self.selected + 1),
            "home" => self.select(0),
            "end" => self.select(usize::MAX),
            "enter" => match self.mode {
                Mode::Palette => if let Some((path, _)) = self.results.get(self.picked).cloned() {
                    self.mode = Mode::Browse;
                    match path.parent() {
                        Some(parent) if ctrl => self.go(parent.to_path_buf()),
                        _ => self.open(path),
                    }
                },
                Mode::Browse | Mode::Filter => if let Some(p) = self.path() {
                    if ctrl && p.is_dir() { self.new_tab(); }
                    self.open(p);
                },
                _ => self.submit(cx),
            },
            "backspace" if typing => { self.input.pop(); self.typed(cx); }
            "backspace" => self.up(),
            "c" if ctrl && !typing => self.copy(false),
            "x" if ctrl && !typing => self.copy(true),
            "v" if ctrl && !typing => self.paste(cx),
            "f2" if !typing => self.start(Mode::Rename),
            "delete" if !typing && shift => self.start(Mode::Confirm),
            "delete" if !typing => self.delete(cx),
            _ => if let (false, false, Some(c)) = (ctrl, alt, k.key_char.as_ref()) {
                if self.mode == Mode::Browse { self.start(Mode::Filter); }
                if self.mode != Mode::Confirm { self.input.push_str(c); self.typed(cx); }
            },
        }
        cx.notify();
    }
}

fn main() {
    Application::new().run(|cx: &mut App| {
        let options = WindowOptions { app_id: Some("raix-explorer".into()), ..Default::default() };
        cx.open_window(options, |window, cx| {
            let view = cx.new(|cx| {
                let home = PathBuf::from(std::env::var_os("HOME").expect("HOME is not set"));
                let mut files = Files {
                    focus: cx.focus_handle(), scroll: UniformListScrollHandle::new(),
                    dir: home.clone(), tabs: vec![home.clone()], tab: 0, home,
                    back: vec![], forward: vec![], items: vec![], shown: vec![],
                    selected: 0, cols: 1, grid: true, hidden: false, zoom: 1.,
                    mode: Mode::Browse, input: String::new(), target: None,
                    clip: None, status: String::new(), index: Arc::default(),
                    results: vec![], picked: 0, cancel: Arc::default(),
                    side_on: true, info_on: true, side_w: 200., info_w: 260., drag: None,
                };
                files.load();
                if !index_file(&files.home).exists() { files.reindex(cx); }
                files
            });
            window.focus(&view.read(cx).focus);
            view
        }).expect("could not open window");
        cx.on_window_closed(|cx| if cx.windows().is_empty() { cx.quit() }).detach();
        cx.activate(true);
    });
}