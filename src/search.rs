use ignore::{WalkBuilder, WalkState};
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use rayon::prelude::*;
use std::cmp::Reverse;
use std::ffi::OsStr;
use std::io::{self, Write};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;

const SKIP_NAMES: &[&str] = &["target", "node_modules", ".git"];

pub struct Entry {
    pub path: PathBuf,
    pub is_dir: bool,
}

pub fn scan(roots: &[PathBuf], hidden: bool) -> Vec<Entry> {
    let (tx, rx) = mpsc::channel();
    for root in roots {
        WalkBuilder::new(root)
            .standard_filters(false)
            .hidden(!hidden)
            .same_file_system(true)
            .threads(4)
            .filter_entry(|e| {
                !(e.file_type().is_some_and(|t| t.is_dir())
                    && SKIP_NAMES.iter().any(|n| e.file_name() == *n))
            })
            .build_parallel()
            .run(|| {
                let tx = tx.clone();
                Box::new(move |result| {
                    if let Ok(e) = result {
                        if e.depth() > 0 {
                            let is_dir = e.file_type().is_some_and(|t| t.is_dir());
                            let _ = tx.send(Entry { path: e.into_path(), is_dir });
                        }
                    }
                    WalkState::Continue
                })
            });
    }
    drop(tx);
    rx.into_iter().collect()
}

pub fn save(file: &Path, entries: &[Entry]) -> io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = file.with_extension("tmp");
    let mut out = io::BufWriter::new(std::fs::File::create(&tmp)?);
    for e in entries {
        out.write_all(if e.is_dir { b"d" } else { b"f" })?;
        out.write_all(e.path.as_os_str().as_bytes())?;
        out.write_all(&[0])?;
    }
    out.flush()?;
    std::fs::rename(tmp, file)
}

pub fn load(file: &Path) -> io::Result<Vec<Entry>> {
    Ok(std::fs::read(file)?
        .split(|&b| b == 0)
        .filter(|r| r.len() > 1)
        .map(|r| Entry {
            is_dir: r[0] == b'd',
            path: PathBuf::from(OsStr::from_bytes(&r[1..])),
        })
        .collect())
}

/// Best matches first: exact name, prefix, fuzzy name, then full path.
pub fn search(entries: &[Entry], query: &str, limit: usize, cancel: &AtomicBool)
    -> Vec<(PathBuf, bool)> {
    let query = query.trim();
    if query.is_empty() {
        return Vec::new();
    }
    let pattern = Pattern::parse(query, CaseMatching::Smart, Normalization::Smart);
    let lower = query.to_lowercase();
    let mut hits: Vec<(u8, Reverse<u32>, usize, &Entry)> = entries
        .par_iter()
        .map_init(
            || (Matcher::new(Config::DEFAULT.match_paths()), Vec::new()),
            |(matcher, buf), entry| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let len = entry.path.as_os_str().len();
                let name = entry.path.file_name()?.to_string_lossy();
                if let Some(score) = pattern.score(Utf32Str::new(&name, buf), matcher) {
                    let n = name.to_lowercase();
                    let tier = if n == lower { 0 } else if n.starts_with(&lower) { 1 } else { 2 };
                    return Some((tier, Reverse(score), len, entry));
                }
                let full = entry.path.to_string_lossy();
                let score = pattern.score(Utf32Str::new(&full, buf), matcher)?;
                Some((3, Reverse(score), len, entry))
            },
        )
        .flatten()
        .collect();
    hits.par_sort_unstable_by_key(|h| (h.0, h.1, h.2));
    hits.iter().take(limit).map(|h| (h.3.path.clone(), h.3.is_dir)).collect()
}