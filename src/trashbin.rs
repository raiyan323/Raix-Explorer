use super::*;

impl Files {
    pub(crate) fn trash_dir(&self) -> PathBuf { self.home.join(".local/share/Trash/files") }
    pub(crate) fn in_trash(&self) -> bool { self.dir.starts_with(self.trash_dir()) }

    pub(crate) fn restore(&mut self, list: Vec<PathBuf>, cx: &mut Context<Self>) {
        let info = self.home.join(".local/share/Trash/info");
        self.job(cx, move || {
            let wanted: Vec<_> = list.iter().filter_map(|p| {
                let mut name = p.file_name()?.to_os_string();
                name.push(".trashinfo");
                Some(info.join(name).into_os_string())
            }).collect();
            let mut items = trash::os_limited::list().map_err(|e| e.to_string())?;
            items.retain(|i| wanted.contains(&i.id));
            if items.is_empty() {
                return Err("Only items at the top of Trash can be restored".into());
            }
            trash::os_limited::restore_all(items).map_err(|e| e.to_string())
        });
    }
}

/// Deletes for good. One failure does not stop the rest.
pub(crate) fn destroy(list: Vec<PathBuf>) -> Result<(), String> {
    let mut errors = Vec::new();
    for p in list {
        let done = p.symlink_metadata().and_then(|m| {
            if m.is_dir() { std::fs::remove_dir_all(&p) } else { std::fs::remove_file(&p) }
        });
        if let Err(e) = done {
            errors.push(format!("{}: {e}", p.display()));
        } else if let (Some(dir), Some(name)) = (p.parent(), p.file_name()) {
            if dir.ends_with("Trash/files") {
                let mut info = name.to_os_string();
                info.push(".trashinfo");
                let _ = std::fs::remove_file(dir.with_file_name("info").join(info));
            }
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors.join("; ")) }
}