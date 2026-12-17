//! Search a completed scan in memory. The UI shares the tree with one worker
//! and only receives a bounded list of node IDs, never a copy of the tree.
use crate::scan::{self, Id, Node, Tree, DAY};
use std::{
    cmp::Reverse,
    collections::BinaryHeap,
    path::Path,
    sync::{atomic::{AtomicU64, Ordering::Relaxed}, mpsc, Arc},
};

pub const LIMIT: usize = 1_000;
const FACETS: usize = 6;
const TEXT_LIMIT: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Filter {
    Size(u64),
    Age(u64),
    Access,
    Extension(usize),
    Reset,
}

#[derive(Default)]
pub struct Results {
    pub ids: Vec<Id>,
    pub count: usize,
    pub bytes: u64,
    /// Extensions of the largest files in the current scope, before the
    /// extension chip. This keeps the alternatives visible when one is active.
    pub facets: Vec<String>,
}

pub struct Search {
    pub text: String,
    pub min_bytes: u64,
    pub days: u64,
    pub by_access: bool,
    /// Effective filters include typed terms as well as the age chip.
    pub uses_access: bool,
    uses_modified: bool,
    pub extension: String,
    pub result: Results,
    pub pending: bool,
    revision: Arc<AtomicU64>,
    send: mpsc::Sender<(u64, Query)>,
    receive: mpsc::Receiver<(u64, Results)>,
}

impl Search {
    pub fn new(tree: Arc<Tree>) -> Self {
        let revision = Arc::new(AtomicU64::new(0));
        let current = revision.clone();
        let (send, requests) = mpsc::channel();
        let (publish, receive) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok((id, query)) = requests.recv() {
                let stale = || current.load(Relaxed) != id;
                if stale() { continue }
                if let Some(result) = find(&tree, &query, scan::now(), stale) {
                    if publish.send((id, result)).is_err() { break }
                }
            }
        });
        let mut search = Self {
            text: String::new(), min_bytes: 0, days: 0, by_access: true, extension: String::new(),
            uses_access: false, uses_modified: false,
            result: Results::default(), pending: false, revision, send, receive,
        };
        search.submit();
        search
    }

    fn submit(&mut self) {
        let id = self.revision.fetch_add(1, Relaxed) + 1;
        let query = Query::parse(&self.text, self.min_bytes, self.days, self.by_access, &self.extension);
        self.uses_access = query.access_days > 0;
        self.uses_modified = query.modified_days > 0;
        self.result = Results::default();
        self.pending = self.send.send((id, query)).is_ok();
    }

    pub fn push(&mut self, text: &str) {
        let len = self.text.len();
        let room = TEXT_LIMIT.saturating_sub(self.text.chars().count());
        self.text.extend(text.chars().filter(|c| !c.is_control()).take(room));
        if self.text.len() != len { self.submit(); }
    }

    pub fn backspace(&mut self) {
        if self.text.pop().is_some() { self.submit(); }
    }

    /// Show the timestamp being filtered, or the user's selected column when
    /// there is no age restriction. Zero means unavailable.
    pub fn showing_access(&self)->bool { self.uses_access || (!self.uses_modified && self.by_access) }
    pub fn active_time(&self, n: &Node) -> u64 {
        if self.showing_access() {
            u64::from(n.accessed)
        } else {
            n.modified
        }
    }

    pub fn toggle(&mut self, filter: Filter) {
        match filter {
            Filter::Size(n) => self.min_bytes = if self.min_bytes == n { 0 } else { n },
            Filter::Age(n) => self.days = if self.days == n { 0 } else { n },
            Filter::Access => {
                self.by_access = !self.by_access;
                if self.days == 0 { return }
            }
            Filter::Extension(i) => {
                let Some(ext) = self.result.facets.get(i) else { return };
                if self.extension == *ext { self.extension.clear(); }
                else { self.extension.clone_from(ext); }
            }
            Filter::Reset => {
                self.text.clear();
                self.extension.clear();
                self.min_bytes = 0;
                self.days = 0;
                self.by_access = true;
            }
        }
        self.submit();
    }

    pub fn poll(&mut self) -> bool {
        while self.pending {
            match self.receive.try_recv() {
                Ok((id, result)) if self.revision.load(Relaxed) == id => {
                    self.pending = false;
                    self.result = result;
                    return true;
                }
                Ok(_) => continue,
                Err(mpsc::TryRecvError::Disconnected) => self.pending = false,
                Err(mpsc::TryRecvError::Empty) => break,
            }
        }
        false
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        // Stop an in-progress pass without waiting on the UI thread.
        self.revision.fetch_add(1, Relaxed);
    }
}

// Keep the original file spelling for display. In particular, both typed i
// and Turkish capital İ should match an İstanbul filename on every platform.
fn fold(text: &str) -> String {
    if text.is_ascii() { return text.to_ascii_lowercase() }
    let mut result = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'İ' | 'ı' => result.push('i'),
            '\u{307}' if result.ends_with('i') => {}
            'ß' | 'ẞ' => result.push_str("ss"),
            'ς' => result.push('σ'),
            _ => result.extend(c.to_lowercase()),
        }
    }
    result
}

/// Decimal sizes match the units used by scan::size. Binary suffixes are explicit.
fn size_value(raw: &str) -> Option<u64> {
    let split = raw.find(|c: char| !c.is_ascii_digit() && c != '.' && c != ',').unwrap_or(raw.len());
    let (number, unit) = raw.split_at(split);
    let scale: u64 = match unit {
        "" | "b" => 1,
        "kb" => 1_000, "mb" => 1_000_000, "gb" => 1_000_000_000, "tb" => 1_000_000_000_000,
        "kib" => 1 << 10, "mib" => 1 << 20, "gib" => 1 << 30, "tib" => 1 << 40,
        _ => return None,
    };
    if let Some((whole, fraction)) = number.split_once(['.', ',']) {
        let whole = whole.parse::<u64>().ok()?.checked_mul(scale)?;
        let denominator = 10u128.checked_pow(fraction.len() as u32)?;
        let part = fraction.parse::<u128>().ok()?.checked_mul(scale as u128)? / denominator;
        whole.checked_add(u64::try_from(part).ok()?)
    } else {
        number.parse::<u64>().ok()?.checked_mul(scale)
    }
}

fn age_value(raw: &str) -> Option<u64> {
    let (number, factor) = match raw.as_bytes().last()? {
        b'd' => (&raw[..raw.len()-1], 1),
        b'm' => (&raw[..raw.len()-1], 30),
        b'y' => (&raw[..raw.len()-1], 365),
        _ => (raw, 1),
    };
    number.parse::<u64>().ok()?.checked_mul(factor)
}

struct Query {
    words: Vec<String>,
    extensions: Vec<String>,
    min_bytes: Option<u64>,
    modified_days: u64,
    access_days: u64,
    chip: String,
}

impl Query {
    fn parse(text: &str, bytes: u64, days: u64, by_access: bool, chip: &str) -> Self {
        let mut q = Self {
            words: Vec::new(), extensions: Vec::new(),
            min_bytes: (bytes != 0).then_some(bytes), chip: chip.to_owned(),
            modified_days: if by_access { 0 } else { days },
            access_days: if by_access { days } else { 0 },
        };
        for token in fold(text).split_whitespace() {
            let size = token.strip_prefix("size:").map(|s| s.trim_start_matches('>'))
                .or_else(|| token.strip_prefix('>'));
            if let Some(n) = size.and_then(size_value) {
                q.min_bytes = Some(q.min_bytes.unwrap_or(0).max(n));
                continue;
            }
            let age = token.strip_prefix("age:").or_else(|| token.strip_prefix("older:"))
                .or_else(|| token.strip_suffix("d+"));
            if let Some(n) = age.and_then(age_value) {
                q.modified_days = q.modified_days.max(n);
                continue;
            }
            let unused = token.strip_prefix("unused:").or_else(|| token.strip_prefix("access:"));
            if let Some(n) = unused.and_then(age_value) {
                q.access_days = q.access_days.max(n);
                continue;
            }
            if let Some(list) = token.strip_prefix("ext:").or_else(|| token.strip_prefix("*."))
                .or_else(|| token.strip_prefix('.')) {
                if !list.is_empty() && list.split(',').all(|ext| !ext.is_empty() && !ext.contains('.')) {
                    q.extensions.extend(list.split(',').map(str::to_owned));
                    continue;
                }
            }
            q.words.push(token.to_owned());
        }
        // A recent write is evidence of use even on volumes that defer or
        // disable access-time updates. Never infer inactivity from mtime alone.
        q.modified_days = q.modified_days.max(q.access_days);
        q
    }

    fn matches(&self, n: &Node, now: u64) -> bool {
        if n.dir() || self.min_bytes.is_some_and(|min| n.bytes <= min) { return false }
        let too_recent = |time: u64, days: u64| days > 0 && (time == 0 || now.saturating_sub(time) / DAY < days);
        if too_recent(n.modified, self.modified_days) || too_recent(n.accessed.into(), self.access_days) {
            return false;
        }
        if !self.words.is_empty() {
            let name = fold(&n.name.to_string_lossy());
            if !self.words.iter().all(|word| name.contains(word)) { return false }
        }
        true
    }
}

fn find(tree: &Tree, q: &Query, now: u64, stale: impl Fn() -> bool) -> Option<Results> {
    let mut result = Results::default();
    let mut largest = BinaryHeap::with_capacity(LIMIT);
    let mut facets: Vec<(u64, String)> = Vec::with_capacity(FACETS);
    for (index, n) in tree.nodes.iter().enumerate().skip(1) {
        if index % 512 == 0 && stale() { return None }
        if !q.matches(n, now) { continue }
        let candidate = facets.len() < FACETS || n.bytes > facets.last()?.0;
        if candidate || !q.extensions.is_empty() || !q.chip.is_empty() {
            let ext = Path::new(&n.name).extension().and_then(|s| s.to_str())
                .or_else(|| n.name.to_str()?.strip_prefix('.')).map(fold).unwrap_or_default();
            if !q.extensions.is_empty() && !q.extensions.contains(&ext) { continue }
            if candidate && !ext.is_empty() && ext.chars().count() <= 16 && !ext.chars().any(char::is_control) {
                if let Some(item) = facets.iter_mut().find(|(_, label)| label == &ext) {
                    if item.0 < n.bytes {
                        item.0 = n.bytes;
                        facets.sort_unstable_by(|a,b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                    }
                } else {
                    if facets.len() == FACETS { facets.pop(); }
                    facets.push((n.bytes, ext.clone()));
                    facets.sort_unstable_by(|a,b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
                }
            }
            if !q.chip.is_empty() && q.chip != ext { continue }
        }
        result.count += 1;
        result.bytes = result.bytes.saturating_add(n.bytes);
        // The smallest retained match stays at the heap root. Earlier IDs
        // break ties consistently when many files have identical lengths.
        let entry = Reverse((n.bytes, Reverse(index as Id)));
        if largest.len() < LIMIT { largest.push(entry); }
        else if let Some(mut worst) = largest.peek_mut() {
            if entry < *worst { *worst = entry; }
        }
    }
    result.ids = largest.into_sorted_vec().into_iter().map(|Reverse((_, Reverse(id)))| id).collect();
    result.facets = facets.into_iter().map(|(_, label)| label).collect();
    if !q.chip.is_empty() && !result.facets.contains(&q.chip) {
        result.facets.truncate(FACETS - 1);
        result.facets.push(q.chip.clone());
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    const NOW: u64 = 20_000 * DAY;

    fn file(name: &str, bytes: u64, days: u64) -> Node {
        Node {
            name: name.into(), parent: 0, start: 0, end: 0, bytes, files: 1,
            modified: NOW - days * DAY, accessed: (NOW - days * DAY) as u32,
            sig: 0, skipped: 0, attr: 0, cache: 0, guarded: false,
        }
    }

    fn fixture() -> Tree {
        let mut nodes = vec![
            file("root", 10_000_000_000, 190),
            file("Archive.zip", 4_000_000_000, 190),
            file("İSTANBUL 测试 🚀.ZIP", 2_000_000_000, 180),
            file("Boundary.zip", 1_000_000_000, 181),
            file("Yesterday.zip", 3_000_000_000, 179),
            file("Unknown.zip", 4_000_000_000, 400),
            file("Straße.PDF", 1_000_000_001, 365),
            file(".gitignore", 0, 0),
        ];
        nodes[0].attr = 16;
        nodes[1].attr = 16;
        nodes[2].parent = 1;
        nodes[5].modified = 0;
        Tree { nodes, ..Tree::default() }
    }

    fn run(tree: &Tree, text: &str) -> Results {
        find(tree, &Query::parse(text, 0, 0, true, ""), NOW, || false).unwrap()
    }

    #[test]
    fn sizes_are_strict_and_age_is_inclusive_based_on_file_modification() {
        let tree = fixture();
        let result = run(&tree, ">1GB age:6m");
        assert_eq!(result.ids, [2, 6]);
        assert_eq!(result.count, 2);
        assert_eq!(result.bytes, 3_000_000_001);
        assert_eq!(result.facets, ["zip", "pdf"]);
        assert_eq!(run(&tree, "size:1,5GB age:180d").ids, [2]);
        assert_eq!(run(&tree, "size:>1GiB 180d+").ids, [2]);
        assert_eq!(run(&tree, "age:1y").ids, [6]);
        assert_eq!(run(&tree, "").ids, [5, 4, 2, 6, 3, 7]);
        assert_eq!(size_value("18446744073709551615gb"), None);
        assert_eq!(age_value("18446744073709551615m"), None);
    }

    #[test]
    fn unused_requires_known_old_access_and_no_recent_writes() {
        let mut tree = fixture();
        tree.nodes[4].accessed = (NOW - 365 * DAY) as u32; // recent write
        tree.nodes[6].accessed = (NOW - 180 * DAY + 1) as u32; // one second too recent
        for query in [">1GB unused:6m", "access:180d >1GB"] {
            assert_eq!(run(&tree, query).ids, [2]);
        }
        assert_eq!(run(&tree, "age:1y access:30d").ids, [6]);
        tree.nodes[2].accessed = 0;
        tree.nodes[6].accessed = NOW as u32;
        assert!(run(&tree, ">1GB unused:6m").ids.is_empty());
        assert_eq!(run(&tree, ">1GB age:6m").ids, [2, 6]);
    }

    #[test]
    fn access_chip_is_the_default_and_can_switch_to_modified() {
        let now = scan::now();
        let mut tree = fixture();
        tree.nodes.truncate(3);
        tree.nodes[2].modified = now - 190 * DAY;
        tree.nodes[2].accessed = (now - DAY) as u32;
        let tree = Arc::new(tree);
        let mut search = Search::new(tree.clone());
        assert!(search.by_access);
        assert!(!search.uses_access);
        assert_eq!(search.active_time(tree.at(2)), now - DAY);
        search.toggle(Filter::Size(1_000_000_000));
        search.toggle(Filter::Age(180));
        assert!(search.uses_access);
        wait(&mut search);
        assert_eq!(search.result.count, 0);
        search.toggle(Filter::Access);
        wait(&mut search);
        assert!(!search.by_access);
        assert!(!search.uses_access);
        assert_eq!(search.active_time(tree.at(2)), now - 190 * DAY);
        assert_eq!(search.result.ids, [2]);
        search.toggle(Filter::Reset);
        assert!(search.by_access);
        assert_eq!(search.days, 0);
        search.push("age:180d");
        assert!(!search.uses_access);
        assert_eq!(search.active_time(tree.at(2)), now - 190 * DAY);
        search.push(" unused:6m");
        assert!(search.uses_access);
        assert_eq!(search.active_time(tree.at(2)), now - DAY);
    }

    #[test]
    fn names_and_extensions_preserve_unicode_and_include_nested_files() {
        let tree = fixture();
        for text in ["istanbul 测试", "🚀 .zip", "İstanbul ext:ZIP", "i\u{307}stanbul *.zip"] {
            assert_eq!(run(&tree, text).ids, [2]);
        }
        assert_eq!(run(&tree, "STRASSE ext:zip,pdf").ids, [6]);
        assert_eq!(run(&tree, ".gitignore").ids, [7]);
        assert!(run(&tree, "archive").ids.is_empty(), "never count a parent folder");
        assert!(run(&tree, "测试 ext:pdf").ids.is_empty());
        let q = Query::parse(">1GB", 100_000_000, 180, false, "pdf");
        let filtered = find(&tree, &q, NOW, || false).unwrap();
        assert_eq!(filtered.ids, [6]);
        assert_eq!(filtered.facets, ["zip", "pdf"]);
    }

    #[test]
    fn limit_bounds_retained_results_but_totals_include_every_match() {
        let mut tree = fixture();
        tree.nodes.truncate(1);
        for i in 1..=LIMIT + 40 {
            tree.nodes.push(file(&format!("f.{i}"), i as u64, 10));
        }
        let result = run(&tree, "");
        assert_eq!(result.ids.len(), LIMIT);
        assert_eq!(result.facets.len(), FACETS);
        assert_eq!(result.count, LIMIT + 40);
        assert_eq!(result.bytes, (1..=result.count as u64).sum::<u64>());
        assert_eq!(result.ids[0] as usize, result.count);
        assert_eq!(result.ids[LIMIT - 1], 41);
        assert!(find(&tree, &Query::parse("", 0, 0, true, ""), NOW, || true).is_none());
    }

    fn wait(search: &mut Search) {
        let now = std::time::Instant::now();
        while !search.poll() {
            assert!(search.pending && now.elapsed().as_secs() < 5);
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    #[test]
    fn rapid_edits_only_publish_the_latest_request_and_keep_filters_reversible() {
        let tree = Arc::new(scan::demo());
        let mut search = Search::new(tree.clone());
        search.push("no such file");
        search.toggle(Filter::Reset);
        search.push("\r\n🚀");
        search.backspace();
        assert!(search.text.is_empty());
        search.toggle(Filter::Size(1_000_000_000));
        search.toggle(Filter::Age(180));
        assert!(search.pending && search.result.ids.is_empty());
        wait(&mut search);
        assert!(search.result.count > 0);
        assert!(search.result.ids.iter().all(|&id| {
            let n = tree.at(id);
            !n.dir() && n.bytes > 1_000_000_000 && scan::age(n.modified) >= 180
        }));
        let count = search.result.count;
        search.toggle(Filter::Extension(0));
        wait(&mut search);
        assert!(!search.extension.is_empty());
        assert!(search.result.count > 0 && search.result.count <= count);
        search.toggle(Filter::Extension(0));
        wait(&mut search);
        assert_eq!(search.result.count, count);
        assert!(search.extension.is_empty());
        assert!(!search.poll());
    }
}
