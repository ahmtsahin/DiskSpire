//! Read-only duplicate discovery for an existing, complete in-memory scan.
//! The UI shares the tree. Only node IDs and logical sizes cross back to it.
pub(crate) mod files;
pub mod photos;
#[cfg(test)]
mod tests;

use crate::scan::{Id, Tree};
use files::Checked;
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    io::{Read, Seek},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering::Relaxed},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
};

#[derive(Debug, Default)]
pub struct Group {
    pub ids: Vec<Id>,
    /// Logical size of one copy.
    pub bytes: u64,
}

impl Group {
    pub fn redundant_bytes(&self) -> u64 {
        self.bytes.saturating_mul(self.ids.len().saturating_sub(1) as u64)
    }
}

#[derive(Debug, Default)]
pub struct Report {
    pub groups: Vec<Group>,
    pub skipped: usize,
}

#[derive(Default)]
struct Progress {
    cancel: AtomicBool,
    done: AtomicUsize,
    total: AtomicUsize,
}

pub struct Scan {
    progress: Arc<Progress>,
    result: Option<Receiver<Report>>,
    unavailable: usize,
}

impl Scan {
    pub fn start(tree: &Arc<Tree>) -> Self {
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let tree = tree.clone();
        let unavailable = tree.nodes.first().map_or(0, |root| {
            root.files as usize + root.skipped as usize
        });
        let (send, receive) = mpsc::channel();
        // A failed spawn drops the sender and follows the disconnected path in poll.
        let _ = std::thread::Builder::new().name("duplicate-scan".into()).spawn(move || {
            if let Some(report) = find(&tree, &worker) {
                let _ = send.send(report);
            }
        });
        Self { progress, result: Some(receive), unavailable }
    }

    pub fn poll(&mut self) -> Option<Report> {
        let report = match self.result.as_ref()?.try_recv() {
            Ok(report) => report,
            Err(TryRecvError::Empty) => return None,
            Err(TryRecvError::Disconnected) => Report { skipped: self.unavailable, ..Report::default() },
        };
        self.result = None;
        Some(report)
    }

    /// (0, 0) during discovery. Only nonempty files with a size peer need hashing.
    pub fn progress(&self) -> (usize, usize) {
        let done = self.progress.done.load(Relaxed);
        (done, self.progress.total.load(Relaxed).max(done))
    }
}

impl Drop for Scan {
    fn drop(&mut self) {
        // Never join the worker from the event loop, even if a filesystem is slow.
        self.progress.cancel.store(true, Relaxed);
    }
}

/// Sort compact IDs, never paths. Split long sorts into cancellable passes
/// so cancelling a whole-volume search does not retain its tree for minutes.
fn sort_sizes(ids: &mut [Id], tree: &Tree, progress: &Progress) -> Option<()> {
    let bytes = |id| tree.at(id).bytes;
    if ids.len() <= 65536 {
        ids.sort_unstable_by_key(|&id| (bytes(id), id));
        return Some(());
    }
    let mut scratch = vec![0; ids.len()];
    for shift in (0..64).step_by(8) {
        let key = |id| ((bytes(id) >> shift) & 255) as usize;
        let mut offsets = [0usize; 256];
        for &id in ids.iter() {
            if progress.cancel.load(Relaxed) { return None }
            offsets[key(id)] += 1;
        }
        if offsets.contains(&ids.len()) { continue }
        let mut start = 0;
        for count in &mut offsets {
            let n = *count;
            *count = start;
            start += n;
        }
        for &id in ids.iter() {
            if progress.cancel.load(Relaxed) { return None }
            let next = &mut offsets[key(id)];
            scratch[*next] = id;
            *next += 1;
        }
        ids.copy_from_slice(&scratch);
    }
    Some(())
}

const CHUNK: usize = 128 * 1024;
// Bound the active digest table even when millions of files share one size.
const MAX_INDEX: usize = 262_144;

fn fingerprint(file: &mut Checked, tree: &Tree, progress: &Progress, buf: &mut [u8]) -> Option<[u8; 32]> {
    let mut remaining = tree.at(file.id).bytes;
    let mut hash = Sha256::new();
    while remaining > 0 {
        if progress.cancel.load(Relaxed) { return None }
        let n = remaining.min(buf.len() as u64) as usize;
        file.handle.read_exact(&mut buf[..n]).ok()?;
        hash.update(&buf[..n]);
        remaining -= n as u64;
    }
    if file.handle.read(&mut [0]).ok()? != 0 || !file.current(tree) { return None }
    Some(hash.finalize().into())
}

// Always compare real bytes, even after a SHA-256 match. A short read,
// replacement or append invalidates the comparison.
fn equal(a: &mut Checked, b: &mut Checked, tree: &Tree, progress: &Progress, buf: &mut [u8]) -> bool {
    if a.identity == b.identity || a.handle.rewind().is_err() || b.handle.rewind().is_err() {
        return false;
    }
    let (left, right) = buf.split_at_mut(CHUNK);
    let mut remaining = tree.at(a.id).bytes;
    while remaining > 0 {
        let n = remaining.min(CHUNK as u64) as usize;
        if progress.cancel.load(Relaxed) || a.handle.read_exact(&mut left[..n]).is_err()
            || b.handle.read_exact(&mut right[..n]).is_err() || left[..n] != right[..n]
        {
            return false;
        }
        remaining -= n as u64;
    }
    matches!(a.handle.read(&mut [0]), Ok(0)) && matches!(b.handle.read(&mut [0]), Ok(0))
        && a.current(tree) && b.current(tree)
}

#[derive(Clone, Copy)]
enum Seen {
    First(Id),
    Group(usize),
}

#[derive(Default)]
struct Bucket {
    by_hash: HashMap<[u8; 32], Seen>,
    linked: HashSet<files::Identity>,
}

enum Indexed {
    Done,
    Defer(u8),
}

impl Bucket {
    fn add(&mut self, tree: &Tree, id: Id, progress: &Progress, report: &mut Report,
        buf: &mut [u8], limit: usize) -> Option<Indexed> {
        let mut file = Checked::open(tree, id)?;
        if file.linked && self.linked.contains(&file.identity) { return None }
        let key = fingerprint(&mut file, tree, progress, buf)?;
        let seen = self.by_hash.get(&key).copied();
        if seen.is_none() && self.by_hash.len() >= limit { return Some(Indexed::Defer(key[0])) }
        if file.linked {
            if self.linked.len() >= MAX_INDEX { return None }
            self.linked.insert(file.identity);
        }
        let Some(seen) = seen else {
            self.by_hash.insert(key, Seen::First(id));
            return Some(Indexed::Done);
        };
        let (reference, mut other) = loop {
            if progress.cancel.load(Relaxed) { return None }
            let reference = match seen {
                Seen::First(first) => first,
                Seen::Group(index) => report.groups[index].ids[0],
            };
            if let Some(other) = Checked::open(tree, reference) { break (reference, other) }
            // A representative may disappear after hashing. Try another
            // verified copy before starting a new group with this file.
            report.skipped += 1;
            if let Seen::Group(index) = seen {
                let group = &mut report.groups[index];
                group.ids.swap_remove(0);
                if !group.ids.is_empty() { continue }
            }
            self.by_hash.insert(key, Seen::First(id));
            return Some(Indexed::Done);
        };
        if !equal(&mut file, &mut other, tree, progress, buf) { return None }
        match seen {
            Seen::First(_) => {
                self.by_hash.insert(key, Seen::Group(report.groups.len()));
                report.groups.push(Group { ids: vec![reference, id], bytes: tree.at(id).bytes });
            }
            Seen::Group(index) => report.groups[index].ids.push(id),
        }
        Some(Indexed::Done)
    }

    fn process(&mut self, tree: &Tree, chunk: &[Id], progress: &Progress,
        report: &mut Report, buf: &mut [u8], limit: usize) -> Option<()> {
        // Once the table is full, matches still join their current groups.
        // Split new digests by their first byte and retry just those IDs.
        // Each pass consumes at least 'limit' keys before it can defer any.
        let mut pending = Vec::new();
        let mut current;
        let mut part = chunk;
        loop {
            if self.by_hash.capacity().max(self.linked.capacity()) > 8 * part.len().max(64) {
                *self = Self::default();
            }
            self.by_hash.clear();
            self.linked.clear();
            let mut deferred = HashMap::<u8, Vec<Id>>::new();
            for &id in part {
                if progress.cancel.load(Relaxed) { return None }
                match self.add(tree, id, progress, report, buf, limit) {
                    Some(Indexed::Done) => {}
                    Some(Indexed::Defer(key)) => {
                        deferred.entry(key).or_default().push(id);
                        continue;
                    }
                    None => report.skipped += 1,
                }
                progress.done.fetch_add(1, Relaxed);
            }
            pending.extend(deferred.into_values());
            current = match pending.pop() {
                Some(next) => next,
                None => return Some(()),
            };
            part = &current;
        }
    }
}

fn find(tree: &Tree, progress: &Progress) -> Option<Report> {
    let mut report = Report::default();
    if tree.sample || tree.historical || tree.nodes.is_empty() { return Some(report) }
    report.skipped = tree.at(0).skipped as usize + tree.space.aliases as usize;
    let mut ids = Vec::with_capacity((tree.at(0).files as usize).min(tree.nodes.len()));
    for (i, node) in tree.nodes.iter().enumerate().skip(1) {
        if progress.cancel.load(Relaxed) { return None }
        if !node.dir() && node.bytes != 0 { ids.push(i as Id) }
    }
    sort_sizes(&mut ids, tree, progress)?;
    let same_size = |&a: &Id, &b: &Id| tree.at(a).bytes == tree.at(b).bytes;
    let mut total = 0;
    for chunk in ids.chunk_by(same_size) {
        if progress.cancel.load(Relaxed) { return None }
        if chunk.len() > 1 { total += chunk.len() }
    }
    progress.total.store(total, Relaxed);
    let mut buf = vec![0; 2 * CHUNK];
    let mut bucket = Bucket::default();
    for chunk in ids.chunk_by(same_size).filter(|c| c.len() > 1) {
        bucket.process(tree, chunk, progress, &mut report, &mut buf, MAX_INDEX)?;
    }
    drop(bucket);
    drop(ids);
    // A copy may have changed while unrelated sizes were being examined.
    for group in &mut report.groups {
        if progress.cancel.load(Relaxed) { return None }
        let mut linked = HashSet::new();
        group.ids.retain(|&id| {
            if progress.cancel.load(Relaxed) { return false }
            let valid = Checked::open(tree, id).is_some_and(|file| {
                !file.linked || (linked.len() < MAX_INDEX && linked.insert(file.identity))
            });
            if !valid { report.skipped += 1 }
            valid
        });
    }
    report.groups.retain(|group| group.ids.len() >= 2);
    report.groups.sort_unstable_by_key(|g| (std::cmp::Reverse(g.redundant_bytes()), g.ids[0]));
    (!progress.cancel.load(Relaxed)).then_some(report)
}
