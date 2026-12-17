//! Edit a draft only. Registration and persistence belong to the Save action.
use super::*;
use crate::schedule::{Edit, MAX_FOLDERS, MAX_MINUTES, MIN_MINUTES, THRESHOLDS};

impl Paint<'_> {
    fn schedule_switch(&mut self, right: f32, cy: f32, edit: Edit, enabled: bool) {
        let label = if enabled { tr!(ScheduleEnabled) } else { tr!(ScheduleOff) };
        let hit = self.a.width(label, 19.) + 99.;
        let x = right - 64.;
        if self.over(right - hit, cy - 23., hit + 8., 46.) {
            self.a.round(right - hit, cy - 23., hit + 8., 46., 12., INK, 0.95);
        }
        self.end(x - 15., cy + 7., 19., if enabled { MINT } else { MUTE }, label);
        self.a.round(x, cy - 16., 64., 32., 16., if enabled { MINT } else { LINE }, 1.);
        self.a.disc(x + if enabled { 48. } else { 16. }, cy, 12., if enabled { BG } else { WHITE }, 1.);
        self.zone(right - hit, cy - 23., hit + 8., 46., Schedule(edit));
    }

    pub(super) fn schedule_dialog(&mut self) {
        let e = &self.s.schedule;
        let cfg = &e.draft;
        let count = cfg.folders.len();
        let rows = count.clamp(2, MAX_FOLDERS) as f32;
        // Keep both independent switches in view even with all eight roots,
        // the custom interval editor and a validation error on the same page.
        let custom = if e.custom { 45. } else { 0. };
        let alerts = 193. + custom;
        let list = alerts + 226.;
        let row_step = if count >= 7 { 40. } else { 45. };
        let status = list + rows * row_step + 8.;
        let footer = status + if e.message.is_empty() { 0. } else { 43. };
        let (width, height) = (1188., footer + 82.);
        let x = ((self.a.w - width) * 0.5).round();
        let y = ((self.a.h - height) * 0.5).round();
        let (left, right) = (x + 40., x + width - 40.);
        let span = right - left;
        self.pane(x, y, width, height, 22., 0.94);

        self.bounded(left, y + 47., 30., WHITE, tr!(AutoScans), span - 254.);
        self.schedule_switch(right, y + 37., Edit::Toggle, cfg.enabled);
        self.bounded(left, y + 75., 17.5, MUTE, tr!(ScheduleReadonly), span);
        self.a.rect(left, y + 90., span, 1., LINE, 0.8);

        let controls = left + 214.;
        self.bounded(left, y + 132., 19., if cfg.enabled { MINT } else { MUTE }, tr!(ScheduleEvery), 194.);
        let presets = [
            (Edit::Preset(60), tr!(ScheduleHour)),
            (Edit::Preset(360), tr!(ScheduleSix)),
            (Edit::Preset(1440), tr!(ScheduleDay)),
            (Edit::Custom, tr!(ScheduleCustom)),
        ];
        let step = (right - controls + 10.) / presets.len() as f32;
        for (i, (action, label)) in presets.into_iter().enumerate() {
            let active = match action {
                Edit::Preset(n) => !e.custom && n == cfg.minutes,
                _ => e.custom,
            };
            let accent = if cfg.enabled { MINT } else { MUTE };
            self.button(controls + i as f32 * step, y + 104., step - 10., 42., Schedule(action),
                label, if active { accent } else { WHITE }, active);
        }
        if e.custom {
            let mid = (controls + right) * 0.5;
            let value = msg!(ScheduleMinutes, cfg.minutes);
            self.cn(mid, y + 181., 21., WHITE, &value);
            for (step, offset, label) in [
                (-60, -338., "−60"), (-15, -224., "−15"), (15, 122., "+15"), (60, 236., "+60"),
            ] {
                let next = cfg.minutes.saturating_add_signed(step);
                let action = if (MIN_MINUTES..=MAX_MINUTES).contains(&next) {
                    Schedule(Edit::Adjust(step))
                } else { Nothing };
                self.button(mid + offset, y + 155., 102., 37., action, label, WHITE, false);
            }
        }
        let top = y + alerts;
        self.bounded(left, top - 18., 17., if cfg.enabled { MUTE } else { FAINT }, tr!(ScheduleIdle), span);
        self.a.rect(left, top, span, 1., LINE, 0.8);

        self.bounded(left, top + 44., 25., WHITE, tr!(AlertsTitle), span - 670.);
        self.schedule_switch(right, top + 35., Edit::Growth, cfg.growth);
        if cfg.growth {
            let desktop = if cfg.desktop { tr!(ScheduleEnabled) } else { tr!(ScheduleOff) };
            self.button(right - 645., top + 14., 388., 42., Schedule(Edit::Desktop),
                &format!("{}  ·  {desktop}", tr!(AlertSystem)), if cfg.desktop { MINT } else { WHITE }, cfg.desktop);
        }
        self.bounded(left, top + 69., 17., MUTE, tr!(AlertScope), span);
        self.bounded(left, top + 94., 17., MUTE, tr!(AlertRule), span);
        let accent = if cfg.growth { MINT } else { MUTE };
        self.bounded(left, top + 135., 19., accent, tr!(AlertThreshold), 194.);
        let step = (right - controls + 10.) / THRESHOLDS.len() as f32;
        for (i, mb) in THRESHOLDS.into_iter().enumerate() {
            let active = mb == cfg.threshold_mb;
            let label = if mb % 1000 == 0 { format!("{} GB", mb / 1000) } else { format!("{mb} MB") };
            self.button(controls + i as f32 * step, top + 107., step - 10., 42.,
                Schedule(Edit::Threshold(mb)), &label, if active { accent } else { WHITE }, active);
        }
        self.a.rect(left, top + 164., span, 1., LINE, 0.8);

        let folder_label = format!("{}   ·   {count}/{MAX_FOLDERS}", tr!(ScheduleRoots));
        self.bounded(left, top + 205., 20., MINT, &folder_label, span - 253.);
        let add = if count < MAX_FOLDERS { Schedule(Edit::Add) } else { Nothing };
        self.button(right - 229., top + 176., 229., 41., add,
            &format!("+  {}", tr!(ScheduleAdd)), MINT, false);
        if count == 0 {
            self.a.round(left, y + list, span, 86., 12., INK, 0.74);
            let tint = if cfg.enabled || cfg.growth { GOLD } else { MUTE };
            self.cube(left + 32., y + list + 43., 12., tint);
            let prompt = if cfg.growth { tr!(AlertReady) } else { tr!(ScheduleEmpty) };
            self.bounded(left + 58., y + list + 50., 19., tint, prompt, span - 78.);
        }
        for (i, folder) in cfg.folders.iter().take(MAX_FOLDERS).enumerate() {
            let row = y + list + i as f32 * row_step;
            let h = row_step - 4.;
            let hover = self.over(left, row, span, h);
            self.a.round(left, row, span, h, 9., INK, if hover { 1. } else { 0.62 });
            self.cube(left + 22., row + h * 0.5, 9., if cfg.enabled || cfg.growth { MINT } else { MUTE });
            let path = tail(self.a, &folder.to_string_lossy(), span - 383., 18.5);
            self.text(left + 43., row + h * 0.5 + 6.5, 18.5, WHITE, &path);
            self.button(right - 327., row + 1., 189., h - 2., Schedule(Edit::History(i)),
                tr!(ScheduleHistory), WHITE, false);
            self.button(right - 129., row + 1., 127., h - 2., Schedule(Edit::Remove(i)),
                tr!(ScheduleRemove), GOLD, false);
        }

        if !e.message.is_empty() {
            let tint = if e.problem { GOLD } else { MINT };
            self.a.round(left, y + status, span, 36., 8., tint, 0.09);
            self.a.round(left, y + status + 6., 4., 24., 2., tint, 1.);
            let text = fit(self.a, &e.message, span - 34., 18.);
            self.text(left + 16., y + status + 24., 18., tint, &text);
        }
        let bottom = y + footer;
        self.a.rect(left, bottom, span, 1., LINE, 0.8);
        self.bounded(left, bottom + 32., 17.5, MUTE, if e.last.is_empty(){tr!(ScheduleLast)}else{tr!(ScheduleStatus)}, span - 373.);
        let last = if e.last.is_empty() { tr!(ScheduleNever) } else { e.last.as_str() };
        self.bounded(left, bottom + 61., 18.5, WHITE, last, span - 373.);
        self.button(right - 349., bottom + 17., 160., 48., Cancel,
            if e.message==tr!(ScheduleSaved){tr!(Back)}else{tr!(ScheduleCancel)}, WHITE, false);
        self.button(right - 177., bottom + 17., 177., 48., Schedule(Edit::Save), tr!(ScheduleSave), MINT, true);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn growth_controls_fit_the_largest_editor_and_do_not_enable_auto_scans() {
        let mut a = App::new();
        a.dialog = Dialog::Schedule;
        a.schedule.custom = true;
        a.schedule.draft.folders = (0..MAX_FOLDERS).map(|i| std::path::PathBuf::from(format!("folder {i}"))).collect();
        let mut art = Art::default();
        let draw = |a: &mut App, art: &mut Art| {
            art.begin((W,H,1.));
            a.paint(art);
            for z in &a.zones {
                assert!(z.0 >= 0. && z.1 >= 0. && z.0 + z.2 <= W && z.1 + z.3 <= H);
                if matches!(z.4, Schedule(_)) {
                    assert_eq!(a.hit((z.0 + z.2 / 2., z.1 + z.3 / 2.)), z.4);
                }
            }
        };
        draw(&mut a, &mut art);
        assert!(!a.zones.iter().any(|z| z.4 == Schedule(Edit::Desktop)));
        a.action(Schedule(Edit::Growth));
        a.schedule.message = tr!(ScheduleMissing).to_string();
        a.schedule.problem = true;
        draw(&mut a, &mut art);
        for edit in [Edit::Growth, Edit::Toggle, Edit::Desktop, Edit::Save, Edit::History(7)] {
            assert!(a.zones.iter().any(|z| z.4 == Schedule(edit)));
        }
        for mb in THRESHOLDS {
            assert!(a.zones.iter().any(|z| z.4 == Schedule(Edit::Threshold(mb))));
        }
        a.action(Schedule(Edit::Threshold(1000)));
        a.action(Schedule(Edit::Desktop));
        assert!(a.schedule.draft.desktop && a.schedule.draft.growth && !a.schedule.draft.enabled);
        assert_eq!(a.schedule.draft.threshold_mb, 1000);
        a.action(Schedule(Edit::Growth));
        assert!(!a.schedule.draft.desktop && !a.schedule.draft.growth && !a.schedule.draft.enabled);
    }
}
