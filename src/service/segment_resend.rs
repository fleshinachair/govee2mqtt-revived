//! Segment commands that a lamp missed.
//!
//! Govee's cloud can answer "success" to a segment command that the lamp never
//! carries out: of 14 segments switched off one after another, an H6079 went on
//! showing three (fleshinachair/govee2mqtt-revived#70). Over the LAN there is no
//! answer at all. A lamp that reports its segments shows which ones it missed,
//! so that those can be sent once more.
//!
//! A command only counts as missed if the segment still shows what it showed
//! before. Anything else was set by someone else since, and is left alone.

use crate::ble::SegmentColor;
use crate::service::segment_batch::SegmentSetting;
use std::time::{Duration, Instant};

/// A report that comes sooner than this after a command may describe the lamp
/// as it was before. No longer than `State::MODE_CHANGE_SETTLE`, after which
/// the bridge asks for the report that this waits for.
const TOO_SOON: Duration = Duration::from_secs(3);

/// A command older than this is not checked: the longer ago, the more likely
/// that the segment was changed on purpose since
const TOO_LATE: Duration = Duration::from_secs(60);

/// How many earlier settings of a segment to remember, as dragging a colour
/// wheel sends many
const EARLIER_LIMIT: usize = 8;

/// A command that was sent, waiting for the lamp's report
#[derive(Clone, Debug)]
struct SentSetting {
    segment: u32,
    wanted: SegmentSetting,
    /// What the segment still shows if the command was missed: what it showed
    /// before, or what an earlier command that has not been checked either set.
    /// Newest first.
    earlier: Vec<SegmentSetting>,
    at: Instant,
}

/// The commands sent to one lamp that its report has not confirmed yet
#[derive(Clone, Debug, Default)]
pub struct SentSegments {
    /// The control generation of the last segment command
    generation: u64,
    sent: Vec<SentSetting>,
}

/// Commands to send once more
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissedSegments {
    /// The control generation of the last segment command. A later one means
    /// that the lamp was given something else to do since.
    pub generation: u64,
    pub settings: Vec<(u32, SegmentSetting)>,
}

impl SentSegments {
    /// Moves on to the segment command with this control generation. Unless it
    /// directly follows the last one, something else controlled the lamp in
    /// between, so its segments may differ on purpose.
    pub fn follow(&mut self, generation: u64) {
        if generation != self.generation && generation != self.generation.wrapping_add(1) {
            self.sent.clear();
        }
        self.generation = generation;
    }

    /// Records a command that was sent. `known` is what the segment was
    /// thought to show until now; without it there is nothing to compare the
    /// report with.
    pub fn note(
        &mut self,
        segment: u32,
        wanted: SegmentSetting,
        known: Option<SegmentColor>,
        now: Instant,
    ) {
        self.sent
            .retain(|sent| now.saturating_duration_since(sent.at) < TOO_LATE);

        let previous = self
            .sent
            .iter()
            .position(|sent| sent.segment == segment && sent.wanted.is_same_kind(wanted))
            .map(|index| self.sent.swap_remove(index));
        let (last, older) =
            previous.map_or((None, vec![]), |sent| (Some(sent.wanted), sent.earlier));
        let known = known.map(|color| wanted.reported_as(color));
        let mut earlier = vec![];
        for setting in last.into_iter().chain(known).chain(older) {
            if earlier.len() < EARLIER_LIMIT && setting != wanted && !earlier.contains(&setting) {
                earlier.push(setting);
            }
        }

        if !earlier.is_empty() {
            self.sent.push(SentSetting {
                segment,
                wanted,
                earlier,
                at: now,
            });
        }
    }

    /// The commands that the lamp's report shows it missed. Every command that
    /// the report settles is forgotten, so each is returned once at most.
    pub fn take_missed(
        &mut self,
        reported: &[(u32, SegmentColor)],
        now: Instant,
    ) -> MissedSegments {
        let mut settings = vec![];
        self.sent.retain(|sent| {
            let age = now.saturating_duration_since(sent.at);
            if age >= TOO_LATE {
                return false;
            }
            if age < TOO_SOON {
                return true;
            }
            let Some((_, color)) = reported
                .iter()
                .find(|(segment, _)| *segment == sent.segment)
            else {
                return true;
            };
            if sent.earlier.contains(&sent.wanted.reported_as(*color)) {
                settings.push((sent.segment, sent.wanted));
            }
            false
        });
        MissedSegments {
            generation: self.generation,
            settings,
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const OFF: SegmentSetting = SegmentSetting::Colour((0, 0, 0));
    const RED: SegmentSetting = SegmentSetting::Colour((255, 0, 0));
    const WHITE: SegmentSetting = SegmentSetting::Colour((255, 255, 255));

    fn color(r: u8, g: u8, b: u8) -> SegmentColor {
        SegmentColor {
            brightness: 100,
            r,
            g,
            b,
        }
    }

    fn white() -> SegmentColor {
        color(255, 255, 255)
    }

    fn after(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    /// What the lamp missed, after `commands` to segment 0, which was white,
    /// if it reports `shown` ten seconds after the last of them
    fn missed(commands: &[SegmentSetting], shown: SegmentColor) -> Vec<(u32, SegmentSetting)> {
        let start = Instant::now();
        let mut sent = SentSegments::default();
        let mut known = white();
        for (command, generation) in commands.iter().zip(1..) {
            sent.follow(generation);
            sent.note(0, *command, Some(known), start);
            if let SegmentSetting::Colour((r, g, b)) = *command {
                known = color(r, g, b);
            }
        }
        sent.take_missed(&[(0, shown)], after(start, 10)).settings
    }

    #[test]
    fn a_segment_that_still_shows_what_it_did_is_sent_again() {
        assert_eq!(missed(&[OFF], white()), vec![(0, OFF)]);
        assert_eq!(missed(&[OFF], color(0, 0, 0)), vec![]);
    }

    #[test]
    fn a_colour_that_someone_else_picked_is_left_alone() {
        assert_eq!(missed(&[OFF], color(0, 0, 255)), vec![]);
    }

    #[test]
    fn the_last_of_several_commands_is_the_one_sent_again() {
        // Both were missed, then only the second
        assert_eq!(missed(&[OFF, RED], white()), vec![(0, RED)]);
        assert_eq!(missed(&[OFF, RED], color(0, 0, 0)), vec![(0, RED)]);
        assert_eq!(missed(&[OFF, RED], color(255, 0, 0)), vec![]);
        // Off and on again: white is what was asked for
        assert_eq!(missed(&[OFF, WHITE], white()), vec![]);
        assert_eq!(missed(&[OFF, WHITE], color(0, 0, 0)), vec![(0, WHITE)]);
    }

    #[test]
    fn a_setting_that_changes_nothing_is_not_checked() {
        assert_eq!(missed(&[WHITE], white()), vec![]);
        // Unless the one before it was not carried out either
        assert_eq!(missed(&[OFF, OFF], white()), vec![(0, OFF)]);
    }

    #[test]
    fn dragging_a_colour_wheel_remembers_only_the_latest_colours() {
        let drag: Vec<_> = (0..100)
            .map(|step| SegmentSetting::Colour((step, 0, 0)))
            .collect();
        assert_eq!(
            missed(&drag, color(98, 0, 0)),
            vec![(0, SegmentSetting::Colour((99, 0, 0)))]
        );
        assert_eq!(missed(&drag, color(10, 0, 0)), vec![]);
    }

    #[test]
    fn a_command_is_returned_once() {
        let start = Instant::now();
        let mut sent = SentSegments::default();
        sent.follow(1);
        sent.note(3, OFF, Some(white()), start);
        let report = [(3, white())];
        assert_eq!(
            sent.take_missed(&report, after(start, 10)),
            MissedSegments {
                generation: 1,
                settings: vec![(3, OFF)]
            }
        );
        assert_eq!(sent.take_missed(&report, after(start, 11)).settings, vec![]);
    }

    #[test]
    fn a_report_that_comes_too_soon_or_too_late_settles_nothing() {
        let start = Instant::now();
        let mut sent = SentSegments::default();
        sent.follow(1);
        sent.note(3, OFF, Some(white()), start);
        let report = [(3, white())];
        // Too soon, and then a page that does not name the segment
        assert_eq!(sent.take_missed(&report, after(start, 1)).settings, vec![]);
        assert_eq!(
            sent.take_missed(&[(4, white())], after(start, 10)).settings,
            vec![]
        );
        assert_eq!(
            sent.clone().take_missed(&report, after(start, 11)).settings,
            vec![(3, OFF)]
        );
        assert_eq!(sent.take_missed(&report, after(start, 60)).settings, vec![]);
    }

    #[test]
    fn another_command_in_between_ends_the_check() {
        let start = Instant::now();
        let mut sent = SentSegments::default();
        sent.follow(4);
        sent.note(0, OFF, Some(white()), start);
        // The next segment command follows directly; the one after does not
        sent.follow(5);
        sent.note(1, OFF, Some(white()), start);
        assert_eq!(sent.sent.len(), 2);
        sent.follow(7);
        sent.note(2, OFF, Some(white()), start);
        let report = [(0, white()), (1, white()), (2, white())];
        assert_eq!(
            sent.take_missed(&report, after(start, 10)),
            MissedSegments {
                generation: 7,
                settings: vec![(2, OFF)]
            }
        );
    }

    #[test]
    fn brightness_and_colour_are_checked_separately() {
        let start = Instant::now();
        let dim = SegmentSetting::Brightness(40);
        let mut sent = SentSegments::default();
        sent.follow(1);
        sent.note(0, dim, Some(white()), start);
        sent.note(0, RED, Some(white()), start);
        // The colour arrived and the brightness did not
        assert_eq!(
            sent.take_missed(&[(0, color(255, 0, 0))], after(start, 10))
                .settings,
            vec![(0, dim)]
        );
    }

    #[test]
    fn a_segment_not_known_before_is_not_checked() {
        let start = Instant::now();
        let mut sent = SentSegments::default();
        sent.follow(1);
        sent.note(0, OFF, None, start);
        assert_eq!(
            sent.take_missed(&[(0, white())], after(start, 10)).settings,
            vec![]
        );
    }
}
