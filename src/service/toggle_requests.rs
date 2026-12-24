//! What each extra switch of a device, such as its oscillation or its ring
//! light, was last told. A report that was already on its way, or a Govee cloud
//! that lags behind, would otherwise turn the switch back in Home Assistant.
//!
//! One rule for all of them: what was asked for is shown until the device
//! confirms it. A report that says otherwise only counts once [`SETTLED_AFTER`]
//! has passed since the command.
//!
//! The main power switch is not covered. It has rules of its own by route.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// Until then a report may still describe the device as it was before the
/// command: the Platform API lags by several seconds (wez/govee2mqtt#695)
const SETTLED_AFTER: Duration = Duration::from_secs(25);

/// When to look whether a report overruled a command: after the last of the
/// polls that follow one
pub const RECHECK_AFTER: Duration = Duration::from_secs(35);

#[derive(Clone, Copy, Debug)]
struct Request {
    on: bool,
    at: Instant,
    /// A report has said otherwise since
    disputed: bool,
}

impl Request {
    fn is_settled(&self, now: Instant) -> bool {
        now.saturating_duration_since(self.at) >= SETTLED_AFTER
    }
}

/// By the instance name of the switch
#[derive(Clone, Default, Debug)]
pub struct ToggleRequests(BTreeMap<String, Request>);

impl ToggleRequests {
    /// The device was told to switch `instance`
    pub fn asked(&mut self, instance: &str, on: bool, now: Instant) {
        let request = Request {
            on,
            at: now,
            disputed: false,
        };
        self.0.insert(instance.to_string(), request);
    }

    /// Goes back to what the device reports
    pub fn forget(&mut self, instance: &str) {
        self.0.remove(instance);
    }

    /// The device reported `instance`
    pub fn reported(&mut self, instance: &str, on: bool, now: Instant) {
        let Some(request) = self.0.get_mut(instance) else {
            return;
        };
        if request.on != on && !request.is_settled(now) {
            request.disputed = true;
        } else {
            self.0.remove(instance);
        }
    }

    /// What to show for `instance` whatever was reported. `None`: go by that.
    pub fn shown(&self, instance: &str, now: Instant) -> Option<bool> {
        self.0
            .get(instance)
            .filter(|request| !request.disputed || !request.is_settled(now))
            .map(|request| request.on)
    }

    /// Whether a report disputes a command that is too recent to tell
    pub fn is_any_unsettled(&self, now: Instant) -> bool {
        self.0
            .values()
            .any(|request| request.disputed && !request.is_settled(now))
    }

    /// Whether the last command for `instance` turned out not to be followed
    pub fn is_overruled(&self, instance: &str, now: Instant) -> bool {
        self.0
            .get(instance)
            .is_some_and(|request| request.disputed && request.is_settled(now))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    const SWITCH: &str = "oscillationToggle";

    fn at(start: Instant, seconds: u64) -> Instant {
        start + Duration::from_secs(seconds)
    }

    #[test]
    fn a_late_report_does_not_turn_a_switch_back() {
        let start = Instant::now();
        let mut requests = ToggleRequests::default();
        assert_eq!(requests.shown(SWITCH, start), None);

        requests.asked(SWITCH, true, start);
        requests.reported(SWITCH, false, at(start, 2));
        assert_eq!(requests.shown(SWITCH, at(start, 2)), Some(true));
        assert!(requests.is_any_unsettled(at(start, 2)));

        // Once confirmed, a change made on the device shows at once
        requests.reported(SWITCH, true, at(start, 4));
        assert_eq!(requests.shown(SWITCH, at(start, 4)), None);
        requests.reported(SWITCH, false, at(start, 5));
        assert_eq!(requests.shown(SWITCH, at(start, 5)), None);
        assert!(!requests.is_any_unsettled(at(start, 5)));
    }

    #[test]
    fn a_device_that_did_not_follow_wins_in_the_end() {
        let start = Instant::now();
        let mut requests = ToggleRequests::default();
        requests.asked(SWITCH, true, start);
        requests.reported(SWITCH, false, at(start, 5));
        assert!(!requests.is_overruled(SWITCH, at(start, 5)));

        // Also when nothing more is reported
        assert!(requests.is_overruled(SWITCH, at(start, 25)));
        assert_eq!(requests.shown(SWITCH, at(start, 25)), None);

        requests.asked(SWITCH, true, at(start, 60));
        requests.reported(SWITCH, false, at(start, 90));
        assert_eq!(requests.shown(SWITCH, at(start, 90)), None);
    }

    /// Some switches are never reported, or only every 15 minutes
    #[test]
    fn a_command_that_nothing_disputes_stays() {
        let start = Instant::now();
        let mut requests = ToggleRequests::default();
        requests.asked(SWITCH, true, start);
        requests.asked("ringToggle", false, start);
        assert_eq!(requests.shown(SWITCH, at(start, 3600)), Some(true));
        assert_eq!(requests.shown("ringToggle", at(start, 3600)), Some(false));
        assert!(!requests.is_overruled(SWITCH, at(start, 3600)));

        requests.forget(SWITCH);
        assert_eq!(requests.shown(SWITCH, at(start, 1)), None);
    }

    #[test]
    fn the_last_command_counts() {
        let start = Instant::now();
        let mut requests = ToggleRequests::default();
        requests.asked(SWITCH, true, start);
        requests.reported(SWITCH, false, at(start, 1));
        requests.asked(SWITCH, false, at(start, 2));
        assert_eq!(requests.shown(SWITCH, at(start, 40)), Some(false));
    }
}
