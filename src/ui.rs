use super::*;
use std::collections::BTreeSet;
use std::sync::{atomic::AtomicUsize, Mutex, MutexGuard, Once};

#[path = "extra.rs"]
pub(crate) mod extra;
#[path = "dialog.rs"]
mod dialog;

struct Theme { name: &'static str, bg: u32, panel: u32, card: u32, sel: u32, accent: u32, text: u32, dim: u32 }

const THEMES: [Theme; 3] = [
    Theme { name: "Moonlit", bg: 0x0b0a1a, panel: 0x12102a, card: 0x1a1740, sel: 0x2d2270,
            accent: 0x5b45f5, text: 0xe8e6ff, dim: 0x9d97d6 },
    Theme { name: "Dark", bg: 0x191919, panel: 0x202020, card: 0x2d2d2d, sel: 0x3d3d3d,
            accent: 0x4cc2ff, text: 0xf0f0f0, dim: 0xa0a0a0 },
    Theme { name: "Light", bg: 0xffffff, panel: 0xf3f3f3, card: 0xe9e9e9, sel: 0xcce8ff,
            accent: 0x0067c0, text: 0x1b1b1b, dim: 0x66666c },
];
const DANGER: u32 = 0xc0364a;

static THEME: AtomicUsize = AtomicUsize::new(0);
static LOADED: Once = Once::new();
static SETTINGS: AtomicBool = AtomicBool::new(false);
static MENU: Mutex<Option<(f32, f32, bool)>> = Mutex::new(None);

struct Selection {
    marks: BTreeSet<PathBuf>, anchor: usize, banding: bool, dir: Option<PathBuf>,
    clip: Vec<PathBuf>, cut: bool, doomed: Vec<PathBuf>,
}
static SELECTION: Mutex<Selection> = Mutex::new(Selection {
    marks: BTreeSet::new(), anchor: 0, banding: false, dir: None,
    clip: Vec::new(), cut: false, doomed: Vec::new(),
});

fn sel() -> MutexGuard<'static, Selection> { SELECTION.lock().unwrap() }
fn set_menu(value: Option<(f32, f32, bool)>) { *MENU.lock().unwrap() = value; }

fn config() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(".config/raix-files/theme")
}

fn th() -> &'static Theme {
    LOADED.call_once(|| {
        let saved = std::fs::read_to_string(config()).ok().and_then(|s| s.trim().parse().ok());
        THEME.store(saved.unwrap_or(0), Ordering::Relaxed);
    });
    &THEMES[THEME.load(Ordering::Relaxed) % THEMES.len()]
}

fn icon(path: &std::path::Path, is_dir: bool, s: f32) -> AnyElement {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let picture = !is_dir && !extra::slow(path)
        && ["png", "jpg", "jpeg", "svg", "gif", "webp", "bmp"].contains(&ext.as_str())
        && extra::meta(path).is_some_and(|m| m.len() < 1_000_000);
    let source = if picture { Some(path.to_path_buf()) } else { icons::for_path(path, is_dir) };
    match source {
        Some(p) => img(p).w(px(s)).h(px(s)).flex_none().object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => div().w(px(s)).h(px(s)).flex_none().rounded_md()
            .bg(rgb(if is_dir { th().accent } else { th().dim })).into_any_element(),
    }
}

fn age(path: &std::path::Path) -> String {
    let secs = extra::meta(path).and_then(|m| m.modified().ok())
        .and_then(|t| t.elapsed().ok()).map(|d| d.as_secs());
    match secs {
        None => "—".into(),
        Some(s) if s < 3600 => format!("{} min ago", s / 60),
        Some(s) if s < 86400 => format!("{} hours ago", s / 3600),
        Some(s) => format!("{} days ago", s / 86400),
    }
}

fn overlay() -> Div {
    div().absolute().top_0().left_0().size_full().flex().justify_center().items_center()
        .bg(rgba(0x00000099)).occlude()
}

type Run = fn(&mut Files, &mut Context<Files>);

impl Files {
    fn marked(&self) -> Vec<PathBuf> {
        let list: Vec<PathBuf> = {
            let s = sel();
            self.shown.iter().map(|&i| &self.items[i].path)
                .filter(|p| s.marks.contains(*p)).cloned().collect()
        };
        if list.is_empty() { self.path().into_iter().collect() } else { list }
    }

    fn range(&mut self, row: usize) {
        let mut s = sel();
        let (a, b) = (s.anchor.min(row), s.anchor.max(row));
        s.marks = (a..=b).filter_map(|r| self.shown.get(r))
            .map(|&i| self.items[i].path.clone()).collect();
        self.selected = row;
    }

    fn click(&mut self, row: usize, ctrl: bool, shift: bool) {
        if shift {
            self.range(row);
        } else if ctrl {
            let current = self.path();
            let path = self.items[self.shown[row]].path.clone();
            let mut s = sel();
            if s.marks.is_empty() { s.marks.extend(current); }
            if !s.marks.remove(&path) { s.marks.insert(path); self.selected = row; }
            else if s.marks.is_empty() { self.selected = self.shown.len(); }
            s.anchor = row;
        } else {
            self.selected = row;
            let mut s = sel();
            s.marks.clear();
            s.anchor = row;
        }
        sel().banding = true;
    }

    fn clip_marked(&mut self, cut: bool) {
        let list = self.marked();
        if list.is_empty() { return; }
        self.status = format!("{} {} item(s)", if cut { "Cut" } else { "Copied" }, list.len());
        let mut s = sel();
        s.clip = list;
        s.cut = cut;
    }

    fn paste_clip(&mut self, cx: &mut Context<Self>) {
        let (list, cut) = {
            let mut s = sel();
            let data = (s.clip.clone(), s.cut);
            if s.cut { s.clip.clear(); }
            data
        };
        if list.is_empty() { return; }
        let dir = self.dir.clone();
        self.job(cx, move || {
            let errors: Vec<String> = list.iter()
                .filter_map(|p| fsops::paste(p, &dir, cut).err())
                .map(|e| e.to_string()).collect();
            if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
        });
    }

    fn trash_marked(&mut self, cx: &mut Context<Self>) {
        let list = self.marked();
        if list.is_empty() { return; }
        sel().marks.clear();
        self.job(cx, move || trash::delete_all(list).map_err(|e| e.to_string()));
    }

    fn ask(&mut self, list: Vec<PathBuf>) {
        if list.is_empty() { return; }
        sel().doomed = list;
        self.mode = Mode::Confirm;
    }

    fn ask_destroy(&mut self) { self.ask(self.marked()) }

    fn ask_empty(&mut self) {
        match std::fs::read_dir(self.trash_dir()) {
            Ok(read) => self.ask(read.flatten().map(|e| e.path()).collect()),
            Err(e) => self.status = e.to_string(),
        }
    }

    fn confirm_destroy(&mut self, cx: &mut Context<Self>) {
        let list = std::mem::take(&mut sel().doomed);
        sel().marks.clear();
        self.mode = Mode::Browse;
        self.job(cx, move || trashbin::destroy(list));
    }

    fn keys(&mut self, e: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.edit_key(e, cx) { cx.notify(); return; }
        let k = &e.keystroke;
        let (ctrl, shift) = (k.modifiers.control, k.modifiers.shift);
        let key = k.key.as_str();
        let menu_open = MENU.lock().unwrap().is_some();
        if menu_open || SETTINGS.load(Ordering::Relaxed) || self.mode == Mode::Confirm {
            if key == "escape" {
                set_menu(None);
                SETTINGS.store(false, Ordering::Relaxed);
                self.mode = Mode::Browse;
            } else if key == "enter" && self.mode == Mode::Confirm {
                self.confirm_destroy(cx);
            }
            cx.notify();
            return;
        }
        let before = self.mode;
        let browse = before == Mode::Browse;
        let arrow = matches!(key, "up" | "down" | "left" | "right" | "home" | "end");
        if browse && ctrl && key == "a" {
            let all = self.shown.iter().map(|&i| self.items[i].path.clone()).collect();
            sel().marks = all;
        } else if browse && ctrl && (key == "c" || key == "x") {
            self.clip_marked(key == "x");
        } else if browse && ctrl && key == "v" {
            self.paste_clip(cx);
        } else if browse && key == "delete" {
            if shift || self.in_trash() { self.ask_destroy(); } else { self.trash_marked(cx); }
        } else if browse && shift && arrow && !k.modifiers.alt {
            let last = self.shown.len().saturating_sub(1);
            let row = match key {
                "up" => self.selected.saturating_sub(self.cols),
                "down" => self.selected + self.cols,
                "left" => self.selected.saturating_sub(1),
                "right" => self.selected + 1,
                "home" => 0,
                _ => last,
            }.min(last);
            self.select(row);
            self.range(row);
        } else if browse && key == "f2" && self.marked().len() > 1 {
            self.status = "Select one item to rename".into();
        } else {
            self.key(e, window, cx);
            if key == "escape" || self.mode == Mode::Filter || before == Mode::Rename
                || (browse && arrow) {
                let mut s = sel();
                s.marks.clear();
                s.anchor = self.selected;
            }
        }
        cx.notify();
    }

    fn button(&self, id: &'static str, label: &'static str, cx: &mut Context<Self>, run: Run)
        -> Stateful<Div> {
        div().id(id).h(px(32.)).px_3().flex().flex_none().items_center().justify_center()
            .rounded_md().bg(rgb(th().card)).cursor_pointer()
            .hover(|s| s.bg(rgb(th().sel))).child(label)
            .on_click(cx.listener(move |t, _, _, cx| { run(t, cx); cx.notify() }))
    }

    /// Flat command bar button with an icon from the theme.
    fn tool(&self, label: &'static str, name: &'static str, cx: &mut Context<Self>, run: Run)
        -> Stateful<Div> {
        div().id(label).h(px(32.)).px_2().flex().flex_none().items_center().gap_2().rounded_md()
            .cursor_pointer().hover(|s| s.bg(rgb(th().card)))
            .children(icons::find(&[name]).map(|p| img(p).w(px(16.)).h(px(16.))))
            .child(label)
            .on_click(cx.listener(move |t, _, _, cx| { run(t, cx); cx.notify() }))
    }

    fn danger(&self, id: &'static str, label: &'static str, cx: &mut Context<Self>, run: Run)
        -> Stateful<Div> {
        self.button(id, label, cx, run).bg(rgb(DANGER)).text_color(rgb(0xffffff))
    }

    fn handle(&self, side: bool, cx: &mut Context<Self>) -> Div {
        div().w(px(4.)).h_full().flex_none().cursor_col_resize().bg(rgb(th().card))
            .hover(|s| s.bg(rgb(th().accent)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |t, _, _, _| t.drag = Some(side)))
    }

    fn cell(&self, row: usize, cx: &mut Context<Self>) -> Stateful<Div> {
        let item = &self.items[self.shown[row]];
        let z = self.zoom;
        let on = {
            let s = sel();
            s.marks.contains(&item.path) || (s.marks.is_empty() && row == self.selected)
        };
        let base = div().id(("item", row)).flex().items_center().rounded_md().cursor_pointer()
            .overflow_hidden().border_1().border_color(rgba(0x00000000))
            .hover(|s| s.bg(rgb(th().card)))
            .when(on, |d| d.bg(rgb(th().sel)).border_color(rgb(th().accent)))
            .on_mouse_down(MouseButton::Left, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                t.click(row, e.modifiers.control, e.modifiers.shift);
                cx.notify();
            }))
            .on_mouse_move(cx.listener(move |t, e: &MouseMoveEvent, _, cx| {
                let banding = sel().banding;
                if banding && e.pressed_button == Some(MouseButton::Left) && row != t.selected {
                    t.range(row);
                    cx.notify();
                }
            }))
            .on_click(cx.listener(move |t, e: &ClickEvent, _, cx| {
                if e.click_count() == 2 {
                    t.selected = row;
                    if let Some(p) = t.path() { t.open(p) }
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Right, cx.listener(move |t, e: &MouseDownEvent, _, cx| {
                let path = t.items[t.shown[row]].path.clone();
                {
                    let mut s = sel();
                    if !s.marks.contains(&path) { s.marks.clear(); }
                }
                t.selected = row;
                set_menu(Some((f32::from(e.position.x), f32::from(e.position.y), true)));
                cx.stop_propagation();
                cx.notify();
            }));
        let base = base.relative().child(extra::track(item.path.clone()));
        if self.grid {
            base.w(px(116. * z)).h(px(112. * z)).flex_col().justify_center().gap_1()
                .child(icon(&item.path, item.is_dir, 68. * z))
                .child(div().w_full().px_1().flex().justify_center()
                    .child(div().truncate().child(item.name.clone())))
        } else {
            let kind = if item.is_dir { "File folder".to_string() } else {
                item.path.extension()
                    .map_or("File".into(), |e| format!("{} file", e.to_string_lossy()))
            };
            let size = if item.is_dir { String::new() } else { human(item.size) };
            let col = |w: f32, text: String| div().w(px(w)).flex_none().truncate()
                .text_color(rgb(th().dim)).child(text);
            base.h(px(32. * z)).w_full().px_3().gap_3()
                .child(icon(&item.path, item.is_dir, 22. * z))
                .child(div().flex_1().min_w_0().truncate().child(item.name.clone()))
                .child(col(110., age(&item.path)))
                .child(col(90., kind))
                .child(col(75., size))
        }
    }

    fn columns(&self) -> Div {
        let col = |w: f32, text: &'static str| div().w(px(w)).flex_none().child(text);
        div().mx_2().px_3().py_1().flex().gap_3().border_1().border_color(rgba(0x00000000))
            .text_xs().text_color(rgb(th().dim))
            .child(div().w(px(22. * self.zoom)).flex_none())
            .child(div().flex_1().min_w_0().child("Name"))
            .child(col(110., "Modified"))
            .child(col(90., "Type"))
            .child(col(75., "Size"))
    }

    fn tab_strip(&self, cx: &mut Context<Self>) -> Div {
        div().flex().items_end().gap_1().px_2().pt_2().bg(rgb(th().panel))
            .children((0..self.tabs.len()).map(|i| {
                let dir = if i == self.tab { &self.dir } else { &self.tabs[i] };
                let title = dir.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned());
                div().id(("tab", i)).w(px(200.)).min_w_0().h(px(34.)).px_3().flex().items_center()
                    .gap_2().rounded_t_lg().cursor_pointer()
                    .bg(rgb(if i == self.tab { th().bg } else { th().panel }))
                    .hover(|s| s.bg(rgb(th().card)))
                    .child(icon(dir, true, 16.))
                    .child(div().flex_1().min_w_0().truncate().child(title))
                    .child(div().id(("close", i)).px_1().rounded_sm()
                        .hover(|s| s.bg(rgb(DANGER))).child("×")
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.switch_tab(i);
                            t.close_tab();
                            cx.stop_propagation();
                            cx.notify();
                        })))
                    .on_click(cx.listener(move |t, _, _, cx| { t.switch_tab(i); cx.notify() }))
            }))
            .child(self.tool("+", "", cx, |t, _| t.new_tab()))
    }

    fn header(&self, cx: &mut Context<Self>) -> Div {
        let box_style = || div().h(px(32.)).px_2().flex().items_center().rounded_md()
            .bg(rgb(th().card)).border_1().border_color(rgb(th().card)).overflow_hidden();
        let address = if self.mode == Mode::Location {
            box_style().flex_1().min_w_0().border_color(rgb(th().accent))
                .child(format!("{}|", self.input))
        } else {
            let mut parts: Vec<PathBuf> =
                self.dir.ancestors().take(5).map(|p| p.to_path_buf()).collect();
            parts.reverse();
            box_style().flex_1().min_w_0().gap_1().cursor_text()
                .on_mouse_down(MouseButton::Left, cx.listener(|t, _, _, cx| {
                    t.start(Mode::Location);
                    cx.notify();
                }))
                .children(parts.into_iter().enumerate().map(|(i, p)| {
                    let name = if p == self.home { "Home".into() } else {
                        p.file_name().map_or("/".into(), |n| n.to_string_lossy().into_owned())
                    };
                    div().id(("crumb", i)).px_2().rounded_sm().cursor_pointer()
                        .hover(|s| s.bg(rgb(th().sel))).child(format!("{name}  ›"))
                        .on_mouse_down(MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .on_click(cx.listener(move |t, _, _, cx| { t.go(p.clone()); cx.notify() }))
                }))
        };
        let (hint, active) = if self.mode == Mode::Filter {
            (format!("{}|", self.input), true)
        } else {
            ("Search  (Ctrl+K)".to_string(), false)
        };
        let search = box_style().w(px(220.)).flex_none().cursor_text()
            .when(active, |d| d.border_color(rgb(th().accent)))
            .text_color(rgb(if active { th().text } else { th().dim })).child(hint)
            .on_mouse_down(MouseButton::Left, cx.listener(|t, _, _, cx| {
                t.start(Mode::Palette);
                cx.notify();
            }));
        div().flex().gap_1().p_2().items_center().bg(rgb(th().bg))
            .child(self.tool("←", "", cx, |t, _| t.history(false)))
            .child(self.tool("→", "", cx, |t, _| t.history(true)))
            .child(self.tool("↑", "", cx, |t, _| t.up()))
            .child(self.tool("⟳", "", cx, |t, cx| { t.load(); t.reindex(cx) }))
            .child(address)
            .child(search)
    }

    fn command_bar(&self, cx: &mut Context<Self>) -> Div {
        let line = || div().w(px(1.)).h(px(20.)).mx_1().bg(rgb(th().sel));
        div().flex().gap_1().px_2().pb_2().items_center().overflow_hidden()
            .border_b_1().border_color(rgb(th().card))
            .child(self.tool("New", "folder-new", cx, |t, _| t.start(Mode::NewFolder)))
            .child(line())
            .child(self.tool("Cut", "edit-cut", cx, |t, _| t.clip_marked(true)))
            .child(self.tool("Copy", "edit-copy", cx, |t, _| t.clip_marked(false)))
            .child(self.tool("Paste", "edit-paste", cx, |t, cx| t.paste_clip(cx)))
            .child(self.tool("Rename", "document-edit", cx, |t, _| {
                if t.marked().len() == 1 { t.start(Mode::Rename) }
                else { t.status = "Select one item to rename".into() }
            }))
            .child(self.tool("Delete", "edit-delete", cx, |t, cx| t.trash_marked(cx)))
            .child(div().flex_1())
            .child(self.tool("Sidebar", "", cx, |t, _| t.side_on = !t.side_on))
            .child(self.tool("Details", "", cx, |t, _| t.info_on = !t.info_on))
    }

    fn menu(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let (x, y, on_item) = (*MENU.lock().unwrap())?;
        let mut actions: Vec<(&'static str, Run)> = Vec::new();
        if on_item {
            actions.push(("Open", |t, _| if let Some(p) = t.path() { t.open(p) }));
            actions.push(("Cut", |t, _| t.clip_marked(true)));
            actions.push(("Copy", |t, _| t.clip_marked(false)));
            if self.in_trash() {
                actions.push(("Restore file", |t, cx| { let l = t.marked(); t.restore(l, cx) }));
            } else {
                actions.push(("Rename", |t, _| t.start(Mode::Rename)));
                actions.push(("Move to Trash", |t, cx| t.trash_marked(cx)));
            }
            actions.push(("Delete permanently", |t, _| t.ask_destroy()));
        }
        if self.in_trash() {
            actions.push(("Empty Trash", |t, _| t.ask_empty()));
        } else {
            actions.push(("Paste", |t, cx| t.paste_clip(cx)));
            actions.push(("New folder", |t, _| t.start(Mode::NewFolder)));
        }
        actions.push(("Open in Terminal", |t, _| t.terminal()));
        let size = window.viewport_size();
        let left = x.min(f32::from(size.width) - 230.);
        let top = y.min(f32::from(size.height) - actions.len() as f32 * 32. - 16.).max(0.);
        let list = div().absolute().left(px(left)).top(px(top)).w(px(220.)).p_1().flex().flex_col()
            .rounded_lg().border_1().border_color(rgb(th().sel)).bg(rgb(th().panel)).shadow_lg()
            .occlude()
            .children(actions.into_iter().map(|(label, run)| {
                div().id(label).h(px(32.)).px_3().flex().items_center().rounded_md()
                    .cursor_pointer().hover(|s| s.bg(rgb(th().sel))).child(label)
                    .on_click(cx.listener(move |t, _, _, cx| {
                        set_menu(None);
                        run(t, cx);
                        cx.notify();
                    }))
            }));
        Some(div().absolute().top_0().left_0().size_full().occlude()
            .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| { set_menu(None); cx.notify() }))
            .child(list))
    }

    fn confirm(&self, cx: &mut Context<Self>) -> Div {
        let (count, names) = {
            let s = sel();
            let names: Vec<String> = s.doomed.iter().take(4)
                .filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
            (s.doomed.len(), names)
        };
        overlay().child(div().w(px(420.)).p_4().flex().flex_col().gap_2().rounded_xl()
            .bg(rgb(th().panel))
            .child(div().text_lg().child(format!("Permanently delete {count} item(s)?")))
            .children(names.into_iter().map(|n| div().truncate().child(n)))
            .child(div().text_color(rgb(th().dim)).child("This cannot be undone."))
            .child(div().flex().justify_end().gap_2()
                .child(self.button("cancel", "Cancel", cx, |t, _| t.mode = Mode::Browse))
                .child(self.danger("confirm", "Delete", cx, |t, cx| t.confirm_destroy(cx)))))
    }

    fn palette(&self, cx: &mut Context<Self>) -> Div {
        let results = uniform_list("results", self.results.len(),
            cx.processor(|t, range: Range<usize>, _, cx| {
                range.map(|i| {
                    let (path, is_dir) = t.results[i].clone();
                    div().id(("hit", i)).h(px(40.)).px_3().flex().items_center().gap_3()
                        .rounded_md().cursor_pointer()
                        .when(i == t.picked, |d| d.bg(rgb(th().sel)))
                        .child(icon(&path, is_dir, 26.))
                        .child(div().flex_1().truncate().child(path.display().to_string()))
                        .on_click(cx.listener(move |t, _, _, cx| {
                            t.mode = Mode::Browse;
                            t.open(path.clone());
                            cx.notify();
                        }))
                }).collect::<Vec<_>>()
            })).flex_1();
        overlay().child(div().w(px(660.)).h(px(440.)).p_3().flex().flex_col().gap_2().rounded_xl()
            .bg(rgb(th().panel))
            .child(div().p_2().rounded_md().bg(rgb(th().card))
                .child(format!("Search: {}|", self.input)))
            .child(results))
    }
}

impl Render for Files {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.start_frame(cx);
        {
            let mut s = sel();
            if s.dir.as_ref() != Some(&self.dir) {
                s.dir = Some(self.dir.clone());
                s.marks.clear();
                s.anchor = 0;
            }
        }
        let used = if self.side_on { self.side_w } else { 0. }
            + if self.info_on { self.info_w } else { 0. } + 30.;
        self.cols = if self.grid {
            let width = f32::from(window.viewport_size().width) - used;
            (width / (116. * self.zoom + 4.)).max(1.) as usize
        } else { 1 };
        let cols = self.cols;
        let list = uniform_list("files", self.shown.len().div_ceil(cols),
            cx.processor(move |t, range: Range<usize>, _, cx| {
                range.map(|r| {
                    let end = ((r + 1) * cols).min(t.shown.len());
                    div().flex().gap_1().w_full().children((r * cols..end).map(|i| t.cell(i, cx)))
                }).collect::<Vec<_>>()
            })).track_scroll(self.scroll.clone()).flex_1().p_2();
        let count = self.marked().len();
        let commands = if self.in_trash() { self.trash_bar(cx).pb_2() }
            else { self.command_bar(cx) };
        let columns = (!self.grid).then(|| self.columns());
        let main = div().flex_1().min_w_0().min_h_0().flex().flex_col()
            .on_mouse_down(MouseButton::Right, cx.listener(|_, e: &MouseDownEvent, _, cx| {
                set_menu(Some((f32::from(e.position.x), f32::from(e.position.y), false)));
                cx.notify();
            }))
            .children(columns)
            .child(self.band(list, cx));
        let status = div().h(px(28.)).flex_none().px_3().flex().items_center().gap_4()
            .bg(rgb(th().panel)).text_xs().text_color(rgb(th().dim))
            .child(format!("{} items", self.shown.len()))
            .child(format!("{count} selected"))
            .child(div().flex_1().min_w_0().truncate().child(self.status.clone()))
            .child(self.tool(if self.grid { "Details view" } else { "Icons view" }, "", cx,
                |t, _| t.grid = !t.grid));
        let sidebar = self.side_on.then(|| self.sidebar(cx));
        let left = self.side_on.then(|| self.handle(true, cx));
        let right = self.info_on.then(|| self.handle(false, cx));
        let info = self.info_on.then(|| self.info(cx));
        let body = div().flex_1().min_h_0().flex()
            .children(sidebar).children(left).child(main).children(right).children(info);
        let tabs = self.tab_strip(cx);
        let header = self.header(cx);
        let palette = (self.mode == Mode::Palette).then(|| self.palette(cx));
        let menu = self.menu(window, cx);
        let settings = SETTINGS.load(Ordering::Relaxed).then(|| self.settings(cx));
        let confirm = (self.mode == Mode::Confirm).then(|| self.confirm(cx));
        let name = self.name_dialog(cx);
        div().size_full().flex().flex_col().bg(rgb(th().bg)).text_color(rgb(th().text)).text_sm()
            .track_focus(&self.focus).on_key_down(cx.listener(Self::keys))
            .on_mouse_up(MouseButton::Left, cx.listener(|t, _, _, _| {
                t.drag = None;
                sel().banding = false;
            }))
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, window, cx| {
                if e.pressed_button != Some(MouseButton::Left) { t.drag = None; }
                let x = f32::from(e.position.x);
                match t.drag {
                    Some(true) if x < 110. => { t.side_on = false; t.drag = None; }
                    Some(true) => t.side_w = x.clamp(160., 360.),
                    Some(false) => {
                        let w = f32::from(window.viewport_size().width) - x;
                        if w < 160. { t.info_on = false; t.drag = None; }
                        else { t.info_w = w.clamp(230., 420.); }
                    }
                    None => return,
                }
                cx.notify();
            }))
            .child(tabs).child(header).child(commands).child(body).child(status)
            .children(palette).children(menu).children(settings).children(confirm).children(name)
    }
}