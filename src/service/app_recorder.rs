//! Records what a device reports to the Govee account while its owner changes
//! something in the Govee app, for the "Learn from the Govee app" page. What
//! is recorded is meant for a public issue: text is replaced unless it is known
//! not to say anything about the user.

use crate::service::device::Device;
use crate::service::diagnostics::{is_label, version_number, TEXT};
use crate::service::state::StateHandle;
use crate::undoc_api::OneClickComponent;
use crate::version_info::govee_version;
use serde::Serialize;
use serde_json::{json, Map, Value as JsonValue};
use std::collections::BTreeMap;
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// A forgotten recording ends by itself
const LONGEST: Duration = Duration::from_secs(600);
const MOST_MESSAGES: usize = 200;
/// A device that has not said how it is by then will hardly do so
const SILENT_AFTER: Duration = Duration::from_secs(12);
/// How long the last status may take to arrive
const ANSWER_TIME: Duration = Duration::from_secs(4);
const SHORTCUTS_TIME: Duration = Duration::from_secs(10);

/// Left out altogether: they name the device or the user, or change each time
const DROPPED: [&str; 8] = [
    "accountTopic",
    "bleAddress",
    "bleName",
    "device",
    "deviceName",
    "sku",
    "topic",
    "transaction",
];
/// The same in every message of a device, so they are kept once
const FACTS: [&str; 7] = [
    "hardVersion",
    "pactCode",
    "pactType",
    "proType",
    "softVersion",
    "wifiHardVersion",
    "wifiSoftVersion",
];
/// Keys whose text is one of Govee's own words
const WORDS: [&str; 3] = ["cmd", "op", "type"];

/// The latest recording. There is one at a time.
#[derive(Default)]
pub struct AppRecorder(Mutex<Option<Recording>>);

struct Recording {
    device: String,
    sku: String,
    started: Instant,
    ended: Option<Instant>,
    facts: BTreeMap<String, JsonValue>,
    messages: Vec<Message>,
    left_out: usize,
    statuses: usize,
    /// What the saved shortcuts had for the device at the start
    shortcuts: Option<Vec<JsonValue>>,
    new_shortcuts: Option<Vec<JsonValue>>,
}

#[derive(Serialize, Debug, Clone, PartialEq)]
struct Message {
    /// Since the start of the recording
    second: u64,
    /// How often it came in a row
    times: usize,
    message: JsonValue,
}

/// For the page. Only `report` is meant to be shared.
#[derive(Serialize, Debug)]
pub struct View {
    device: String,
    running: bool,
    seconds_left: u64,
    /// The device has said how it is, so the change can be made now
    ready: bool,
    /// It should have by now
    silent: bool,
    report: Report,
}

#[derive(Serialize, Debug)]
struct Report {
    version: &'static str,
    model: String,
    facts: BTreeMap<String, JsonValue>,
    /// None unless there are two statuses to compare
    changed: Option<Changes>,
    /// None if they could not be read
    new_shortcuts: Option<Vec<JsonValue>>,
    messages: Vec<Message>,
    messages_left_out: usize,
}

/// How the last status differs from the first
#[derive(Serialize, Debug, Default, PartialEq)]
struct Changes {
    state: BTreeMap<String, Change>,
    frames_gone: Vec<JsonValue>,
    frames_new: Vec<JsonValue>,
}

#[derive(Serialize, Debug, PartialEq)]
struct Change {
    was: JsonValue,
    is: JsonValue,
}

impl AppRecorder {
    fn lock(&self) -> MutexGuard<'_, Option<Recording>> {
        // A panic elsewhere must not stop the reports of the devices
        self.0
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub(crate) fn begin(&self, device: &Device, shortcuts: Option<Vec<JsonValue>>) {
        *self.lock() = Some(Recording {
            device: device.id.clone(),
            sku: device.sku.clone(),
            started: Instant::now(),
            ended: None,
            facts: BTreeMap::new(),
            messages: vec![],
            left_out: 0,
            statuses: 0,
            shortcuts,
            new_shortcuts: None,
        });
    }

    fn forget(&self) {
        *self.lock() = None;
    }

    /// Takes a message from the Govee account, if it is from the device that is
    /// being recorded
    pub fn note(&self, payload: &[u8]) {
        let mut recording = self.lock();
        let Some(recording) = recording
            .as_mut()
            .filter(|recording| recording.is_running(Instant::now()))
        else {
            return;
        };
        let Ok(JsonValue::Object(message)) = serde_json::from_slice(payload) else {
            return;
        };
        let from = message
            .get("device")
            .or_else(|| message.get("state")?.get("device"))
            .and_then(JsonValue::as_str);
        if from.is_some_and(|id| id.eq_ignore_ascii_case(&recording.device)) {
            recording.add(message);
        }
    }

    /// The device that is being recorded, and how many statuses it has sent
    fn running(&self) -> Option<(String, usize)> {
        self.lock()
            .as_ref()
            .filter(|recording| recording.is_running(Instant::now()))
            .map(|recording| (recording.device.clone(), recording.statuses))
    }

    fn end(&self, shortcuts: Option<Vec<JsonValue>>) {
        if let Some(recording) = self.lock().as_mut() {
            recording.ended.get_or_insert_with(Instant::now);
            recording.new_shortcuts = match (&recording.shortcuts, shortcuts) {
                (Some(before), Some(now)) => Some(without(now, before)),
                _ => None,
            };
        }
    }

    pub fn view(&self) -> Option<View> {
        let now = Instant::now();
        self.lock().as_ref().map(|recording| recording.view(now))
    }
}

impl Recording {
    fn is_running(&self, now: Instant) -> bool {
        self.ended.is_none() && now.saturating_duration_since(self.started) < LONGEST
    }

    fn add(&mut self, message: Map<String, JsonValue>) {
        let id = id_bytes(&self.device);
        let mut kept = Map::new();
        for (key, value) in message {
            if FACTS.contains(&key.as_str()) {
                let fact = match &value {
                    JsonValue::String(text) => json!(version_number(text)),
                    other => clean(&key, other, &id),
                };
                self.facts.entry(key).or_insert(fact);
            } else {
                kept.insert(key, value);
            }
        }
        let message = clean("", &JsonValue::Object(kept), &id);
        if is_status(&message) {
            self.statuses += 1;
        }
        let is_full = self.messages.len() >= MOST_MESSAGES;
        match self.messages.last_mut() {
            Some(last) if last.message == message => last.times += 1,
            _ if is_full => self.left_out += 1,
            _ => self.messages.push(Message {
                second: self.started.elapsed().as_secs(),
                times: 1,
                message,
            }),
        }
    }

    fn changed(&self) -> Option<Changes> {
        if self.statuses < 2 {
            return None;
        }
        let mut statuses = self
            .messages
            .iter()
            .map(|message| &message.message)
            .filter(|message| is_status(message));
        let first = statuses.next()?;
        Some(compare(first, statuses.next_back().unwrap_or(first)))
    }

    fn view(&self, now: Instant) -> View {
        let left = LONGEST.saturating_sub(now.saturating_duration_since(self.started));
        View {
            device: self.device.clone(),
            running: self.is_running(now),
            seconds_left: left.as_secs(),
            ready: self.statuses > 0,
            silent: self.statuses == 0 && LONGEST - left >= SILENT_AFTER,
            report: Report {
                version: govee_version(),
                model: if is_label(&self.sku) {
                    self.sku.clone()
                } else {
                    TEXT.to_string()
                },
                facts: self.facts.clone(),
                changed: self.changed(),
                new_shortcuts: self.new_shortcuts.clone(),
                messages: self.messages.clone(),
                messages_left_out: self.left_out,
            },
        }
    }
}

/// Starts to record. False if the device cannot be asked for its status through
/// the Govee account: nothing would come of it.
pub async fn start(state: &StateHandle, device: &Device) -> anyhow::Result<bool> {
    let shortcuts = saved_shortcuts(state, &device.id).await;
    let recorder = state.app_recorder();
    recorder.begin(device, shortcuts);
    let asked = state.poll_iot_api(device).await;
    if matches!(asked, Ok(true)) {
        log::info!("Recording what {device} reports to the Govee account");
    } else {
        recorder.forget();
    }
    asked
}

/// Asks for a last status, to compare with the first, and ends the recording
pub async fn stop(state: &StateHandle) -> anyhow::Result<()> {
    let recorder = state.app_recorder();
    let Some((id, seen)) = recorder.running() else {
        return Ok(());
    };
    if let Some(device) = state.device_by_id(&id).await {
        if state.poll_iot_api(&device).await? {
            let give_up = Instant::now() + ANSWER_TIME;
            while Instant::now() < give_up
                && recorder.running().is_some_and(|(_, count)| count == seen)
            {
                tokio::time::sleep(Duration::from_millis(100)).await;
            }
        }
    }
    recorder.end(saved_shortcuts(state, &id).await);
    Ok(())
}

/// What the Tap-to-Run shortcuts that are saved right now do with a device
async fn saved_shortcuts(state: &StateHandle, id: &str) -> Option<Vec<JsonValue>> {
    let client = state.get_undoc_client().await?;
    match tokio::time::timeout(SHORTCUTS_TIME, client.latest_one_clicks()).await {
        Ok(Ok(groups)) => Some(shortcuts_for(&groups, id)),
        Ok(Err(err)) => {
            log::warn!("Reading the Tap-to-Run shortcuts for a recording: {err:#}");
            None
        }
        Err(_) => {
            log::warn!("Reading the Tap-to-Run shortcuts for a recording took too long");
            None
        }
    }
}

/// One entry for each shortcut that does something with the device, without its
/// name. `bluetooth` has what the app would send from nearby, which is there
/// for some actions that have no `wifi` message.
fn shortcuts_for(groups: &[OneClickComponent], id: &str) -> Vec<JsonValue> {
    let bytes = id_bytes(id);
    let mut result = vec![];
    for shortcut in groups.iter().flat_map(|group| &group.one_clicks) {
        let steps: Vec<JsonValue> = shortcut
            .iot_rules
            .iter()
            .filter(|rule| {
                let device = rule.device_obj.device.as_deref();
                device.is_some_and(|device| device.eq_ignore_ascii_case(id))
            })
            .flat_map(|rule| &rule.rule)
            .map(|step| {
                json!({
                    "type": step.cmd_type,
                    "value": clean("", &step.cmd_val, &bytes),
                    "wifi": clean("", &step.iot_msg, &bytes),
                    "bluetooth": clean("", &step.blue_msg, &bytes),
                })
            })
            .collect();
        if !steps.is_empty() {
            result.push(json!(steps));
        }
    }
    result
}

fn is_status(message: &JsonValue) -> bool {
    message["cmd"] == "status"
}

/// `items` less those in `others`, each of which takes away one
fn without(mut items: Vec<JsonValue>, others: &[JsonValue]) -> Vec<JsonValue> {
    for other in others {
        if let Some(at) = items.iter().position(|item| item == other) {
            items.remove(at);
        }
    }
    items
}

fn compare(first: &JsonValue, last: &JsonValue) -> Changes {
    let empty = Map::new();
    let was = first["state"].as_object().unwrap_or(&empty);
    let is = last["state"].as_object().unwrap_or(&empty);
    let state = was
        .keys()
        .chain(is.keys())
        .filter(|key| was.get(*key) != is.get(*key))
        .map(|key| {
            let value = |of: &Map<String, JsonValue>| of.get(key).cloned().unwrap_or_default();
            (
                key.clone(),
                Change {
                    was: value(was),
                    is: value(is),
                },
            )
        })
        .collect();

    let frames = |message: &JsonValue| -> Vec<JsonValue> {
        let op = message["op"].as_object().unwrap_or(&empty);
        op.values()
            .filter_map(JsonValue::as_array)
            .flatten()
            .cloned()
            .collect()
    };
    let (before, after) = (frames(first), frames(last));
    Changes {
        state,
        frames_gone: without(before.clone(), &after),
        frames_new: without(after, &before),
    }
}

fn id_bytes(id: &str) -> Vec<u8> {
    id.split(':')
        .filter_map(|part| u8::from_str_radix(part, 16).ok())
        .collect()
}

/// Copies numbers, switches, the shape and the packets, which are written in
/// hex. Any other text is replaced.
fn clean(key: &str, value: &JsonValue, id: &[u8]) -> JsonValue {
    match value {
        JsonValue::Null | JsonValue::Bool(_) | JsonValue::Number(_) => value.clone(),
        JsonValue::String(text) => clean_text(key, text, id),
        JsonValue::Array(items) => items.iter().map(|item| clean(key, item, id)).collect(),
        JsonValue::Object(map) => JsonValue::Object(
            map.iter()
                .filter(|(name, _)| !DROPPED.contains(&name.as_str()))
                .map(|(name, item)| {
                    let shown = if is_label(name) && !name.contains(' ') {
                        name.clone()
                    } else {
                        "<key>".to_string()
                    };
                    (shown, clean(name, item, id))
                })
                .collect(),
        ),
    }
}

fn clean_text(key: &str, text: &str, id: &[u8]) -> JsonValue {
    if text.is_empty() || (WORDS.contains(&key) && is_label(text)) {
        return json!(text);
    }
    // Numbers such as "19_0_77_40_1"
    if key == "stc" && text.chars().all(|c| c.is_ascii_digit() || c == '_') {
        return json!(text);
    }
    if text.starts_with(['{', '[']) {
        if let Ok(embedded) = serde_json::from_str::<JsonValue>(text) {
            return clean(key, &embedded, id);
        }
    }
    // A shortcut has its Bluetooth packets in one text
    let frames: Option<Vec<String>> = text.split(',').map(|part| frame(part, id)).collect();
    match frames.as_deref() {
        Some([one]) => json!(one),
        Some(many) => json!(many),
        None => json!(TEXT),
    }
}

/// A packet in hex. `xx` stands for a byte of the device's id, or of a text
/// such as the name of a network.
fn frame(text: &str, id: &[u8]) -> Option<String> {
    let bytes = data_encoding::BASE64
        .decode(text.trim().as_bytes())
        .ok()
        // All known ones have 17 bytes or more. Somebody's text can be read as
        // base64 as well, but is seldom that long.
        .filter(|bytes| bytes.len() >= 16)?;

    let mut hidden = vec![false; bytes.len()];
    let backwards: Vec<u8> = id.iter().rev().copied().collect();
    for part in id.windows(4).chain(backwards.windows(4)) {
        if part.iter().all(|byte| *byte == part[0]) {
            continue;
        }
        for at in 0..=bytes.len() - part.len() {
            if bytes[at..].starts_with(part) {
                hidden[at..at + part.len()].fill(true);
            }
        }
    }

    let is_text = |byte: &u8| byte.is_ascii_alphanumeric() || b" -_.".contains(byte);
    let mut at = 0;
    while at < bytes.len() {
        let run = bytes[at..].iter().take_while(|byte| is_text(byte)).count();
        let mut letters: Vec<u8> = bytes[at..at + run].to_vec();
        letters.retain(u8::is_ascii_alphabetic);
        letters.sort_unstable();
        letters.dedup();
        // Not a row of equal percentages, nor a version
        if run >= 6 && letters.len() >= 3 {
            hidden[at..at + run].fill(true);
        }
        at += run + 1;
    }

    let shown: Vec<String> = bytes
        .iter()
        .zip(hidden)
        .map(|(byte, hidden)| {
            if hidden {
                "xx".to_string()
            } else {
                format!("{byte:02x}")
            }
        })
        .collect();
    Some(shown.join(" "))
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::undoc_api::OneClickResponse;

    const ID: &str = "AA:BB:CC:DD:EE:FF:11:22";
    const SCENE_PUSH: &str = include_str!("../../test-data/h2800-iot-scene-push.json");
    const SCENE_STATUS: &str = include_str!("../../test-data/h2800-iot-scene-status.json");
    const STATUS: &str = include_str!("../../test-data/h2800-iot-status.json");

    fn recording(shortcuts: Option<Vec<JsonValue>>) -> AppRecorder {
        let recorder = AppRecorder::default();
        recorder.begin(&Device::new("H2800", ID), shortcuts);
        recorder
    }

    fn report(recorder: &AppRecorder) -> JsonValue {
        serde_json::to_value(recorder.view().unwrap().report).unwrap()
    }

    /// A scene picked in the app, as an H2800 reported it
    #[test]
    fn what_a_change_in_the_app_did_is_shown() {
        let recorder = recording(None);
        assert!(!recorder.view().unwrap().ready);
        recorder.note(STATUS.as_bytes());
        assert!(recorder.view().unwrap().ready);
        assert_eq!(report(&recorder)["changed"], JsonValue::Null);

        recorder.note(SCENE_PUSH.as_bytes());
        recorder.note(SCENE_STATUS.as_bytes());
        recorder.note(SCENE_STATUS.as_bytes());
        recorder.end(None);

        let view = recorder.view().unwrap();
        assert!(!view.running);
        let report = report(&recorder);
        assert_eq!(
            report["changed"]["state"]["mode"],
            json!({"was": 5, "is": 7})
        );
        assert_eq!(
            report["changed"]["frames_gone"],
            json!([
                "aa 05 15 01 0b b8 00 00 00 00 00 00 00 00 00 00 00 00 00 08",
                "aa 36 01 00 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 9c"
            ])
        );
        assert_eq!(
            report["changed"]["frames_new"],
            json!([
                "aa 05 04 19 82 00 00 00 00 00 00 00 00 00 00 00 00 00 00 30",
                "aa 11 00 1e 0f 0f 00 ff 32 00 00 00 00 00 00 00 00 00 00 68"
            ])
        );
        // Said twice, listed once
        let messages = report["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 3);
        assert_eq!(messages[2]["times"], 2);
        assert_eq!(report["facts"]["wifiSoftVersion"], "1.01.14");
        // The shortcuts were not read, which is not the same as none
        assert_eq!(report["new_shortcuts"], JsonValue::Null);

        // Nothing is added after the end
        recorder.note(STATUS.as_bytes());
        assert_eq!(recorder.view().unwrap().report.messages.len(), 3);
    }

    #[test]
    fn a_light_that_reports_the_same_has_no_changes() {
        let recorder = recording(None);
        recorder.note(STATUS.as_bytes());
        recorder.note(STATUS.as_bytes());
        let changed = recorder.view().unwrap().report.changed;
        assert_eq!(changed, Some(Changes::default()));
    }

    #[test]
    fn only_the_chosen_device_is_recorded() {
        let recorder = recording(None);
        recorder.note(br#"{"device":"11:22:33:44:55:66:77:88","cmd":"status","state":{}}"#);
        recorder.note(b"not json");
        recorder.note(br#"["an array"]"#);
        assert!(recorder.view().unwrap().report.messages.is_empty());
        // Some name the device in another place, and some send what the rest of
        // the bridge cannot read
        recorder.note(br#"{"state":{"device":"aa:bb:cc:dd:ee:ff:11:22","onOff":"odd"}}"#);
        assert_eq!(recorder.view().unwrap().report.messages.len(), 1);

        AppRecorder::default().note(STATUS.as_bytes());
    }

    #[test]
    fn a_forgotten_recording_ends() {
        let recorder = recording(None);
        let guard = recorder.lock();
        let recording = guard.as_ref().unwrap();
        let late = recording.started + LONGEST;
        assert!(recording.is_running(late - Duration::from_secs(1)));
        assert!(!recording.is_running(late));
        assert_eq!(recording.view(late).seconds_left, 0);
        assert!(recording.view(late).silent);
        assert!(!recording.view(recording.started).silent);
    }

    #[test]
    fn a_device_that_keeps_talking_does_not_fill_the_memory() {
        let recorder = recording(None);
        for n in 0..MOST_MESSAGES + 7 {
            recorder.note(format!(r#"{{"device":"{ID}","cmd":"x","n":{n}}}"#).as_bytes());
        }
        let report = recorder.view().unwrap().report;
        assert_eq!(report.messages.len(), MOST_MESSAGES);
        assert_eq!(report.messages_left_out, 7);
    }

    #[test]
    fn nothing_that_identifies_the_user_is_recorded() {
        let encode = |bytes: &[u8]| data_encoding::BASE64.encode(bytes);
        let with_id = encode(b"\xaa\x07\xaa\xbb\xcc\xdd\xee\xff\x11\x22\0\0\0\0\0\0\0\0\0\x01");
        let backwards = encode(b"\xaa\x07\x22\x11\xff\xee\xdd\xcc\0\0\0\0\0\0\0\0\0\0\0\x01");
        let network = encode(b"\xaa\x11\x01HomeNet-5\0\0\0\0\0\0\0\x01");
        let levels = encode(b"\xaa\xa5\x01dddddddd\0\0\0\0\0\0\0\0\x01");
        let recorder = recording(None);
        recorder.note(
            json!({
                "device": ID,
                "sku": "H2800",
                "cmd": "status",
                "deviceName": "PRIVATE lamp",
                "softVersion": "192.0.2.23",
                "transaction": "PRIVATE",
                "note": "PRIVATE",
                "PRIVATE key": 1,
                "msg": json!({"cmd": "pt", "accountTopic": "GA/PRIVATE", "who": "PRIVATE"}).to_string(),
                "state": {"onOff": 1, "sta": {"stc": "19_0_77_40_1", "name": "PRIVATE"}},
                "op": {"command": [with_id, backwards, network, levels, "PRIVATE", "UFJJVkFURQ=="]},
            })
            .to_string()
            .as_bytes(),
        );
        let report = report(&recorder);
        let text = report.to_string();
        for private in [
            "PRIVATE", ID, "192.0.2", "cc dd ee", "ee dd cc", "48 6f 6d", "UFJJ",
        ] {
            assert!(!text.contains(private), "{private} in {text}");
        }
        // What is needed to work something out is still there
        let message = &report["messages"][0]["message"];
        assert_eq!(message["msg"]["cmd"], "pt");
        assert_eq!(message["state"]["sta"]["stc"], "19_0_77_40_1");
        assert_eq!(
            message["op"]["command"][2],
            "aa 11 01 xx xx xx xx xx xx xx xx xx 00 00 00 00 00 00 00 01"
        );
        assert_eq!(
            message["op"]["command"][3],
            "aa a5 01 64 64 64 64 64 64 64 64 00 00 00 00 00 00 00 00 01"
        );
        assert_eq!(message["op"]["command"][4], TEXT);
    }

    /// A shortcut that was saved while recording holds the command itself
    #[test]
    fn a_new_shortcut_is_shown_without_its_name() {
        let response: OneClickResponse =
            crate::platform_api::from_json(include_str!("../../test-data/undoc-one-click.json"))
                .unwrap();
        let groups = response.data.components;
        let id = groups
            .iter()
            .flat_map(|group| &group.one_clicks)
            .flat_map(|shortcut| &shortcut.iot_rules)
            .find_map(|rule| rule.device_obj.device.clone())
            .unwrap();

        let all = shortcuts_for(&groups, &id);
        assert_eq!(all.len(), 1, "{all:?}");
        let text = json!(all).to_string();
        assert!(!text.contains(&id), "{text}");
        for private in ["transaction", "GA/", "GD/", "accountTopic"] {
            assert!(!text.contains(private), "{private} in {text}");
        }
        // Switched on, over Wi-Fi and over Bluetooth
        assert!(
            text.contains("33 01 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 00 33"),
            "{text}"
        );
        assert!(text.contains(r#""cmd":"turn""#), "{text}");

        let new_since = |before: &[JsonValue]| {
            let recorder = recording(Some(before.to_vec()));
            recorder.end(Some(all.clone()));
            recorder.view().unwrap().report.new_shortcuts
        };
        assert_eq!(new_since(&[]), Some(all.clone()));
        assert_eq!(new_since(&all), Some(vec![]));

        assert!(shortcuts_for(&groups, "11:22:33:44:55:66:77:88").is_empty());
    }
}
