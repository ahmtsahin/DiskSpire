//! A conditional projection of available volume space. A scan of a subfolder
//! is a chance to measure the disk, never a proxy for its actual free space.
use crate::{
    history::{self, Snap, Volume},
    scan::{now, DAY},
};
use std::{
    path::{Path, PathBuf},
    sync::{Arc,mpsc::{self, Receiver}},
};

pub const HORIZONS: [u32; 3] = [7, 30, 90];

pub struct Loader {
    pub rx:Receiver<Forecast>,
    // The background reader only holds a weak reference. Closing the panel
    // cancels the rest of the snapshot reads without waiting on filesystem IO.
    _active:Arc<()>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Point {
    pub time: u64,
    pub free: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    Ready,
    Unavailable,
    Insufficient,
    VolumeChanged,
    Volatile,
    Flat,
    Gaining,
    Full,
}

#[derive(Clone, Debug)]
pub struct Forecast {
    pub total: u64,
    pub free: u64,
    /// Up to 31 measured points, oldest first, including the current reading.
    pub series: Vec<Point>,
    /// Bytes consumed per day. Negative when the disk has been gaining space.
    pub daily: f64,
    pub eta_days: Option<f64>,
    /// Free bytes at HORIZONS, conditional on the observed rate continuing.
    pub projected: [Option<u64>; 3],
    pub reason: Reason,
}

impl Forecast {
    /// Run when the panel opens. Discarding an old receiver guarantees its
    /// result cannot replace that of a subsequently selected folder.
    pub fn load_async(root: PathBuf, cap: (u64, u64)) -> Loader {
        let (send, receive) = mpsc::channel();
        let active=Arc::new(());
        let token=Arc::downgrade(&active);
        let worker = send.clone();
        let job = std::thread::Builder::new().name("disk-forecast".into()).spawn(move || {
            // The folder may have been scanned hours ago. Never promote a
            // cached free-space figure into a new reading at the current time.
            let fresh = crate::shell::capacity(&root);
            // Scheduled runs can publish new snapshots while the UI is open.
            let snaps=history::base().map_or_else(Vec::new,|base|history::all(&base,&root).0);
            let mut result = Self::load(&root, &snaps, fresh, ||token.strong_count()==0);
            if cap.0 != 0 && cap.0 != fresh.0 && result.reason == Reason::Insufficient {
                result.reason = Reason::VolumeChanged;
            }
            let _ = worker.send(result);
        });
        if job.is_err() {
            let _ = send.send(Self::empty(0, 0, Reason::Unavailable));
        }
        Loader{rx:receive,_active:active}
    }

    pub(crate) fn load(root: &Path, snaps: &[Snap], cap: (u64, u64), cancelled:impl Fn()->bool) -> Self {
        let Some(current) = Volume::at(root, cap) else {
            return Self::empty(0, 0, Reason::Unavailable);
        };
        let at = now();
        let mut ordered: Vec<_> = snaps.iter()
            .filter(|s| s.time <= at && at - s.time <= 30 * DAY)
            .collect();
        // Preserve the published order for scans taken in the same second.
        ordered.sort_by_key(|s| s.time);
        let readings = ordered.into_iter().rev().take_while(|_|!cancelled())
            .filter_map(|s| Some((s.time, history::volume(s, root)?)));
        Self::estimate(at, current, readings)
    }

    pub fn demo() -> Self {
        let at = now();
        let current = Volume { id: 0, total: 1_000_000_000_000, free: 20_000_000_000 };
        let readings = (1..=30).map(|d| {
            let free = current.free + d * 400_000_000
                + [0, 190, 45, 70, 510, 120, 10][d as usize % 7] * 1_000_000;
            (at.saturating_sub(d * DAY), Volume { free, ..current })
        });
        Self::estimate(at, current, readings)
    }

    /// Capped volume consumption for a simulation, never a prediction of which
    /// files or directories will change. No projection means no simulated growth.
    pub fn growth(&self, days: f64) -> u64 {
        if self.reason != Reason::Ready || !days.is_finite() || days <= 0. {
            return 0;
        }
        ((days * self.daily).round() as u64).min(self.free)
    }

    fn empty(total: u64, free: u64, reason: Reason) -> Self {
        Self {
            total, free, series: Vec::new(), daily: 0., eta_days: None,
            projected: [None; 3], reason,
        }
    }

    fn estimate(at: u64, current: Volume, newest_first: impl Iterator<Item = (u64, Volume)>) -> Self {
        let mut result = Self::empty(current.total, current.free, Reason::Insufficient);
        result.series.push(Point {time: at, free: current.free});
        // A burst of manual refreshes must not outweigh weeks of scheduled
        // scans. Keep the last reading per UTC day. Stop at a changed volume
        // even if an older mount of this path had the same identity again.
        let mut day = at / DAY;
        for (time, volume) in newest_first {
            if volume.id != current.id || volume.total != current.total {
                result.reason = Reason::VolumeChanged;
                break;
            }
            if time / DAY < day && result.series.last().unwrap().time - time >= DAY / 2 {
                day = time / DAY;
                result.series.push(Point {time, free: volume.free});
            }
        }
        result.series.reverse();
        if current.free == 0 {
            result.reason = Reason::Full;
            result.eta_days = Some(0.);
            result.projected = [Some(0); 3];
            return result;
        }
        let samples = &result.series;
        let span = at - samples[0].time;
        if samples.len() < 4 || span < 3 * DAY || at - samples[samples.len()-2].time > 8 * DAY {
            return result;
        }
        // Theil–Sen slope on actual timestamps, independent of uneven
        // spacing. Sub-12-hour readings across midnight were dropped above.
        let mut slopes = Vec::new();
        for (i, a) in samples.iter().enumerate() {
            for b in &samples[i+1..] {
                let elapsed = b.time - a.time;
                slopes.push(delta(a.free, b.free) * DAY as f64 / elapsed as f64);
            }
        }
        let rate = median(&mut slopes);
        let days = span as f64 / DAY as f64;
        // Ignore small fluctuations (1 MB/day per TB, at most 16 MB/day).
        let floor = (current.total as f64 * 1e-6).min(16_000_000.);
        let low = samples.iter().map(|p| p.free).min().unwrap();
        let high = samples.iter().map(|p| p.free).max().unwrap();
        if (high - low) as f64 <= floor * days {
            result.reason = Reason::Flat;
            return result;
        }
        // A single download, large cleanup or a recent change in direction
        // should not create a confident ETA. Require broad directional
        // agreement and check the line anchored at today's *actual* reading.
        let agree = slopes.iter().filter(|v| v.signum() == rate.signum() && v.abs() > floor).count();
        let mut residuals: Vec<_> = samples.iter().map(|p| {
            (delta(p.free, current.free) - rate * (at - p.time) as f64 / DAY as f64).abs()
        }).collect();
        let recent = &samples[samples.len()-4..];
        let reversed = recent.windows(2).all(|pair| {
            delta(pair[0].free, pair[1].free) * rate.signum() <= 0.
        });
        if rate.abs() <= floor || agree * 10 < slopes.len() * 7 || reversed
            || median(&mut residuals) > rate.abs() * days * 0.3 {
            result.reason = Reason::Volatile;
            return result;
        }
        result.daily = rate;
        if rate < 0. {
            result.reason = Reason::Gaining;
        } else {
            result.reason = Reason::Ready;
            result.eta_days = Some(result.free as f64 / rate);
            result.projected = HORIZONS.map(|d| Some(result.free - result.growth(d as f64)));
        }
        result
    }
}

fn delta(a: u64, b: u64) -> f64 {
    (a as i128 - b as i128) as f64
}

fn median(values: &mut [f64]) -> f64 {
    values.sort_unstable_by(f64::total_cmp);
    let mid = values.len() / 2;
    (values[(values.len()-1)/2] + values[mid]) / 2.
}

#[cfg(test)]
mod tests {
    use super::*;

    const AT: u64 = 60 * DAY;

    fn disk(free: u64) -> Volume {
        Volume {id: 42, total: 1_000, free}
    }

    fn from_daily(values: &[u64]) -> Forecast {
        let mut latest = values.iter().rev();
        let current = disk(*latest.next().unwrap());
        let readings = latest.enumerate().map(|(i, &v)| (AT - DAY * (1+i as u64), disk(v)));
        Forecast::estimate(AT, current, readings)
    }

    #[test]
    fn uses_timestamps_not_scan_count_and_caps_future_growth() {
        let readings = [1,4,6,8].into_iter().map(|d| (AT - d*DAY, disk(200 + 3*d)));
        let f = Forecast::estimate(AT, disk(200), readings);
        assert_eq!(f.reason, Reason::Ready);
        assert_eq!(f.daily, 3.);
        assert_eq!(f.projected, [Some(179),Some(110),Some(0)]);
        assert_eq!(f.eta_days, Some(200./3.));
        assert_eq!(f.growth(5.5), 17);
        assert_eq!(f.growth(100.), 200);
        assert_eq!(f.growth(-1.), 0);
        assert_eq!(f.growth(f64::NAN), 0);
        assert!(f.series.windows(2).all(|p| p[0].time < p[1].time));
    }

    #[test]
    fn bursts_and_one_temporary_spike_do_not_move_a_steady_trend() {
        let bursts = (0..100).map(|i| (AT-i, disk(800)));
        let readings = (1..=10).flat_map(|d| [
            (AT-d*DAY, disk(if d==5 {990} else {200+10*d})),
            (AT-d*DAY, disk(900)),
        ]);
        let f = Forecast::estimate(AT, disk(200), bursts.chain(readings));
        assert_eq!(f.series.len(),11);
        assert_eq!(f.daily,10.);
        assert_eq!(f.eta_days,Some(20.));
    }

    #[test]
    fn no_false_deadlines_from_noise_gains_outliers_or_too_little_history() {
        let cases: &[(Reason,&[u64])] = &[
            (Reason::Insufficient, &[300,200,100]),
            (Reason::Flat, &[99,99,99,99,99]),
            (Reason::Gaining, &[100,120,140,160]),
            (Reason::Volatile, &[600,600,600,100]),
            (Reason::Volatile, &[600,50,550,40,590,70]),
            (Reason::Volatile, &[180,170,160,150,140,130,120,110,100,101,102,103]),
        ];
        for &(reason, values) in cases {
            let f = from_daily(values);
            assert_eq!(f.reason, reason, "{values:?}");
            assert_eq!(f.eta_days,None);
            assert_eq!(f.projected, [None;3]);
            assert_eq!(f.growth(7.),0);
        }
        assert_eq!(from_daily(&[100,120,140,160]).daily,-20.);
        let full = from_daily(&[0]);
        assert_eq!(full.reason, Reason::Full);
        assert_eq!(full.eta_days,Some(0.));
        assert_eq!(full.projected,[Some(0);3]);
    }

    #[test]
    fn changed_volume_or_resize_resets_series_until_enough_fresh_readings() {
        for other in [Volume {id: 24,..disk(600)}, Volume {total: 999,..disk(600)}] {
            for gap in [2,5] {
                let readings = (1..=10).map(|d| {
                    (AT-d*DAY, if d==gap {other} else {disk(200+10*d)})
                });
                let f = Forecast::estimate(AT, disk(200), readings);
                assert_eq!(f.series.len(),gap as usize);
                assert_eq!(f.reason,if gap==2 {Reason::VolumeChanged} else {Reason::Ready});
            }
        }
        let stale = [12,13,14,15].into_iter().map(|d| (AT-d*DAY,disk(200+d)));
        assert_eq!(Forecast::estimate(AT,disk(200),stale).reason,Reason::Insufficient);
    }

    #[test]
    fn demo_and_missing_capacity_are_distinct() {
        let f = Forecast::demo();
        assert_eq!(f.reason,Reason::Ready);
        assert_eq!(f.series.len(),31);
        assert_eq!((f.total,f.free),(1_000_000_000_000,20_000_000_000));
        assert!((f.eta_days.unwrap()-50.).abs()<1.);
        let missing = Forecast::load_async(PathBuf::new(),(0,0)).rx.recv().unwrap();
        assert_eq!(missing.reason,Reason::Unavailable);
        assert!(missing.series.is_empty() && missing.eta_days.is_none());
    }
}
