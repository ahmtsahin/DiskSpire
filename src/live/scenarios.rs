//! Synthetic folder measurements. The names are display labels only. The
//! ordinary capture, replay, timeline and analysis paths consume these trees.
use super::{Capture, Session};
use crate::scan::{Id, Node, Tree};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Game,
    Zip,
    Npm,
}

impl Scenario {
    pub const ALL:[Self;3]=[Self::Game,Self::Zip,Self::Npm];

    pub fn title(self)->&'static str {
        match self { Self::Game=>tr!(GameDemo),Self::Zip=>tr!(ZipDemo),Self::Npm=>"npm install" }
    }

    pub fn source(self)->&'static str {
        if self==Self::Npm {tr!(DemoRecorded)} else {tr!(DemoSim)}
    }

    pub fn shifted(self,delta:i32)->Self {
        let i=Self::ALL.iter().position(|v|*v==self).unwrap() as i32;
        Self::ALL[(i+delta).rem_euclid(Self::ALL.len()as i32)as usize]
    }
}

const STEPS: u64 = 96;
const STEP_MS: u64 = 250;
const GAME_BYTES: u64 = 100_000_000_000;

// Each chapter adds a large folder and a few overlapping, smaller entries.
// The numbers are uncompressed decimal MB and recursive file counts. Only
// the direct children need plots, even when a folder holds hundreds of photos.
type Entry = (&'static str, u64, u32);
const ALBUM: &[&[Entry]] = &[
    &[("Harbor", 900, 180), ("ferry.mov", 250, 1), ("skyline.jpg", 7, 1), ("route.gpx", 1, 1)],
    &[("Old Town", 800, 160), ("Museum", 170, 42), ("postcard.png", 3, 1), ("itinerary.pdf", 2, 1)],
    &[("Mountains", 1190, 240), ("peaks.mp4", 400, 1), ("panorama.tif", 180, 1), ("map.pdf", 2, 1)],
    &[("Coast", 850, 187), ("beach.mov", 250, 1), ("shells.jpg", 4, 1), ("tidepool.jpg", 6, 1)],
    &[("Night Lights", 775, 120), ("timelapse.mp4", 510, 1), ("stars.raw", 50, 1), ("bridge.jpg", 5, 1)],
    &[("Drone", 1200, 253), ("flight.mov", 380, 1), ("travel-book.pdf", 50, 1),
      ("cover.jpg", 9, 1), ("sunset.jpg", 6, 1)],
];

fn measurement(kind: Scenario, step: u64, root: &str) -> Tree {
    let mut nodes = vec![Node {
        name: root.into(), parent: 0, start: 1, end: 1, bytes: 0, files: 0,
        attr: 16, sig: 0, cache: 0, modified: 0, accessed: 0, skipped: 0, guarded: true,
    }];
    // Both sequences are append-only and preserve insertion order. Assign a
    // stable synthetic ID independent of the name, including the final rename.
    let mut add = |name: &str, bytes: u64, files: u32, dir: bool| {
        let id = nodes.len() as Id;
        nodes[0].end = id + 1;
        nodes[0].bytes += bytes;
        nodes[0].files += files;
        nodes.push(Node {
            name: name.into(), start: 0, end: 0, sig: u64::from(id), bytes, files,
            attr: if dir { 16 } else { 0 }, ..nodes[0].clone()
        });
    };
    match kind {
        Scenario::Game if step > 0 => {
            // Smooth acceleration and deceleration with an exact final size.
            let bytes = GAME_BYTES * step * step * (3 * STEPS - 2 * step) / STEPS.pow(3);
            let name = if step == STEPS { "Orbit Valley.pak" } else { "Orbit Valley.pak.part" };
            add(name, bytes, 1, false);
        }
        Scenario::Zip => {
            for (wave, entries) in ALBUM.iter().enumerate() {
                let local = step.saturating_sub(wave as u64 * 16);
                for (&(name, mb, count), (delay, span)) in entries.iter().zip([
                    (0, 16), (3, 12), (7, 8), (10, 5), (12, 3),
                ]) {
                    let written = local.saturating_sub(delay).min(span);
                    if written == 0 { continue }
                    let files = (u64::from(count) * written).div_ceil(span) as u32;
                    add(name, mb * 1_000_000 * written / span, files, count > 1);
                }
            }
        }
        _ => {}
    }
    Tree { nodes, sample: true, historical: true, ..Tree::default() }
}

impl Session {
    pub fn example(kind: Scenario) -> Self {
        let root = match kind {
            Scenario::Game => "Orbit Valley",
            Scenario::Zip => "Travel Photos.zip",
            Scenario::Npm => return Self::npm_demo(),
        };
        let mut capture = Capture::default();
        capture.recording.scenario = Some(kind);
        let start = Instant::now();
        for step in 0..=STEPS {
            capture.append(measurement(kind, step, root), start + Duration::from_millis(step * STEP_MS));
        }
        let mut session = Self {
            root: root.into(), demo: true, watcher: None, workers: 1, error: None,
            capture, view: Default::default(), player: None,
        };
        assert!(session.replay(), "empty synthetic demo");
        session
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::analysis::Analysis;

    #[test]
    fn synthetic_sessions_use_only_read_only_sample_data() {
        for scenario in [Scenario::Game, Scenario::Zip] {
            let tree = measurement(scenario, STEPS, "example");
            assert!(tree.sample && tree.historical && tree.root.as_os_str().is_empty());
            assert!(crate::shell::plan(&tree, &[1]).is_err());
            assert_eq!(tree.at(0).files, tree.nodes[1..].iter().map(|n| n.files).sum::<u32>());
            let mut session = Session::example(scenario);
            assert!(session.demo && session.watcher.is_none() && session.playing());
            assert_eq!(session.speed(), 1.);
            let rec = session.recording();
            assert_eq!(rec.scenario, Some(scenario));
            assert_eq!((rec.frames.len(), rec.duration(), rec.baseline()), (97, 24., 0));
            assert_eq!(rec.frames[0].count, 0);
            for pair in rec.frames.windows(2) {
                let (a, b) = (&pair[0], &pair[1]);
                assert_eq!(b.elapsed - a.elapsed, 0.25);
                assert!(b.total > a.total && b.files >= a.files && b.skipped == 0);
                assert_eq!(b.total, b.plots.iter().flatten().map(|lot| lot.bytes).sum::<u64>());
            }
            session.advance(24., false);
            assert!(!session.playing() && !session.view.previewing());
            assert_eq!(session.countdown(), Some(4));
            session.advance(3.75, false);
            assert!(!session.view.previewing());
            session.advance(0.25, false);
            assert!(session.view.previewing());
        }
    }

    #[test]
    fn game_rename_preserves_one_tower_and_one_growth_record() {
        let mut session = Session::example(Scenario::Game);
        let rec = session.recording();
        let first = rec.frames[1].plots[0].as_ref().unwrap();
        assert_eq!(first.name.to_string_lossy(), "Orbit Valley.pak.part");
        for frame in &rec.frames[1..] {
            assert_eq!((frame.files, frame.count, frame.plots.len()), (1, 1, 1));
            assert_eq!(frame.plots[0].as_ref().unwrap().generation, first.generation);
        }
        assert_eq!((rec.frames[48].total, rec.peak), (GAME_BYTES / 2, GAME_BYTES));
        let diff = Analysis::between(rec, 48, 96);
        assert_eq!((diff.net, diff.files, diff.losses), (50_000_000_000, 0, 0));
        assert_eq!(diff.rows().len(), 1);
        assert_eq!(diff.rows()[0].name, "Orbit Valley.pak");
        assert_eq!(diff.rows()[0].slots, [Some(0), Some(0)]);
        session.seek(1., false);
        assert_eq!(session.view.ids, [1]);
        assert_eq!(session.view.tree.at(1).bytes, GAME_BYTES);
        session.seek(0.25, false);
        assert_eq!(session.view.ids, [1]);
        assert!(session.view.tree.at(1).bytes < GAME_BYTES / 2);
    }

    #[test]
    fn archive_tracks_extracted_bytes_and_files_across_all_six_waves() {
        let mut session = Session::example(Scenario::Zip);
        let rec = session.recording();
        let last = rec.frames.last().unwrap();
        assert_eq!((last.total, last.files, last.count), (8_000_000_000, 1_200, 25));
        for (i, wave) in ALBUM.iter().enumerate() {
            let diff = Analysis::between(rec, i * 16, (i + 1) * 16);
            assert_eq!(diff.net, wave.iter().map(|e| e.1 as i128 * 1_000_000).sum::<i128>());
            assert_eq!(diff.files, wave.iter().map(|e| i64::from(e.2)).sum::<i64>());
            assert_eq!(diff.rows().len(), wave.len());
            assert_eq!(diff.rows()[0].name, wave[0].0);
            assert!(!diff.incomplete && !diff.partial);
        }
        assert!(session.analyze());
        let all = session.analysis().unwrap();
        assert_eq!((all.gains, all.losses, all.files), (8_000_000_000, 0, 1_200));
        assert_eq!(all.rows().len(), 25);
    }
}
