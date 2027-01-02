//! Govee's scenes in other colours or at another speed, for the "My effects"
//! page. Such a version is the effect that the scene library has for the light,
//! with the bytes of its colours and speed replaced, and is then an effect of
//! the user's own like any other. The colours of such an effect can be changed
//! too. Only scenes that are laid out in a way that `scene_speed` understands
//! can be changed; the others are not offered.

use crate::lan_api::scene_effect_packets;
use crate::scene_colours::{Rgb, SceneColours};
use crate::scene_speed::{SceneSpeed, NORMAL_SPEED};
use crate::service::device::Device;
use crate::service::own_effects::OwnEffect;
use crate::service::state::StateHandle;
use crate::undoc_api::LightEffectEntry;
use anyhow::Context;
use serde::{Deserialize, Serialize};

/// A scene that can be changed
#[derive(Serialize, Debug, PartialEq)]
pub struct ChangeableScene {
    pub name: String,
    /// One that the user has saved, rather than one of Govee's
    pub own: bool,
    /// Each colour once, as "#rrggbb"
    pub colors: Vec<String>,
    pub has_speed: bool,
}

/// What the user wants to change about a scene
#[derive(Deserialize, Debug)]
pub struct SceneVersion {
    /// The id of the light
    pub device: String,
    pub scene: String,
    /// See [`ChangeableScene`]
    #[serde(default)]
    pub own: bool,
    /// One for each of the `ChangeableScene`'s colours, in the same order
    pub colors: Vec<String>,
    /// In percent, where [`NORMAL_SPEED`] is as Govee made it
    #[serde(default = "normal_speed")]
    pub speed: u8,
}

fn normal_speed() -> u8 {
    NORMAL_SPEED
}

fn to_hex(colour: Rgb) -> String {
    format!("#{}", data_encoding::HEXLOWER.encode(&colour))
}

fn from_hex(text: &str) -> anyhow::Result<Rgb> {
    text.strip_prefix('#')
        .and_then(|digits| {
            let bytes = data_encoding::HEXLOWER_PERMISSIVE.decode(digits.as_bytes());
            bytes.ok()?.try_into().ok()
        })
        .with_context(|| format!("{text:?} is not a color such as #ff8800"))
}

/// The scenes of a light that can be changed, the user's own first
pub async fn changeable_scenes(
    state: &StateHandle,
    device: &Device,
) -> anyhow::Result<Vec<ChangeableScene>> {
    let own = state.own_effects();
    let mut result: Vec<ChangeableScene> = state
        .own_effect_names(device)
        .iter()
        .filter_map(|name| {
            let effect = own.get(&device.sku, name)?;
            let colors: Vec<String> = effect.colours().into_iter().map(to_hex).collect();
            (!colors.is_empty()).then_some(ChangeableScene {
                name: effect.name,
                own: true,
                colors,
                has_speed: false,
            })
        })
        .collect();
    match state.library_scenes(device).await {
        Ok(scenes) => result.extend(
            scenes
                .into_iter()
                .filter_map(|(name, effect)| changeable(name, &effect)),
        ),
        Err(err) if result.is_empty() => return Err(err),
        Err(err) => log::warn!("Unable to list Govee's scenes for {device}: {err:#}"),
    }
    Ok(result)
}

fn changeable(name: String, effect: &LightEffectEntry) -> Option<ChangeableScene> {
    let colors: Vec<String> = SceneColours::of(&effect.scence_param)
        .map(|colours| colours.distinct().into_iter().map(to_hex).collect())
        .unwrap_or_default();
    let has_speed = SceneSpeed::of(&effect.scence_param, &effect.speed_info).is_some();
    (has_speed || !colors.is_empty()).then_some(ChangeableScene {
        name,
        own: false,
        colors,
        has_speed,
    })
}

impl SceneVersion {
    /// The scene as the user wants it, under the scene's own name
    pub async fn effect(&self, state: &StateHandle, device: &Device) -> anyhow::Result<OwnEffect> {
        if self.own {
            anyhow::ensure!(
                self.speed == NORMAL_SPEED,
                "the speed of a saved effect cannot be changed"
            );
            return state
                .own_effects()
                .get(&device.sku, &self.scene)
                .with_context(|| format!("you have no effect called {}", self.scene))?
                .in_colours(&self.wanted()?);
        }
        let mut effect = state.library_effect(device, &self.scene).await?;
        effect.scence_param = self
            .apply_to(&effect)
            .with_context(|| format!("changing {}", self.scene))?;
        let packets = scene_effect_packets(&device.sku, &effect)?;
        OwnEffect::of_packets(&device.sku, &self.scene, &packets)
    }

    fn wanted(&self) -> anyhow::Result<Vec<Rgb>> {
        self.colors.iter().map(|colour| from_hex(colour)).collect()
    }

    fn apply_to(&self, effect: &LightEffectEntry) -> anyhow::Result<String> {
        let wanted = self.wanted()?;
        let param = match SceneColours::of(&effect.scence_param) {
            Some(colours) => data_encoding::BASE64.encode(&colours.replaced(&wanted)?),
            None => {
                anyhow::ensure!(wanted.is_empty(), "its colors cannot be changed");
                effect.scence_param.clone()
            }
        };
        if self.speed == NORMAL_SPEED {
            return Ok(param);
        }
        Ok(SceneSpeed::of(&param, &effect.speed_info)
            .context("its speed cannot be changed")?
            .at(self.speed))
    }
}

#[cfg(test)]
pub(crate) mod test {
    use super::*;
    use crate::scene_speed::tests::{FIREFLY_PARAM, RIVER_PARAM};
    use serde_json::json;

    /// River, whose speed can be set, and a scene that cannot be changed
    pub(crate) fn river(param: &str) -> LightEffectEntry {
        serde_json::from_value(json!({
            "scenceParamId": 1,
            "scenceName": "",
            "scenceParam": param,
            "sceneCode": 2165,
            "specialEffect": [],
            "cmdVersion": 0,
            "sceneType": 2,
            "diyEffectCode": [],
            "diyEffectStr": "",
            "rules": [],
            "speedInfo": {
                "supSpeed": true,
                "speedIndex": 0,
                "config": r#"[{"page":0,"defaultIndex":2,"moveIn":[242,249,252]}]"#,
            },
        }))
        .unwrap()
    }

    fn version(colors: &[&str], speed: u8) -> SceneVersion {
        SceneVersion {
            device: "x".to_string(),
            scene: "River".to_string(),
            own: false,
            colors: colors.iter().map(|colour| colour.to_string()).collect(),
            speed,
        }
    }

    #[test]
    fn only_what_can_be_changed_is_offered() {
        let offered = changeable("River".to_string(), &river(RIVER_PARAM)).unwrap();
        assert!(offered.has_speed);
        assert_eq!(offered.colors[..2], ["#21fe77", "#55fea6"]);

        let mut no_speed = river(RIVER_PARAM);
        no_speed.speed_info = json!({});
        let offered = changeable("River".to_string(), &no_speed).unwrap();
        assert!(!offered.has_speed && !offered.colors.is_empty());

        // An H6022 effect is laid out in a way of its own
        for param in [FIREFLY_PARAM, "", "nonsense"] {
            assert_eq!(changeable("x".to_string(), &river(param)), None, "{param}");
        }
    }

    #[test]
    fn a_change_is_made_or_refused() {
        let effect = river(RIVER_PARAM);
        let colors = changeable("River".to_string(), &effect).unwrap().colors;
        let as_it_is: Vec<&str> = colors.iter().map(String::as_str).collect();
        let same = version(&as_it_is, NORMAL_SPEED).apply_to(&effect).unwrap();
        assert_eq!(same, RIVER_PARAM);

        let mut wanted = as_it_is.clone();
        wanted[0] = "#FF0102";
        let changed = river(&version(&wanted, 80).apply_to(&effect).unwrap());
        let offered = changeable("River".to_string(), &changed).unwrap();
        assert_eq!(offered.colors[0], "#ff0102");
        assert_eq!(offered.colors[1..], colors[1..]);
        let speed = SceneSpeed::of(&changed.scence_param, &effect.speed_info).unwrap();
        assert_ne!(speed.at(NORMAL_SPEED), same);

        for colour in ["", "red", "#ff01", "#ff01020", "#ff010203", "#ééé"] {
            wanted[0] = colour;
            let refused = version(&wanted, NORMAL_SPEED).apply_to(&effect);
            assert!(refused.is_err(), "{colour}");
        }
        assert!(version(&[], NORMAL_SPEED).apply_to(&effect).is_err());
        let firefly = river(FIREFLY_PARAM);
        assert!(version(&["#ff0102"], 50).apply_to(&firefly).is_err());
        assert!(version(&[], 80).apply_to(&firefly).is_err());
    }
}
