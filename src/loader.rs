//! Background decoding: a small worker pool fed by a priority queue, plus a
//! byte-budgeted LRU cache of decoded frames.
//!
//! The viewer calls [`Loader::request`] with the set of entries it wants
//! (current first, then prefetch neighbours). Anything queued that is no
//! longer wanted is dropped; results are delivered through a callback that
//! the viewer forwards onto the Qt thread.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use crate::decode;
use crate::frame::Frame;
use crate::source::Source;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub source: u64,
    pub index: usize,
    pub full: bool,
}

pub type Delivery = Box<dyn Fn(Key, Result<Arc<Frame>, String>, f64) + Send + Sync>;

struct Cache {
    map: HashMap<Key, (Arc<Frame>, u64)>,
    bytes: usize,
    budget: usize,
    tick: u64,
}

impl Cache {
    fn get(&mut self, k: &Key) -> Option<Arc<Frame>> {
        self.tick += 1;
        let t = self.tick;
        self.map.get_mut(k).map(|e| {
            e.1 = t;
            e.0.clone()
        })
    }

    fn insert(&mut self, k: Key, f: Arc<Frame>, protect: &HashSet<Key>) {
        self.tick += 1;
        self.bytes += f.byte_size();
        if let Some(old) = self.map.insert(k, (f, self.tick)) {
            self.bytes -= old.0.byte_size();
        }
        // A full-resolution frame supersedes the preview of the same entry.
        if k.full {
            if let Some(old) = self.map.remove(&Key { full: false, ..k }) {
                self.bytes -= old.0.byte_size();
            }
        }
        while self.bytes > self.budget {
            let victim = self
                .map
                .iter()
                .filter(|(key, _)| **key != k && !protect.contains(key))
                .min_by_key(|(_, v)| v.1)
                .map(|(key, _)| *key);
            let Some(v) = victim else { break };
            if let Some(old) = self.map.remove(&v) {
                self.bytes -= old.0.byte_size();
            }
        }
    }

    fn clear(&mut self) {
        self.map.clear();
        self.bytes = 0;
    }
}

struct Job {
    key: Key,
    /// Lower is more urgent.
    priority: u32,
}

struct State {
    source: Option<(u64, Arc<dyn Source>)>,
    queue: Vec<Job>,
    inflight: HashSet<Key>,
    /// Keys that the viewer currently cares about; never evicted.
    wanted: HashSet<Key>,
    target: (u32, u32),
    cache: Cache,
    shutdown: bool,
}

struct Shared {
    state: Mutex<State>,
    cv: Condvar,
    deliver: Delivery,
}

pub struct Loader {
    shared: Arc<Shared>,
}

impl Loader {
    pub fn new(threads: usize, budget_bytes: usize, target: (u32, u32), deliver: Delivery) -> Self {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                source: None,
                queue: Vec::new(),
                inflight: HashSet::new(),
                wanted: HashSet::new(),
                target,
                cache: Cache { map: HashMap::new(), bytes: 0, budget: budget_bytes, tick: 0 },
                shutdown: false,
            }),
            cv: Condvar::new(),
            deliver,
        });
        for n in 0..threads.max(1) {
            let s = shared.clone();
            std::thread::Builder::new().name(format!("decode-{n}")).spawn(move || worker(s)).expect("spawn worker");
        }
        Self { shared }
    }

    pub fn set_source(&self, id: u64, src: Arc<dyn Source>) {
        let mut st = self.shared.state.lock().unwrap();
        st.source = Some((id, src));
        st.queue.clear();
        st.wanted.clear();
        st.cache.clear();
    }

    pub fn target(&self) -> (u32, u32) {
        self.shared.state.lock().unwrap().target
    }

    /// Change the preview size. Cached previews too small for the new target
    /// are dropped (callers should re-`request` afterwards).
    pub fn set_target(&self, target: (u32, u32)) {
        let mut st = self.shared.state.lock().unwrap();
        if st.target == target {
            return;
        }
        st.target = target;
        let stale: Vec<Key> =
            st.cache.map.iter().filter(|(k, (f, _))| !k.full && !f.covers(target)).map(|(k, _)| *k).collect();
        for k in stale {
            if let Some(old) = st.cache.map.remove(&k) {
                st.cache.bytes -= old.0.byte_size();
            }
        }
    }

    pub fn set_budget(&self, bytes: usize) {
        self.shared.state.lock().unwrap().cache.budget = bytes;
    }

    /// Insert an already-decoded frame (e.g. the startup frame).
    pub fn insert(&self, key: Key, f: Arc<Frame>) {
        let mut st = self.shared.state.lock().unwrap();
        let protect = st.wanted.clone();
        st.cache.insert(key, f, &protect);
    }

    /// Best cached frame for an entry: full resolution if present, else preview.
    pub fn best_cached(&self, source: u64, index: usize) -> Option<Arc<Frame>> {
        let mut st = self.shared.state.lock().unwrap();
        st.cache.get(&Key { source, index, full: true }).or_else(|| st.cache.get(&Key { source, index, full: false }))
    }

    /// Replace the wanted set. `keys` must be ordered by urgency.
    pub fn request(&self, keys: &[Key]) {
        let mut st = self.shared.state.lock().unwrap();
        st.wanted = keys.iter().copied().collect();
        st.queue.clear();
        for (prio, k) in keys.iter().enumerate() {
            let have_full = st.cache.map.contains_key(&Key { full: true, ..*k });
            if st.cache.map.contains_key(k) || have_full || st.inflight.contains(k) {
                continue;
            }
            st.queue.push(Job { key: *k, priority: prio as u32 });
        }
        drop(st);
        self.shared.cv.notify_all();
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.state.lock().unwrap().shutdown = true;
        self.shared.cv.notify_all();
    }
}

fn worker(s: Arc<Shared>) {
    loop {
        let (job, src, target) = {
            let mut st = s.state.lock().unwrap();
            loop {
                if st.shutdown {
                    return;
                }
                if !st.queue.is_empty() {
                    break;
                }
                st = s.cv.wait(st).unwrap();
            }
            let best = st.queue.iter().enumerate().min_by_key(|(_, j)| j.priority).map(|(i, _)| i).unwrap();
            let job = st.queue.swap_remove(best);
            let Some((sid, src)) = st.source.clone() else { continue };
            if sid != job.key.source {
                continue;
            }
            st.inflight.insert(job.key);
            (job, src, st.target)
        };

        let t0 = Instant::now();
        let k = job.key;
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let data = src.read(k.index).map_err(|e| e.to_string())?;
            let name = src.name(k.index);
            decode::decode(&data, &name, if k.full { None } else { Some(target) })
        }))
        .unwrap_or_else(|_| Err("decoder panicked".into()))
        .map(Arc::new);
        let ms = t0.elapsed().as_secs_f64() * 1000.0;

        {
            let mut st = s.state.lock().unwrap();
            st.inflight.remove(&k);
            let current = st.source.as_ref().is_some_and(|(id, _)| *id == k.source);
            // Decoded for a since-enlarged target: deliver it, but don't keep it.
            let stale = !k.full && st.target != target && res.as_ref().is_ok_and(|f| !f.covers(st.target));
            if let (true, false, Ok(f)) = (current, stale, &res) {
                let protect = st.wanted.clone();
                // A "preview" of a small image is already full resolution.
                let store = Key { full: k.full || f.is_full_res(), ..k };
                st.cache.insert(store, f.clone(), &protect);
            }
        }
        (s.deliver)(k, res, ms);
    }
}
