use super::*;

struct Edit { mode: Mode, cursor: usize, anchor: usize }
static EDIT: Mutex<Option<Edit>> = Mutex::new(None);

fn splice(text: &mut Vec<char>, ed: &mut Edit, from: usize, to: usize, new: &str) {
    text.splice(from..to, new.chars());
    ed.cursor = from + new.chars().count();
    ed.anchor = ed.cursor;
}

fn place(at: usize, select: bool) {
    if let Some(ed) = EDIT.lock().unwrap().as_mut() {
        ed.cursor = at;
        if !select { ed.anchor = at; }
    }
}

impl Files {
    fn sync(&mut self) {
        let mut edit = EDIT.lock().unwrap();
        if !matches!(self.mode, Mode::NewFolder | Mode::Rename) { *edit = None; return; }
        if edit.as_ref().is_some_and(|e| e.mode == self.mode) { return; }
        if self.mode == Mode::NewFolder { self.input = "New folder".into(); }
        let mut end = self.input.chars().count();
        let is_file = self.target.as_ref().is_some_and(|p| !p.is_dir());
        if self.mode == Mode::Rename && is_file {
            if let Some(dot) = self.input.rfind('.').filter(|&d| d > 0) {
                end = self.input[..dot].chars().count();
            }
        }
        *edit = Some(Edit { mode: self.mode, cursor: end, anchor: 0 });
    }

    fn close_name(&mut self) {
        self.mode = Mode::Browse;
        EDIT.lock().unwrap().take();
    }

    fn accept_name(&mut self, cx: &mut Context<Self>) {
        let same = self.mode == Mode::Rename && self.target.as_ref()
            .and_then(|p| p.file_name()).is_some_and(|n| n.to_string_lossy() == self.input);
        if same { self.close_name(); return; }
        EDIT.lock().unwrap().take();
        self.submit(cx);
    }

    /// Returns true when the dialog used the key.
    pub(super) fn edit_key(&mut self, e: &KeyDownEvent, cx: &mut Context<Self>) -> bool {
        if !matches!(self.mode, Mode::NewFolder | Mode::Rename) { return false; }
        self.sync();
        let k = &e.keystroke;
        let (ctrl, shift) = (k.modifiers.control, k.modifiers.shift);
        match k.key.as_str() {
            "enter" => { self.accept_name(cx); return true; }
            "escape" => { self.close_name(); return true; }
            _ => {}
        }
        let mut text: Vec<char> = self.input.chars().collect();
        let mut guard = EDIT.lock().unwrap();
        let Some(ed) = guard.as_mut() else { return true };
        let len = text.len();
        let (a, b) = (ed.cursor.min(ed.anchor), ed.cursor.max(ed.anchor));
        match k.key.as_str() {
            key @ ("left" | "right" | "home" | "end") => {
                ed.cursor = match key {
                    "left" if a != b && !shift => a,
                    "right" if a != b && !shift => b,
                    "left" => ed.cursor.saturating_sub(1),
                    "right" => (ed.cursor + 1).min(len),
                    "home" => 0,
                    _ => len,
                };
                if !shift { ed.anchor = ed.cursor; }
            }
            "backspace" if a == b => if a > 0 { splice(&mut text, ed, a - 1, a, "") },
            "delete" if a == b => if a < len { splice(&mut text, ed, a, a + 1, "") },
            "backspace" | "delete" => splice(&mut text, ed, a, b, ""),
            "a" if ctrl => { ed.anchor = 0; ed.cursor = len; }
            "c" | "x" if ctrl => if a != b {
                cx.write_to_clipboard(ClipboardItem::new_string(text[a..b].iter().collect()));
                if k.key == "x" { splice(&mut text, ed, a, b, ""); }
            },
            "v" if ctrl => if let Some(clip) = cx.read_from_clipboard().and_then(|c| c.text()) {
                splice(&mut text, ed, a, b, &clip.replace(['\n', '\r', '/'], ""));
            },
            _ => if let (false, false, Some(c)) = (ctrl, k.modifiers.alt, k.key_char.as_ref()) {
                splice(&mut text, ed, a, b, c);
            },
        }
        self.input = text.into_iter().collect();
        true
    }

    pub(super) fn name_dialog(&mut self, cx: &mut Context<Self>) -> Option<Div> {
        self.sync();
        let (cursor, anchor) = EDIT.lock().unwrap().as_ref().map(|e| (e.cursor, e.anchor))?;
        let (a, b) = (cursor.min(anchor), cursor.max(anchor));
        let len = self.input.chars().count();
        let caret = || div().w(px(1.)).h(px(20.)).bg(rgb(th().text));
        let mut field = div().w_full().p_2().flex().flex_wrap().items_center().rounded_lg()
            .border_2().border_color(rgb(th().accent)).bg(rgb(th().bg)).cursor_text();
        for (i, c) in self.input.chars().enumerate() {
            if i == cursor { field = field.child(caret()); }
            field = field.child(div().id(("ch", i)).h(px(22.))
                .when(i >= a && i < b, |d| d.bg(rgb(th().accent)))
                .child(if c == ' ' { "\u{a0}".to_string() } else { c.to_string() })
                .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                    place(i, e.modifiers.shift);
                    cx.notify();
                }))
                .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                    if e.pressed_button == Some(MouseButton::Left) { place(i, true); cx.notify(); }
                })));
        }
        if cursor == len { field = field.child(caret()); }
        field = field.child(div().flex_1().min_w(px(24.)).h(px(22.))
            .on_mouse_down(MouseButton::Left, cx.listener(move |_, e: &MouseDownEvent, _, cx| {
                place(len, e.modifiers.shift);
                cx.notify();
            }))
            .on_mouse_move(cx.listener(move |_, e: &MouseMoveEvent, _, cx| {
                if e.pressed_button == Some(MouseButton::Left) { place(len, true); cx.notify(); }
            })));
        let title = if self.mode == Mode::Rename { "Rename" } else { "New folder" };
        Some(overlay().child(div().w(px(420.)).p_4().flex().flex_col().gap_3().rounded_xl()
            .bg(rgb(th().panel))
            .child(div().text_lg().child(title))
            .child(field)
            .child(div().flex().justify_end().gap_2()
                .child(self.button("name-cancel", "Cancel", cx, |t, _| t.close_name()))
                .child(self.button("name-ok", "OK", cx, |t, cx| t.accept_name(cx))
                    .bg(rgb(th().accent)).text_color(rgb(0xffffff))))))
    }
}