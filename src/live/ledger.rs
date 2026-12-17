//! Identity and changes belong to directory entries, not to the 169 render slots.
//! Only the latest index spans the whole folder. History stores sparse changes.
use super::{Node, Parcel, Tree};
use std::{
    collections::{HashMap, HashSet},
    ffi::OsString,
    sync::Arc,
};

const MAX_CHANGES: usize = 4096;

#[derive(Clone)]
pub(super) struct Change {
    pub id: u64,
    pub name: Arc<OsString>,
    pub before: Option<u64>,
    pub after: Option<u64>,
}

#[derive(Default, Clone)]
pub(super) struct Changes {
    pub entries: Vec<Change>,
    pub incomplete: bool,
}

impl Changes {
    fn add(&mut self, old: Option<&Parcel>, new: Option<&Parcel>) {
        if self.incomplete { return }
        if self.entries.len() >= MAX_CHANGES {
            // An incomplete ranking could assign a large folder's entire size
            // to a single update. Keep exact folder totals instead.
            self.entries.clear();
            self.incomplete = true;
            return
        }
        let p = new.or(old).unwrap();
        self.entries.push(Change {
            id: p.generation, name: p.name.clone(),
            before: old.map(|p| p.bytes), after: new.map(|p| p.bytes),
        });
    }

    /// Coalesce the two edges of an old sample being removed by downsampling.
    pub fn followed_by(&self, next: &Self) -> Self {
        if self.incomplete || next.incomplete {
            return Self { entries: vec![], incomplete: true }
        }
        let mut map = HashMap::new();
        for change in self.entries.iter().chain(&next.entries) {
            let item = map.entry(change.id).or_insert_with(|| change.clone());
            item.after = change.after;
            item.name = change.name.clone();
        }
        if map.len() > MAX_CHANGES {
            Self { entries: vec![], incomplete: true }
        } else {
            Self { entries: map.into_values().collect(), incomplete: false }
        }
    }
}

struct Entry {
    token: u64,
    parcel: Parcel,
}

#[derive(Default)]
pub(super) struct Index {
    by_name: HashMap<Arc<OsString>, Entry>,
    // A move out and back (or a brief unreadable sample) is not a new
    // installation. Keep identity and baseline only, never departed paths.
    absent: HashMap<u64, (u64, u64)>,
    next_id: u64,
}

impl Index {
    pub fn get(&self, name: &OsString) -> &Parcel { &self.by_name[name].parcel }

    // Only fall back to conventional download suffixes on filesystems without
    // usable IDs. Do not equate unrelated files just because their sizes match.
    fn completed_download(&self, n: &Node, current: &HashSet<&OsString>) -> Option<Arc<OsString>> {
        if n.dir() { return None }
        let mut matched = None;
        for suffix in [".crdownload", ".part", ".partial", ".download"] {
            let mut temporary = n.name.clone();
            temporary.push(suffix);
            if let Some((name, old)) = self.by_name.get_key_value(&temporary) {
                if !old.parcel.dir && !current.contains(&temporary) &&
                    (old.token == 0 || n.sig == 0) {
                    if matched.is_some() { return None }
                    matched = Some(name.clone());
                }
            }
        }
        matched
    }

    pub fn update(&mut self, tree: &Tree, initial: bool) -> (Changes, HashMap<u64,u64>) {
        let root = tree.at(0);
        let mut changes = Changes::default();
        let mut deltas = HashMap::new();
        let mut next = HashMap::with_capacity(root.children().len());
        let current: HashSet<_> = root.children().map(|id| &tree.at(id).name).collect();
        let mut tokens = HashMap::new();
        for (old_name, entry) in &self.by_name {
            if entry.token != 0 { tokens.insert(entry.token, old_name.clone()); }
        }
        // Reserve both sides of renames before assigning by path, including
        // a move whose old name is immediately reused by another file.
        let mut renamed = HashMap::new();
        for id in root.children() {
            let n = tree.at(id);
            if let Some(old) = tokens.get(&n.sig) {
                if old.as_ref() != &n.name {
                    if let Some(entry) = self.by_name.remove(old) {
                        renamed.insert(id, entry);
                    }
                }
            }
        }
        for id in root.children() {
            let n = tree.at(id);
            let previous = renamed.remove(&id)
                .or_else(|| self.by_name.remove(&n.name))
                .or_else(|| {
                    if initial || self.by_name.is_empty() {return None}
                    let name = self.completed_download(n, &current)?;
                    self.by_name.remove(&name)
                });
            let old = previous.as_ref().map(|e| &e.parcel);
            let returning = self.absent.remove(&n.sig);
            let (generation, baseline) = match old.map(|p|(p.generation,p.baseline)).or(returning) {
                Some(known) => known,
                None => {
                    self.next_id += 1;
                    (self.next_id, if initial { n.bytes } else { 0 })
                }
            };
            let name = old.filter(|p| *p.name == n.name).map(|p| p.name.clone())
                .unwrap_or_else(|| Arc::new(n.name.clone()));
            let parcel = Parcel {
                name: name.clone(), bytes: n.bytes, dir: n.dir(), cache: n.cache,
                baseline, generation,
            };
            if !initial && old.is_none_or(|p| p.bytes != n.bytes || p.name != name || p.dir != n.dir()) {
                changes.add(old, Some(&parcel));
                if old.is_none_or(|p| p.bytes != n.bytes) {
                    deltas.insert(generation, n.bytes.abs_diff(old.map_or(0, |p| p.bytes)));
                }
            }
            next.insert(name, Entry {token:n.sig, parcel});
        }
        for old in self.by_name.values() {
            changes.add(Some(&old.parcel), None);
            if old.token != 0 && self.absent.len() < 65_536 {
                self.absent.insert(old.token,(old.parcel.generation,old.parcel.baseline));
            }
        }
        self.by_name = next;
        (changes, deltas)
    }
}
