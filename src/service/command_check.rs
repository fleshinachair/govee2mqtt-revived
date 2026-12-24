//! Whether a light did what it was told. Govee's cloud answers "success" to
//! commands that some lights ignore, so the last power and brightness command
//! are compared with what the light reports afterwards. This only counts and
//! logs: nothing is sent again.

use serde::Serialize;
use std::collections::BTreeMap;
use std::fmt::{Display, Formatter};
use std::time::{Duration, Instant};

/// Until then a report may still describe the light as it was before the
/// command: the Platform API lags by several seconds (wez/govee2mqtt#695)
const SETTLED_AFTER: Duration = Duration::from_secs(25);

/// By then something else has probably changed the light. It is longer than the
/// 15 minutes between two status polls.
const OUTDATED_AFTER: Duration = Duration::from_secs(20 * 60);

/// Scales are converted back and forth, which costs a step or two
const BRIGHTNESS_TOLERANCE: u8 = 3;

/// How a command went out
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Route {
    Lan,
    Iot,
    Platform,
}

impl Display for Route {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Lan => "the LAN",
            Self::Iot => "AWS IoT",
            Self::Platform => "the Platform API",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Setting {
    Power(bool),
    /// In percent
    Brightness(u8),
}

impl Setting {
    /// Its name in the problem report
    fn tally_name(self, route: Route) -> &'static str {
        match (self, route) {
            (Self::Power(_), Route::Lan) => "power_lan",
            (Self::Power(_), Route::Iot) => "power_iot",
            (Self::Power(_), Route::Platform) => "power_platform",
            (Self::Brightness(_), Route::Lan) => "brightness_lan",
            (Self::Brightness(_), Route::Iot) => "brightness_iot",
            (Self::Brightness(_), Route::Platform) => "brightness_platform",
        }
    }

    fn agrees_with(self, reported: Self) -> bool {
        match (self, reported) {
            (Self::Power(wanted), Self::Power(on)) => wanted == on,
            (Self::Brightness(wanted), Self::Brightness(percent)) => {
                wanted.abs_diff(percent) <= BRIGHTNESS_TOLERANCE
            }
            _ => false,
        }
    }
}

impl Display for Setting {
    fn fmt(&self, f: &mut Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Power(true) => f.write_str("on"),
            Self::Power(false) => f.write_str("off"),
            Self::Brightness(percent) => write!(f, "a brightness of {percent}%"),
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Sent {
    setting: Setting,
    route: Route,
    at: Instant,
}

/// A command that the light does not show
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotFollowed {
    pub wanted: Setting,
    pub route: Route,
    pub reported: Setting,
}

/// How often a light did what it was told, and how often it did not. The
/// second also counts a light that someone changed right after the command.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq, Serialize)]
pub struct Tally {
    pub followed: u32,
    pub not_followed: u32,
}

#[derive(Clone, Default, Debug)]
pub struct CommandChecks {
    power: Option<Sent>,
    brightness: Option<Sent>,
    tallies: BTreeMap<&'static str, Tally>,
}

impl CommandChecks {
    /// A command was sent. It replaces one of its kind that is still waiting.
    pub fn sent(&mut self, route: Route, setting: Setting, now: Instant) {
        let sent = Some(Sent {
            setting,
            route,
            at: now,
        });
        match setting {
            Setting::Power(on) => {
                self.power = sent;
                if !on {
                    self.brightness = None;
                }
            }
            // Lights differ in what they report after it
            Setting::Brightness(0) => self.brightness = None,
            Setting::Brightness(_) => self.brightness = sent,
        }
    }

    /// Something else now decides the brightness, such as a scene
    pub fn forget_brightness(&mut self) {
        self.brightness = None;
    }

    /// Compares what the light reports with the commands that are waiting.
    /// Each is counted once.
    pub fn reported(
        &mut self,
        on: Option<bool>,
        percent: Option<u8>,
        now: Instant,
    ) -> Vec<NotFollowed> {
        // What a light says of its brightness while it is off differs
        if on == Some(false) {
            self.brightness = None;
        }
        let mut result = vec![];
        for (waiting, reported) in [
            (&mut self.power, on.map(Setting::Power)),
            (&mut self.brightness, percent.map(Setting::Brightness)),
        ] {
            let (Some(sent), Some(reported)) = (*waiting, reported) else {
                continue;
            };
            let age = now.saturating_duration_since(sent.at);
            let followed = sent.setting.agrees_with(reported);
            if age > OUTDATED_AFTER {
                *waiting = None;
                continue;
            }
            if !followed && age < SETTLED_AFTER {
                continue;
            }
            *waiting = None;
            let tally = self
                .tallies
                .entry(sent.setting.tally_name(sent.route))
                .or_default();
            if followed {
                tally.followed = tally.followed.saturating_add(1);
            } else {
                tally.not_followed = tally.not_followed.saturating_add(1);
                result.push(NotFollowed {
                    wanted: sent.setting,
                    route: sent.route,
                    reported,
                });
            }
        }
        result
    }

    /// By setting and route, for the problem report
    pub fn tallies(&self) -> &BTreeMap<&'static str, Tally> {
        &self.tallies
    }
}

#[cfg(test)]
mod test {
    use super::*;

    fn secs(seconds: u64) -> Duration {
        Duration::from_secs(seconds)
    }

    fn tally(checks: &CommandChecks, name: &str) -> (u32, u32) {
        let tally = checks.tallies().get(name).copied().unwrap_or_default();
        (tally.followed, tally.not_followed)
    }

    /// fleshinachair/govee2mqtt-revived#79: Govee accepted 50%, and the strip
    /// went on reporting 81%
    #[test]
    fn a_command_that_changed_nothing_is_counted_once_the_report_has_settled() {
        let start = Instant::now();
        let mut checks = CommandChecks::default();
        checks.sent(Route::Platform, Setting::Brightness(50), start);

        // It may only be late
        assert!(checks
            .reported(Some(true), Some(81), start + secs(5))
            .is_empty());
        assert!(checks.tallies().is_empty());

        assert_eq!(
            checks.reported(Some(true), Some(81), start + secs(30)),
            vec![NotFollowed {
                wanted: Setting::Brightness(50),
                route: Route::Platform,
                reported: Setting::Brightness(81),
            }]
        );
        assert_eq!(tally(&checks, "brightness_platform"), (0, 1));

        // And not again with every report that follows
        assert!(checks
            .reported(Some(true), Some(81), start + secs(60))
            .is_empty());
        assert_eq!(tally(&checks, "brightness_platform"), (0, 1));
    }

    #[test]
    fn a_command_that_worked_is_counted_at_the_first_report_that_agrees() {
        let start = Instant::now();
        let mut checks = CommandChecks::default();
        checks.sent(Route::Lan, Setting::Power(true), start);
        checks.sent(Route::Iot, Setting::Brightness(50), start);

        // A conversion may be a step or two out
        assert!(checks
            .reported(Some(true), Some(52), start + secs(1))
            .is_empty());
        assert_eq!(tally(&checks, "power_lan"), (1, 0));
        assert_eq!(tally(&checks, "brightness_iot"), (1, 0));

        // What happens later is not about these commands
        assert!(checks
            .reported(Some(false), Some(10), start + secs(60))
            .is_empty());
        assert_eq!(tally(&checks, "power_lan"), (1, 0));
    }

    #[test]
    fn a_command_is_not_judged_by_what_it_does_not_explain() {
        let start = Instant::now();
        let later = start + secs(30);
        let brightness = Setting::Brightness(50);
        let mut checks = CommandChecks::default();

        // Off since
        checks.sent(Route::Lan, brightness, start);
        assert!(checks.reported(Some(false), Some(20), later).is_empty());
        // Told to go off
        checks.sent(Route::Lan, brightness, start);
        checks.sent(Route::Lan, Setting::Power(false), start);
        assert!(checks.reported(None, Some(20), later).is_empty());
        // A scene since
        checks.sent(Route::Lan, brightness, start);
        checks.forget_brightness();
        assert!(checks.reported(None, Some(20), later).is_empty());
        // Too long ago
        checks.sent(Route::Lan, brightness, start);
        assert!(checks
            .reported(None, Some(20), start + secs(21 * 60))
            .is_empty());
        // A report without a brightness decides nothing
        checks.sent(Route::Lan, brightness, start);
        assert!(checks.reported(None, None, later).is_empty());

        assert_eq!(tally(&checks, "brightness_lan"), (0, 0));

        // A later command takes the place of an earlier one
        checks.sent(Route::Lan, Setting::Brightness(80), later);
        assert!(checks.reported(None, Some(80), later + secs(30)).is_empty());
        assert_eq!(tally(&checks, "brightness_lan"), (1, 0));
    }
}
