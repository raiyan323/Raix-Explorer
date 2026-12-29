use super::*;
use std::collections::HashMap;
use std::process::Command;
use std::sync::OnceLock;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(PartialEq, Clone)]
struct Drive { name: String, path: Option<PathBuf>, dev: String, phone: bool }

static DRIVES: Mutex<Vec<Drive>> = Mutex::new(Vec::new());
static SAVED: Mutex<Option<(bool, f32)>> = Mutex::new(None);
static CELLS: Mutex<Option<HashMap<PathBuf, Bounds<Pixels>>>> = Mutex::new(None);
static AREA: Mutex<(f32, f32)> = Mutex::new((0., 0.));
static BAND: Mutex<Option<((f32, f32), (f32, f32))>> = Mutex::new(None);
static STATS: Mutex<Option<HashMap<PathBuf, (Instant, Option<std::fs::Metadata>)>>> = Mutex::new(None);
static COUNT: Mutex<Option<(PathBuf, Instant, usize)>> = Mutex::new(None);
static ABOUT: AtomicBool = AtomicBool::new(false);
static WATCH: Once = Once::new();
static START: Once = Once::new();
const FRESH: Duration = Duration::from_secs(10);

fn prefs_file() -> PathBuf { config().with_file_name("prefs2") }

/// (show hidden, icon size). Hidden files are off by default.
pub(crate) fn prefs() -> (bool, f32) {
    let text = std::fs::read_to_string(prefs_file()).unwrap_or_default();
    let mut p = text.split_whitespace();
    (p.next() == Some("true"), p.next().and_then(|s| s.parse().ok()).unwrap_or(1.))
}

/// External drives and phones.
pub(super) fn slow(path: &std::path::Path) -> bool {
    ["/run/media", "/media", "/mnt", "/run/user"].iter().any(|p| path.starts_with(p))
}

/// File info, read from disk at most once in 10 seconds.
pub(super) fn meta(path: &std::path::Path) -> Option<std::fs::Metadata> {
    let mut guard = STATS.lock().unwrap();
    let map = guard.get_or_insert_with(HashMap::new);
    if let Some((at, m)) = map.get(path) {
        if at.elapsed() < FRESH { return m.clone(); }
    }
    if map.len() > 5000 { map.clear(); }
    let m = std::fs::metadata(path).ok();
    map.insert(path.to_path_buf(), (Instant::now(), m.clone()));
    m
}

fn count(path: &std::path::Path) -> usize {
    let mut c = COUNT.lock().unwrap();
    if let Some((p, at, n)) = c.as_ref() {
        if p == path && at.elapsed() < FRESH { return *n; }
    }
    let n = std::fs::read_dir(path).map_or(0, |r| r.count());
    *c = Some((path.to_path_buf(), Instant::now(), n));
    n
}

fn output(cmd: &str, args: &[&str]) -> String {
    Command::new(cmd).args(args).output()
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default()
}

fn field(line: &str, key: &str) -> String {
    line.split_once(&format!("{key}=\""))
        .and_then(|(_, r)| r.split('"').next()).unwrap_or("").to_string()
}

fn scan_drives() -> Vec<Drive> {
    let mut list = Vec::new();
    for l in output("lsblk", &["-Ppno", "NAME,HOTPLUG,FSTYPE,LABEL,MOUNTPOINT"]).lines() {
        let (dev, mount, label) = (field(l, "NAME"), field(l, "MOUNTPOINT"), field(l, "LABEL"));
        let external = field(l, "HOTPLUG") == "1" || mount.starts_with("/run/media")
            || mount.starts_with("/mnt");
        if !external || field(l, "FSTYPE").is_empty() || mount == "/" { continue; }
        list.push(Drive {
            name: if label.is_empty() { dev.clone() } else { label },
            path: (!mount.is_empty()).then(|| mount.into()), dev, phone: false,
        });
    }
    let gvfs = std::env::var("XDG_RUNTIME_DIR").map(|d| PathBuf::from(d).join("gvfs"));
    let mounted: Vec<_> = gvfs.ok().and_then(|d| std::fs::read_dir(d).ok())
        .map(|r| r.flatten().map(|e| e.path()).collect()).unwrap_or_default();
    for p in &mounted {
        list.push(Drive { name: "Phone".into(), path: Some(p.clone()), dev: String::new(), phone: true });
    }
    if mounted.is_empty() {
        for l in output("gio", &["mount", "-li"]).lines() {
            if let Some(uri) = l.trim().strip_prefix("activation_root=mtp://") {
                list.push(Drive { name: "Phone (click to mount)".into(), path: None,
                    dev: format!("mtp://{uri}"), phone: true });
            }
        }
    }
    list
}

pub(super) fn track(path: PathBuf) -> impl IntoElement {
    canvas(move |bounds, _, _| {
        CELLS.lock().unwrap().get_or_insert_with(HashMap::new).insert(path, bounds);
    }, |_, _, _, _| {}).absolute().top_0().left_0().size_full()
}

fn date(time: std::io::Result<SystemTime>) -> String {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    let offset = *OFFSET.get_or_init(|| {
        let z: i64 = output("date", &["+%z"]).trim().parse().unwrap_or(0);
        (z / 100) * 3600 + (z % 100) * 60
    });
    let Some(t) = time.ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()) else {
        return "—".into();
    };
    let s = t.as_secs() as i64 + offset;
    let z = s.div_euclid(86400) + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (d, m) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let y = yoe + era * 400 + i64::from(m <= 2);
    let day = s.rem_euclid(86400);
    format!("{d:02}/{m:02}/{y}  {:02}:{:02}", day / 3600, day % 3600 / 60)
}

impl Files {
    pub(super) fn start_frame(&mut self, cx: &mut Context<Self>) {
        CELLS.lock().unwrap().take();
        START.call_once(|| {
            (self.hidden, self.zoom) = prefs();
            self.load();
        });
        if !SETTINGS.load(Ordering::Relaxed) { ABOUT.store(false, Ordering::Relaxed); }
        let now = (self.hidden, self.zoom);
        let mut saved = SAVED.lock().unwrap();
        if *saved != Some(now) {
            let file = prefs_file();
            let done = file.parent().map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&file, format!("{} {}", now.0, now.1)));
            if let Err(e) = done { self.status = e.to_string(); }
            *saved = Some(now);
        }
        WATCH.call_once(|| {
            cx.spawn(async move |this, cx| loop {
                let found = cx.background_executor().spawn(async { scan_drives() }).await;
                let alive = this.update(cx, |_, cx| {
                    let mut d = DRIVES.lock().unwrap();
                    if *d != found { *d = found; cx.notify(); }
                });
                if alive.is_err() { break; }
                cx.background_executor().timer(Duration::from_secs(5)).await;
            }).detach();
        });
    }

    fn drag_to(&mut self, end: (f32, f32)) {
        let mut band = BAND.lock().unwrap();
        let Some((start, last)) = band.as_mut() else { return };
        *last = end;
        let (x1, x2) = (start.0.min(end.0), start.0.max(end.0));
        let (y1, y2) = (start.1.min(end.1), start.1.max(end.1));
        let cells = CELLS.lock().unwrap();
        sel().marks = cells.iter().flatten().filter(|(_, b)| {
            let (x, y) = (f32::from(b.origin.x), f32::from(b.origin.y));
            x < x2 && x + f32::from(b.size.width) > x1
                && y < y2 && y + f32::from(b.size.height) > y1
        }).map(|(p, _)| p.clone()).collect();
    }

    pub(super) fn band(&self, list: impl IntoElement, cx: &mut Context<Self>) -> Div {
        let rect = (*BAND.lock().unwrap()).map(|(a, b)| {
            let o = *AREA.lock().unwrap();
            div().absolute().left(px(a.0.min(b.0) - o.0)).top(px(a.1.min(b.1) - o.1))
                .w(px((a.0 - b.0).abs())).h(px((a.1 - b.1).abs()))
                .border_1().border_color(rgb(th().accent)).bg(rgba(0x5b45f533))
        });
        div().flex_1().min_h_0().relative().flex().flex_col()
            .child(canvas(|b, _, _| {
                *AREA.lock().unwrap() = (f32::from(b.origin.x), f32::from(b.origin.y));
            }, |_, _, _, _| {}).absolute().top_0().left_0().size_full())
            .child(list).children(rect)
            .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                let on_cell = CELLS.lock().unwrap().iter().flatten()
                    .any(|(_, b)| b.contains(&e.position));
                if !on_cell {
                    let at = (f32::from(e.position.x), f32::from(e.position.y));
                    *BAND.lock().unwrap() = Some((at, at));
                    sel().marks.clear();
                    t.selected = t.shown.len();
                    cx.notify();
                }
            }))
            .on_mouse_move(cx.listener(|t, e: &MouseMoveEvent, _, cx| {
                if BAND.lock().unwrap().is_none() { return; }
                if e.pressed_button == Some(MouseButton::Left) {
                    t.drag_to((f32::from(e.position.x), f32::from(e.position.y)));
                } else {
                    BAND.lock().unwrap().take();
                }
                cx.notify();
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(|_, _, _, cx| {
                BAND.lock().unwrap().take();
                cx.notify();
            }))
    }

    pub(super) fn sidebar(&self, cx: &mut Context<Self>) -> Div {
        let row = |label: String, art: Option<PathBuf>, on: bool| {
            div().h(px(36.)).px_3().flex().items_center().gap_3().rounded_lg().cursor_pointer()
                .hover(|s| s.bg(rgb(th().card))).when(on, |d| d.bg(rgb(th().sel)))
                .children(art.map(|p| img(p).w(px(20.)).h(px(20.))))
                .child(div().truncate().child(label))
        };
        let places = ["Home", "Desktop", "Documents", "Downloads", "Music", "Pictures", "Videos", "Trash"];
        let drives = DRIVES.lock().unwrap().clone();
        div().w(px(self.side_w)).flex_none().overflow_hidden().p_3().flex().flex_col().gap_1()
            .bg(rgb(th().panel)).child(div().pb_2().text_lg().child("Raix Files"))
            .children(places.into_iter().map(|name| {
                let path = match name {
                    "Home" => self.home.clone(),
                    "Trash" => self.trash_dir(),
                    _ => self.home.join(name),
                };
                let art = match name {
                    "Home" => icons::find(&["user-home", "folder-home", "folder"]),
                    "Trash" => icons::find(&["user-trash"])
                        .filter(|p| p.to_string_lossy().contains("Raix-Icons"))
                        .or_else(|| icons::find(&["folder"])),
                    _ => icons::for_path(&path, true),
                };
                row(name.into(), art, path == self.dir).id(name)
                    .on_click(cx.listener(move |t, _, _, cx| { t.go(path.clone()); cx.notify() }))
            }))
            .child(div().pt_3().px_2().text_xs().text_color(rgb(th().dim)).child("Devices"))
            .children(drives.into_iter().enumerate().map(|(i, d)| {
                let art = icons::find(if d.phone { &["phone", "smartphone"] }
                    else { &["drive-removable-media", "drive-harddisk"] });
                let on = d.path.as_ref() == Some(&self.dir);
                row(d.name.clone(), art, on).id(("drive", i))
                    .on_click(cx.listener(move |t, _, _, cx| {
                        if let Some(p) = d.path.clone() { t.go(p); } else {
                            let (dev, phone) = (d.dev.clone(), d.phone);
                            t.job(cx, move || {
                                let mut c = Command::new(if phone { "gio" } else { "udisksctl" });
                                if phone { c.args(["mount", &dev]); }
                                else { c.args(["mount", "-b", &dev]); }
                                let o = c.output().map_err(|e| e.to_string())?;
                                if o.status.success() { Ok(()) }
                                else { Err(String::from_utf8_lossy(&o.stderr).into_owned()) }
                            });
                        }
                        cx.notify();
                    }))
            }))
            .child(div().flex_1())
            .child(self.button("settings", "⚙  Settings", cx,
                |_, _| SETTINGS.store(true, Ordering::Relaxed)))
    }

    pub(super) fn trash_bar(&self, cx: &mut Context<Self>) -> Div {
        div().mx_2().px_2().flex().items_center().justify_between()
            .child(div().text_lg().child("Trash"))
            .child(div().px_3().py_1().rounded_lg().bg(rgb(th().card)).cursor_pointer()
                .child("Options ▾")
                .on_mouse_down(MouseButton::Left, cx.listener(|t, e: &MouseDownEvent, _, cx| {
                    set_menu(Some((f32::from(e.position.x), f32::from(e.position.y),
                        t.current().is_some())));
                    cx.stop_propagation();
                    cx.notify();
                })))
    }

    pub(super) fn info(&self, cx: &mut Context<Self>) -> Div {
        let panel = div().w(px(self.info_w)).flex_none().overflow_hidden().p_4().flex().flex_col()
            .items_center().gap_2().bg(rgb(th().panel));
        let Some(i) = self.current() else { return panel };
        let mut rows = vec![
            ("Type", if i.is_dir { "Folder".to_string() } else {
                i.path.extension().map_or("File".into(), |e| format!("{} file", e.to_string_lossy()))
            }),
            ("Size", if !i.is_dir { human(i.size) }
                else if slow(&i.path) { "—".into() }
                else { format!("{} items", count(&i.path)) }),
        ];
        if let Some(m) = meta(&i.path) {
            rows.push(("Modified", date(m.modified())));
            rows.push(("Created", date(m.created())));
            rows.push(("Opened", date(m.accessed())));
        }
        rows.push(("Location", i.path.parent().map_or(String::new(), |p| p.display().to_string())));
        panel.child(icon(&i.path, i.is_dir, 160.))
            .child(div().w_full().truncate().text_lg().child(i.name.clone()))
            .children(rows.into_iter().map(|(k, v)| div().w_full().flex().flex_col()
                .child(div().text_xs().text_color(rgb(th().dim)).child(k))
                .child(div().child(v))))
            .child(self.button("open", "Open", cx, |t, _| {
                if let Some(p) = t.path() { t.open(p) }
            }).w_full())
    }

    pub(super) fn settings(&self, cx: &mut Context<Self>) -> Div {
        let card = div().w(px(420.)).p_4().flex().flex_col().gap_3().rounded_xl()
            .bg(rgb(th().panel));
        if ABOUT.load(Ordering::Relaxed) {
            return overlay().child(card.items_center()
                .child(div().text_xl().child(env!("CARGO_PKG_NAME")))
                .child(div().text_color(rgb(th().dim))
                    .child(concat!("Version ", env!("CARGO_PKG_VERSION"))))
                .child(div().child(env!("CARGO_PKG_DESCRIPTION")))
                .child(self.button("back-about", "Back", cx,
                    |_, _| ABOUT.store(false, Ordering::Relaxed))));
        }
        let title = |s: &'static str| div().text_xs().text_color(rgb(th().dim)).child(s);
        let themes = div().flex().gap_2().children(THEMES.iter().enumerate().map(|(i, theme)| {
            div().id(("theme", i)).flex_1().p_3().flex().flex_col().items_center().gap_2()
                .rounded_lg().border_2().cursor_pointer()
                .border_color(rgb(if THEME.load(Ordering::Relaxed) == i { th().accent } else { th().card }))
                .child(div().w_full().h(px(40.)).rounded_md().bg(rgb(theme.bg)))
                .child(theme.name)
                .on_click(cx.listener(move |t, _, _, cx| {
                    THEME.store(i, Ordering::Relaxed);
                    let done = config().parent().map_or(Ok(()), std::fs::create_dir_all)
                        .and_then(|_| std::fs::write(config(), i.to_string()));
                    if let Err(e) = done { t.status = e.to_string(); }
                    cx.notify();
                }))
        }));
        let sizes: [(&str, f32); 3] = [("Small", 0.8), ("Medium", 1.0), ("Large", 1.4)];
        let size = div().flex().gap_2().children(sizes.into_iter().map(|(name, z)| {
            div().id(name).flex_1().py_2().flex().justify_center().rounded_lg().cursor_pointer()
                .bg(rgb(if self.zoom == z { th().accent } else { th().card })).child(name)
                .on_click(cx.listener(move |t, _, _, cx| { t.zoom = z; cx.notify() }))
        }));
        overlay().child(card.child(div().text_lg().child("Settings"))
            .child(title("Theme")).child(themes)
            .child(title("Folder and file size")).child(size)
            .child(title("Files"))
            .child(self.button("hidden",
                if self.hidden { "Show hidden files: On" } else { "Show hidden files: Off" },
                cx, |t, _| { t.hidden = !t.hidden; t.load(); }))
            .child(self.button("about", "About", cx,
                |_, _| ABOUT.store(true, Ordering::Relaxed)))
            .child(self.button("done", "Done", cx,
                |_, _| SETTINGS.store(false, Ordering::Relaxed))))
    }
}