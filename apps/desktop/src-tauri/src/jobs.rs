//! Bounded worker pool, cancel tokens and output-path reservation.

use refract_core::CancelToken;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

#[derive(Default)]
struct Inner {
    queue: VecDeque<Box<dyn FnOnce() + Send>>,
    workers: usize,
}

#[derive(Default)]
pub struct Pool {
    inner: Mutex<Inner>,
    tokens: Mutex<HashMap<String, CancelToken>>,
    reserved: Mutex<HashSet<PathBuf>>,
}

impl Pool {
    pub fn token(&self, id: &str) -> CancelToken {
        let t = CancelToken::new();
        self.tokens.lock().unwrap().insert(id.to_string(), t.clone());
        t
    }
    /// Token registered at enqueue time (or a fresh one).
    pub fn get(&self, id: &str) -> CancelToken {
        self.tokens.lock().unwrap().get(id).cloned().unwrap_or_else(|| self.token(id))
    }
    pub fn forget(&self, id: &str) {
        self.tokens.lock().unwrap().remove(id);
    }
    pub fn cancel(&self, id: &str) {
        if let Some(t) = self.tokens.lock().unwrap().get(id) {
            t.cancel();
        }
    }
    pub fn cancel_all(&self) {
        for t in self.tokens.lock().unwrap().values() {
            t.cancel();
        }
    }

    /// Queue a task; at most `limit` run concurrently across all calls.
    pub fn submit(self: &std::sync::Arc<Self>, limit: usize, task: Box<dyn FnOnce() + Send>) {
        let mut g = self.inner.lock().unwrap();
        g.queue.push_back(task);
        if g.workers < limit.max(1) && g.workers < g.queue.len() {
            g.workers += 1;
            let me = self.clone();
            std::thread::spawn(move || me.worker());
        }
    }

    fn worker(&self) {
        loop {
            let task = {
                let mut g = self.inner.lock().unwrap();
                match g.queue.pop_front() {
                    Some(t) => t,
                    None => {
                        g.workers -= 1;
                        return;
                    }
                }
            };
            // A panicking backend must not kill the worker.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
        }
    }

    /// Pick an output path nobody else (running jobs or disk) is using.
    pub fn reserve(&self, base: &Path, overwrite: bool) -> PathBuf {
        let mut r = self.reserved.lock().unwrap();
        let mut i = 0;
        loop {
            let cand = if i == 0 { base.to_path_buf() } else { suffixed(base, i) };
            let taken = r.contains(&cand) || (!overwrite && cand.exists());
            if !taken {
                r.insert(cand.clone());
                return cand;
            }
            i += 1;
        }
    }
    pub fn release(&self, p: &Path) {
        self.reserved.lock().unwrap().remove(p);
    }
}

fn suffixed(path: &Path, i: usize) -> PathBuf {
    let name = path.file_name().and_then(|s| s.to_str()).unwrap_or("output");
    let lower = name.to_ascii_lowercase();
    let ext = refract_core::format::from_path(path).and_then(|f| {
        f.extensions.iter().filter(|e| lower.ends_with(&format!(".{e}"))).max_by_key(|e| e.len()).copied()
    });
    let (stem, ext) = match ext {
        Some(e) => (&name[..name.len() - e.len() - 1], Some(&name[name.len() - e.len()..])),
        None => match name.rsplit_once('.') {
            Some((s, e)) => (s, Some(e)),
            None => (name, None),
        },
    };
    path.with_file_name(match ext {
        Some(e) => format!("{stem} ({i}).{e}"),
        None => format!("{stem} ({i})"),
    })
}
