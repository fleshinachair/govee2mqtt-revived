//! The user's own effects, for the "My effects" page: what a Tap-to-Run of the
//! Govee app sends to a light, such as a DIY scene, kept under a name
//! (fleshinachair/govee2mqtt-revived#103). The light then plays it without
//! Govee's cloud. They have a file of their own, next to the cache: Purge
//! Caches must not remove them.

use crate::ble::{Base64HexBytes, LightModeReport};
use crate::hass_mqtt::light::NO_EFFECT;
use crate::lamp_painting::VIBRANT_EFFECT;
use crate::scene_colours::{Rgb, SceneColours};
use crate::service::state::StateHandle;
use crate::undoc_api::{OneClickComponent, OneClickIotRuleEntry};
use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::Value as JsonValue;
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

const LONGEST_NAME: usize = 60;
/// Far more than any known effect has
const MOST_FRAMES: usize = 250;
const MOST_EFFECTS: usize = 250;
const LOOK_TIME: Duration = Duration::from_secs(15);

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct OwnEffect {
    /// Offered for every light of this model
    pub model: String,
    pub name: String,
    /// The packets in hex, in the order in which they are sent
    pub frames: Vec<String>,
}

#[derive(Serialize, Deserialize, Default)]
struct Saved {
    effects: Vec<JsonValue>,
}

/// An effect that one of the saved Tap-to-Runs holds
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct FoundEffect {
    /// Stands for the model and the packets
    pub id: String,
    pub model: String,
    /// What the app calls it
    pub name: String,
    pub shortcuts: Vec<String>,
    /// The names of the lights that the Tap-to-Runs send it to
    pub lights: Vec<String>,
    /// Whether the bridge has a light of this model that it can send it to
    pub usable: bool,
    /// The name under which it has been saved
    pub saved_as: Option<String>,
    #[serde(skip)]
    frames: Vec<String>,
}

#[derive(Default)]
pub struct OwnEffects {
    store: Mutex<Store>,
    /// Goes up when an effect is saved or removed
    revision: AtomicU64,
}

#[derive(Default)]
struct Store {
    effects: Vec<OwnEffect>,
    /// `None` if they cannot be kept
    file: Option<PathBuf>,
    /// What was found last
    found: Vec<FoundEffect>,
}

/// What the `a3` packets of an effect hold
struct Upload {
    data: Vec<u8>,
    /// The packet that each byte is in, and where
    places: Vec<(usize, usize)>,
}

fn packet(frame: &str) -> anyhow::Result<[u8; 20]> {
    let digits: String = frame.split_whitespace().collect();
    let bytes = data_encoding::HEXLOWER_PERMISSIVE
        .decode(digits.as_bytes())
        .ok()
        .and_then(|bytes| <[u8; 20]>::try_from(bytes).ok())
        .with_context(|| {
            let start: String = frame.chars().take(60).collect();
            format!("\"{start}\" is not a packet of 20 bytes in hex")
        })?;
    let sum = bytes.iter().fold(0, |sum, byte| sum ^ byte);
    anyhow::ensure!(sum == 0, "the checksum of \"{frame}\" is wrong");
    Ok(bytes)
}

fn hex(bytes: &[u8]) -> String {
    let parts: Vec<String> = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    parts.join(" ")
}

impl OwnEffect {
    /// Of the packets as `ptReal` takes them
    pub fn of_packets(model: &str, name: &str, packets: &[String]) -> anyhow::Result<Self> {
        let frames = packets
            .iter()
            .map(|packet| {
                let bytes = data_encoding::BASE64.decode(packet.as_bytes())?;
                Ok(hex(&bytes))
            })
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            model: model.to_string(),
            name: name.to_string(),
            frames,
        })
    }

    fn checked(self) -> anyhow::Result<Self> {
        let name = self.name.trim().to_string();
        anyhow::ensure!(!name.is_empty(), "the effect needs a name");
        anyhow::ensure!(
            name.chars().count() <= LONGEST_NAME && !name.chars().any(char::is_control),
            "the name is longer than {LONGEST_NAME} characters, or has more than one line"
        );
        let is_taken = [NO_EFFECT, VIBRANT_EFFECT]
            .iter()
            .any(|taken| taken.eq_ignore_ascii_case(&name));
        anyhow::ensure!(
            !is_taken && !name.starts_with("Music: "),
            "\"{name}\" stands for something else. Please choose another name"
        );
        let model = self.model.trim().to_uppercase();
        anyhow::ensure!(
            !model.is_empty() && model.chars().all(|c| c.is_ascii_alphanumeric()),
            "\"{model}\" is not a model"
        );
        anyhow::ensure!(
            (1..=MOST_FRAMES).contains(&self.frames.len()),
            "an effect has 1 to {MOST_FRAMES} packets, not {}",
            self.frames.len()
        );
        let frames = self
            .frames
            .iter()
            .map(|frame| Ok(hex(&packet(frame)?)))
            .collect::<anyhow::Result<_>>()?;
        Ok(Self {
            model,
            name,
            frames,
        })
    }

    /// One that somebody else has shared. It may do no more than choose what
    /// the light shows: a stranger's packet could change a setting.
    pub fn from_shared_text(text: &str) -> anyhow::Result<Self> {
        let json = text
            .find('{')
            .zip(text.rfind('}'))
            .and_then(|(start, end)| text.get(start..=end))
            .context("there is no effect in this text")?;
        let effect = serde_json::from_str::<Self>(json)
            .context("this is not the text of an effect")?
            .checked()?;
        for frame in &effect.frames {
            anyhow::ensure!(
                matches!(packet(frame)?, [0xa1 | 0xa3, ..] | [0x33, 0x05, ..]),
                "\"{frame}\" does something else than choose an effect, so it is not taken over"
            );
        }
        Ok(effect)
    }

    /// As `ptReal` takes them
    pub fn packets(&self) -> anyhow::Result<Vec<String>> {
        self.frames
            .iter()
            .map(|frame| Ok(data_encoding::BASE64.encode(&packet(frame)?)))
            .collect()
    }

    /// What the light is expected to report while it plays this
    pub fn expected_report(&self) -> Option<LightModeReport> {
        let mut mode = self.frames.iter().rev().find_map(|frame| {
            let bytes = packet(frame).ok()?;
            matches!(bytes, [0x33, 0x05, ..]).then_some(bytes)
        })?;
        mode[0] = 0xaa;
        Base64HexBytes::with_bytes(mode[..19].to_vec()).light_mode_report(&self.model)
    }

    /// `None` if there is no whole upload, or more than one
    fn upload(&self) -> Option<Upload> {
        let mut data = vec![];
        let mut places = vec![];
        let mut lines = 0usize;
        let mut count = 0usize;
        for (nth, frame) in self.frames.iter().enumerate() {
            let bytes = packet(frame).ok()?;
            let start = match bytes {
                [0xa3, 0x00, 0x01, total, ..] if lines == 0 => {
                    count = usize::from(total);
                    4
                }
                [0xa3, line, ..] if lines > 0 => {
                    let expected = if lines + 1 == count { 0xff } else { lines };
                    if usize::from(line) != expected {
                        return None;
                    }
                    2
                }
                [0xa3, ..] => return None,
                _ => continue,
            };
            lines += 1;
            // The last byte is the checksum
            for (at, byte) in bytes.iter().enumerate().take(19).skip(start) {
                data.push(*byte);
                places.push((nth, at));
            }
        }
        (lines > 0 && lines == count).then_some(Upload { data, places })
    }

    /// Each of its colours once. Empty if it is laid out in a way that is not
    /// understood.
    pub fn colours(&self) -> Vec<Rgb> {
        self.upload()
            .and_then(|upload| SceneColours::of_upload(upload.data))
            .map(|colours| colours.distinct())
            .unwrap_or_default()
    }

    /// The same effect with each of its `colours` replaced by the one at the
    /// same position in `wanted`
    pub fn in_colours(&self, wanted: &[Rgb]) -> anyhow::Result<Self> {
        let (colours, places) = self
            .upload()
            .and_then(|upload| Some((SceneColours::of_upload(upload.data)?, upload.places)))
            .with_context(|| format!("the colors of {} cannot be changed", self.name))?;
        let mut packets = self
            .frames
            .iter()
            .map(|frame| packet(frame))
            .collect::<anyhow::Result<Vec<_>>>()?;
        for (byte, (nth, at)) in colours.replaced(wanted)?.into_iter().zip(places) {
            if let Some(place) = packets.get_mut(nth).and_then(|bytes| bytes.get_mut(at)) {
                *place = byte;
            }
        }
        let frames = packets
            .iter_mut()
            .map(|bytes| {
                let [data @ .., sum] = bytes;
                *sum = data.iter().fold(0, |sum, byte| sum ^ byte);
                hex(bytes)
            })
            .collect();
        Ok(Self {
            frames,
            ..self.clone()
        })
    }

    fn is_called(&self, model: &str, name: &str) -> bool {
        self.model.eq_ignore_ascii_case(model) && self.name == name
    }
}

impl OwnEffects {
    fn lock(&self) -> MutexGuard<'_, Store> {
        self.store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Reads the effects that were saved earlier, and keeps them in `file` from
    /// now on. A file that makes no sense is put aside.
    pub fn load(&self, file: PathBuf) {
        let text = match std::fs::read_to_string(&file) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                self.lock().file = Some(file);
                return;
            }
            // Saving would replace it
            Err(err) => {
                log::error!("Your own effects are not available: reading {file:?}: {err:#}");
                return;
            }
        };
        let saved: Saved = match serde_json::from_str(&text) {
            Ok(saved) => saved,
            Err(err) => {
                let aside = file.with_extension("unreadable");
                log::error!(
                    "Your own effects in {file:?} cannot be read: {err:#}. Moving it to {aside:?}"
                );
                if let Err(err) = std::fs::rename(&file, &aside) {
                    log::error!("Moving {file:?}: {err:#}. No effects can be saved");
                    return;
                }
                Saved::default()
            }
        };
        let mut effects = vec![];
        for effect in saved.effects {
            match serde_json::from_value::<OwnEffect>(effect)
                .map_err(anyhow::Error::from)
                .and_then(OwnEffect::checked)
            {
                Ok(effect) => effects.push(effect),
                Err(err) => log::error!("Leaving out an effect of your own: {err:#}"),
            }
        }
        let mut store = self.lock();
        store.effects = effects;
        store.file = Some(file);
    }

    pub fn all(&self) -> Vec<OwnEffect> {
        self.lock().effects.clone()
    }

    pub fn names_for(&self, model: &str) -> Vec<String> {
        self.lock()
            .effects
            .iter()
            .filter(|effect| effect.model.eq_ignore_ascii_case(model))
            .map(|effect| effect.name.clone())
            .collect()
    }

    pub fn get(&self, model: &str, name: &str) -> Option<OwnEffect> {
        self.lock()
            .effects
            .iter()
            .find(|effect| effect.is_called(model, name))
            .cloned()
    }

    /// Replaces one of the same name
    pub fn save(&self, effect: OwnEffect) -> anyhow::Result<OwnEffect> {
        let effect = effect.checked()?;
        let mut store = self.lock();
        let mut effects = store.effects.clone();
        effects.retain(|other| !other.is_called(&effect.model, &effect.name));
        anyhow::ensure!(
            effects.len() < MOST_EFFECTS,
            "there is no room for more than {MOST_EFFECTS} effects"
        );
        effects.push(effect.clone());
        effects.sort_by_key(|effect| (effect.model.clone(), effect.name.to_lowercase()));
        store.replace(effects)?;
        self.revision.fetch_add(1, Ordering::Relaxed);
        Ok(effect)
    }

    /// False if there is none
    pub fn remove(&self, model: &str, name: &str) -> anyhow::Result<bool> {
        let mut store = self.lock();
        let mut effects = store.effects.clone();
        effects.retain(|effect| !effect.is_called(model, name));
        if effects.len() == store.effects.len() {
            return Ok(false);
        }
        store.replace(effects)?;
        self.revision.fetch_add(1, Ordering::Relaxed);
        Ok(true)
    }

    pub fn revision(&self) -> u64 {
        self.revision.load(Ordering::Relaxed)
    }

    /// Saves one that `look` has found, under the name that the user wants
    pub fn save_found(&self, id: &str, name: &str) -> anyhow::Result<OwnEffect> {
        let found = self.lock().found.iter().find(|one| one.id == id).cloned();
        let found = found.context("please look for effects again")?;
        self.save(OwnEffect {
            model: found.model,
            name: name.to_string(),
            frames: found.frames,
        })
    }
}

impl Store {
    fn replace(&mut self, effects: Vec<OwnEffect>) -> anyhow::Result<()> {
        let file = self
            .file
            .as_deref()
            .context("effects cannot be saved. The log of Govee2MQTT says why")?;
        write(file, &effects).with_context(|| format!("saving the effects in {file:?}"))?;
        self.effects = effects;
        Ok(())
    }
}

/// Leaves the earlier file whole if it fails halfway
fn write(file: &Path, effects: &[OwnEffect]) -> anyhow::Result<()> {
    let saved = Saved {
        effects: effects
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<_, _>>()?,
    };
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let new = file.with_extension("new");
    std::fs::write(&new, serde_json::to_vec_pretty(&saved)?)?;
    std::fs::rename(&new, file)?;
    Ok(())
}

/// Reads the Tap-to-Runs that are saved in the Govee app right now, and returns
/// the effects that they hold
pub async fn look(state: &StateHandle) -> anyhow::Result<Vec<FoundEffect>> {
    let client = state.get_undoc_client().await.context(
        "This needs your Govee account's email and password in the settings of Govee2MQTT",
    )?;
    let groups = tokio::time::timeout(LOOK_TIME, client.latest_one_clicks())
        .await
        .context("Govee took too long to answer")??;
    let mut found = effects_in(&groups);
    let devices = state.devices().await;
    let own = state.own_effects();
    let saved = own.all();
    for effect in &mut found {
        effect.usable = devices.iter().any(|device| {
            device.takes_own_effects() && device.sku.eq_ignore_ascii_case(&effect.model)
        });
        effect.saved_as = saved
            .iter()
            .find(|one| one.model == effect.model && one.frames == effect.frames)
            .map(|one| one.name.clone());
    }
    own.lock().found.clone_from(&found);
    Ok(found)
}

/// One entry for each thing that the shortcuts have a model show, however many
/// lights or shortcuts there are for it
fn effects_in(groups: &[OneClickComponent]) -> Vec<FoundEffect> {
    let mut result: Vec<FoundEffect> = vec![];
    for shortcut in groups.iter().flat_map(|group| &group.one_clicks) {
        for rule in &shortcut.iot_rules {
            let Some(model) = rule.device_obj.sku.as_deref().map(str::to_uppercase) else {
                continue;
            };
            let steps: Vec<_> = rule
                .rule
                .iter()
                .filter_map(|step| Some((step, frames_of(step)?)))
                .collect();
            let name = match steps.as_slice() {
                [] => continue,
                [(step, _)] => name_of(step).unwrap_or(&shortcut.name),
                _ => &shortcut.name,
            };
            let frames: Vec<String> = steps
                .iter()
                .flat_map(|(_, frames)| frames.clone())
                .collect();
            let id = id_of(&model, &frames);
            let light = rule.device_obj.name.clone().unwrap_or_default();
            let at = match result.iter().position(|found| found.id == id) {
                Some(at) => at,
                None => {
                    result.push(FoundEffect {
                        id,
                        model,
                        name: name.trim().to_string(),
                        shortcuts: vec![],
                        lights: vec![],
                        usable: false,
                        saved_as: None,
                        frames,
                    });
                    result.len() - 1
                }
            };
            let found = &mut result[at];
            for (list, entry) in [
                (&mut found.lights, light),
                (&mut found.shortcuts, shortcut.name.clone()),
            ] {
                if !entry.is_empty() && !list.contains(&entry) {
                    list.push(entry);
                }
            }
        }
    }
    result
}

/// The packets of a step that sends any. One that cannot be read spoils it.
fn frames_of(step: &OneClickIotRuleEntry) -> Option<Vec<String>> {
    let msg = step.iot_msg.get("msg")?;
    if msg.get("cmd")?.as_str()? != "ptReal" {
        return None;
    }
    let frames: Vec<String> = msg
        .pointer("/data/command")?
        .as_array()?
        .iter()
        .map(|frame| {
            let bytes = data_encoding::BASE64.decode(frame.as_str()?.as_bytes());
            let frame = hex(&bytes.ok()?);
            packet(&frame).ok().map(|_| frame)
        })
        .collect::<Option<_>>()?;
    (1..=MOST_FRAMES).contains(&frames.len()).then_some(frames)
}

fn name_of(step: &OneClickIotRuleEntry) -> Option<&str> {
    ["diyName", "scenesStr", "name"]
        .iter()
        .filter_map(|key| step.cmd_val.get(key)?.as_str())
        .find(|name| !name.trim().is_empty())
}

fn id_of(model: &str, frames: &[String]) -> String {
    let mut hasher = DefaultHasher::new();
    (model, frames).hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use crate::undoc_api::OneClickResponse;
    use serde_json::json;

    /// A DIY scene of an H619A, recorded and played by crameyg
    /// (fleshinachair/govee2mqtt-revived#103)
    pub(crate) const STRIPES: [&str; 3] = [
        "a3 00 01 02 02 01 1d a0 00 00 0a 10 01 ff ff 00 00 00 00 05",
        "a3 ff 02 00 00 02 ff 00 00 00 ff 00 00 00 00 00 00 00 00 5c",
        "33 05 04 92 01 00 00 00 00 00 00 00 00 00 00 00 00 00 00 a1",
    ];

    pub(crate) fn stripes(name: &str) -> OwnEffect {
        OwnEffect {
            model: "H619A".to_string(),
            name: name.to_string(),
            frames: STRIPES.map(str::to_string).to_vec(),
        }
    }

    /// An empty place to keep effects, for one test
    pub(crate) fn place(test: &str) -> PathBuf {
        let folder =
            std::env::temp_dir().join(format!("g2m-effects-{}-{test}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        folder.join("effects.json")
    }

    fn sample() -> Vec<OneClickComponent> {
        let response: OneClickResponse =
            crate::platform_api::from_json(include_str!("../../test-data/undoc-one-click.json"))
                .unwrap();
        response.data.components
    }

    #[test]
    fn a_scene_in_a_shortcut_is_found() {
        let found = effects_in(&sample());
        let sunrise = found.iter().find(|one| one.name == "Sunrise").unwrap();
        assert_eq!(sunrise.model, "H6072");
        assert_eq!(sunrise.shortcuts, ["woot"]);
        assert_eq!(sunrise.lights, ["Study Floor Lamp 1"]);
        assert_eq!(sunrise.frames.len(), 9);
        assert_eq!(
            sunrise.frames[8],
            "33 05 04 33 08 00 00 00 00 00 00 00 00 00 00 00 00 00 00 09"
        );
    }

    #[test]
    fn a_diy_scene_for_several_lights_is_found_once() {
        let mut groups = sample();
        let group = groups
            .iter_mut()
            .find(|group| !group.one_clicks.is_empty())
            .unwrap();
        group.one_clicks.truncate(1);
        let shortcut = &mut group.one_clicks[0];
        shortcut.iot_rules.truncate(1);
        let rule = &mut shortcut.iot_rules[0];
        rule.device_obj.sku = Some("H619A".to_string());
        let step = rule.rule.last_mut().unwrap();
        step.cmd_val = json!({"diyName": "Stripes", "effectId": 1, "image": "x", "name": "x"});
        let command = stripes("x").packets().unwrap();
        step.iot_msg = json!({"msg": {"cmd": "ptReal", "data": {"command": command}}});
        let mut second = shortcut.iot_rules[0].clone();
        second.device_obj.name = Some("Porch".to_string());
        shortcut.iot_rules.push(second);

        let name = |found: &[FoundEffect]| {
            let all: Vec<_> = found.iter().filter(|one| one.model == "H619A").collect();
            assert_eq!(all.len(), 1, "{all:?}");
            assert_eq!(all[0].frames, STRIPES);
            (all[0].name.clone(), all[0].lights.clone())
        };
        let lights = vec!["Study Floor Lamp 1".to_string(), "Porch".to_string()];
        assert_eq!(
            name(&effects_in(&groups)),
            ("Stripes".to_string(), lights.clone())
        );

        // Without a name of its own it gets that of the shortcut
        let one_clicks = |groups: &mut Vec<OneClickComponent>, command: JsonValue| {
            for shortcut in groups.iter_mut().flat_map(|group| &mut group.one_clicks) {
                for step in shortcut
                    .iot_rules
                    .iter_mut()
                    .flat_map(|rule| &mut rule.rule)
                {
                    step.cmd_val = json!({});
                    if step.iot_msg["msg"]["cmd"] == "ptReal" {
                        step.iot_msg["msg"]["data"]["command"] = command.clone();
                    }
                }
            }
        };
        one_clicks(&mut groups, json!(command));
        assert_eq!(name(&effects_in(&groups)), ("woot".to_string(), lights));

        // Packets that make no sense
        for command in [
            json!([]),
            json!(null),
            json!(["MwUE"]),
            json!([command[0], 5]),
        ] {
            one_clicks(&mut groups, command.clone());
            let found = effects_in(&groups);
            assert!(!found.iter().any(|one| one.model == "H619A"), "{command}");
        }
    }

    #[test]
    fn a_saved_effect_gets_other_colours() {
        let diy = stripes("Stripes");
        let (red, green, blue) = ([0xff, 0, 0], [0, 0xff, 0], [0, 0, 0xff]);
        assert_eq!(diy.colours(), [red, green]);
        assert_eq!(diy.in_colours(&[red, green]).unwrap(), diy);
        let changed = diy.in_colours(&[blue, green]).unwrap();
        assert_eq!(changed.colours(), [blue, green]);
        assert_eq!(
            changed.frames,
            [
                STRIPES[0],
                "a3 ff 02 00 00 02 00 00 ff 00 ff 00 00 00 00 00 00 00 00 5c",
                STRIPES[2],
            ]
        );
        assert!(diy.in_colours(&[blue]).is_err());

        // Any effect of the library, as each kind of model is sent it
        use crate::scene_speed::tests::{DUSK_PARAM, H16B0_FIRE_PARAM, RIVER_PARAM};
        for (model, param) in [
            ("H61F2", RIVER_PARAM),
            ("H16B0", H16B0_FIRE_PARAM),
            ("H60B0", DUSK_PARAM),
        ] {
            let entry = crate::service::scene_versions::test::river(param);
            let packets = crate::lan_api::scene_effect_packets(model, &entry).unwrap();
            let effect = OwnEffect::of_packets(model, "x", &packets).unwrap();
            let in_library = SceneColours::of(param).unwrap();
            let mut wanted = in_library.distinct();
            assert_eq!(effect.colours(), wanted, "{model}");
            wanted[0] = [1, 2, 3];
            let mut entry = entry;
            entry.scence_param =
                data_encoding::BASE64.encode(&in_library.replaced(&wanted).unwrap());
            let packets = crate::lan_api::scene_effect_packets(model, &entry).unwrap();
            let changed = effect.in_colours(&wanted).unwrap();
            assert_eq!(changed.packets().unwrap(), packets, "{model}");
        }

        // No upload, half of one, and two
        for frames in [
            vec![STRIPES[2]],
            vec![STRIPES[0], STRIPES[2]],
            vec![STRIPES[1], STRIPES[2]],
            vec![STRIPES[0], STRIPES[1], STRIPES[0], STRIPES[1]],
        ] {
            let odd = OwnEffect {
                frames: frames.iter().map(|frame| frame.to_string()).collect(),
                ..diy.clone()
            };
            assert!(odd.colours().is_empty(), "{frames:?}");
            assert!(odd.in_colours(&[]).is_err());
        }
    }

    #[test]
    fn effects_are_kept_in_the_file() {
        let file = place("kept");
        let own = OwnEffects::default();
        assert!(own.save(stripes("Too early")).is_err());
        own.load(file.clone());
        assert_eq!(own.all(), []);

        own.save(stripes("  Stripes ")).unwrap();
        own.save(stripes("another")).unwrap();
        // The same name again replaces it
        let mut changed = stripes("Stripes");
        changed.frames.remove(0);
        own.save(changed.clone()).unwrap();

        let again = OwnEffects::default();
        again.load(file.clone());
        assert_eq!(again.names_for("h619a"), ["another", "Stripes"]);
        assert_eq!(again.get("H619A", "Stripes"), Some(changed));
        assert!(again.names_for("H619C").is_empty());

        assert!(!again.remove("H619A", "stripes").unwrap());
        assert!(again.remove("H619A", "Stripes").unwrap());
        own.load(file.clone());
        assert_eq!(own.names_for("H619A"), ["another"]);

        // One bad effect does not take the others along
        let mut saved: JsonValue =
            serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
        let effects = saved["effects"].as_array_mut().unwrap();
        effects.insert(
            0,
            json!({"model": "H619A", "name": "Broken", "frames": ["33"]}),
        );
        effects.insert(0, json!("nonsense"));
        std::fs::write(&file, saved.to_string()).unwrap();
        own.load(file.clone());
        assert_eq!(own.names_for("H619A"), ["another"]);

        // A file that is no such file is put aside, not overwritten
        std::fs::write(&file, "{oops").unwrap();
        let own = OwnEffects::default();
        own.load(file.clone());
        own.save(stripes("New")).unwrap();
        let aside = file.with_extension("unreadable");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "{oops");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn only_a_whole_effect_with_a_name_is_saved() {
        let refused = |effect: OwnEffect| format!("{:#}", effect.checked().unwrap_err());
        for name in ["", "  ", "none", "Vibrant", "Music: Mine", "a\nb"] {
            refused(stripes(name));
        }
        refused(stripes(&"x".repeat(LONGEST_NAME + 1)));
        // Counted in letters, not in bytes
        assert!(stripes(&"é".repeat(LONGEST_NAME)).checked().is_ok());

        for frames in [
            vec![],
            vec!["33 05".to_string()],
            vec![STRIPES[2].replace("a1", "a2")],
            vec!["zz".repeat(20)],
            vec![STRIPES[0].to_string(); MOST_FRAMES + 1],
        ] {
            refused(OwnEffect {
                frames,
                ..stripes("Stripes")
            });
        }
        refused(OwnEffect {
            model: "../x".to_string(),
            ..stripes("Stripes")
        });
    }

    #[test]
    fn a_shared_effect_can_only_choose_what_the_light_shows() {
        let text = |effect: &OwnEffect| {
            let json = serde_json::to_string_pretty(effect).unwrap();
            format!("My stripes:\n```json\n{json}\n```\n")
        };
        let effect = stripes("Stripes");
        assert_eq!(OwnEffect::from_shared_text(&text(&effect)).unwrap(), effect);

        for start in [&[0x33, 0x01, 0x01][..], &[0x33, 0xa5, 0x01], &[0xaa, 0x05]] {
            let bytes = Base64HexBytes::with_bytes(start.to_vec());
            let mut other = effect.clone();
            other.frames.push(hex(bytes.as_bytes()));
            assert!(other.clone().checked().is_ok());
            assert!(OwnEffect::from_shared_text(&text(&other)).is_err());
        }
        for text in ["", "}{", "{}", "é{", "[1]"] {
            assert!(OwnEffect::from_shared_text(text).is_err(), "{text}");
        }
    }

    #[test]
    fn what_the_light_will_report_is_known() {
        let report = stripes("x").expected_report();
        assert_eq!(report, Some(LightModeReport::Scene(0x0192)));
        let mut upload = stripes("x");
        upload.frames.pop();
        assert_eq!(upload.expected_report(), None);
    }
}
