//! Experimental: the five colours that the "Vibrant" effect of a lamp blends
//! (see `crate::lamp_painting`), each as a light so that Home Assistant gives
//! it a colour picker. Switching one off leaves its colour out of the blend.

use crate::hass_mqtt::base::{Device, EntityConfig, Origin};
use crate::hass_mqtt::command_routes::{instantiate_route, VIBRANT_COLOR_COMMAND_ROUTE};
use crate::hass_mqtt::instance::EntityInstance;
use crate::hass_mqtt::light::LightConfig;
use crate::lamp_painting::{VIBRANT_EFFECT, VIBRANT_SLOTS};
use crate::lan_api::DeviceColor;
use crate::service::device::Device as ServiceDevice;
use crate::service::hass::{availability_topic, topic_safe_id, HassClient};
use crate::service::state::StateHandle;
use anyhow::Context;
use async_trait::async_trait;
use mosquitto_rs::router::{Params, Payload, State};
use serde_json::json;

pub struct VibrantColorLight {
    light: LightConfig,
    device_id: String,
    /// Counted from 0
    slot: usize,
    state: StateHandle,
}

impl VibrantColorLight {
    /// `slot` counts from 0; the topics and the name count from 1
    pub fn for_device(
        device: &ServiceDevice,
        state: &StateHandle,
        slot: usize,
    ) -> anyhow::Result<Self> {
        let id = topic_safe_id(device);
        let number = (slot + 1).to_string();
        Ok(Self {
            light: LightConfig {
                base: EntityConfig {
                    availability_topic: availability_topic(),
                    name: Some(format!("Vibrant Color {number} (experimental)")),
                    device_class: None,
                    origin: Origin::default(),
                    device: Device::for_device(device),
                    unique_id: format!("gv2mqtt-{id}-vibrant-color-{number}"),
                    entity_category: Some("config".to_string()),
                    icon: Some("mdi:palette".to_string()),
                },
                schema: "json".to_string(),
                command_topic: instantiate_route(
                    VIBRANT_COLOR_COMMAND_ROUTE,
                    &[("id", &id), ("slot", &number)],
                )?,
                state_topic: format!("gv2mqtt/light/{id}/vibrant/{number}/state"),
                optimistic: false,
                supported_color_modes: vec!["rgb".to_string()],
                brightness: false,
                brightness_scale: 100,
                icon: Some("mdi:palette".to_string()),
                effect: false,
                effect_list: vec![],
                color_temp_kelvin: true,
                min_kelvin: None,
                max_kelvin: None,
                payload_available: "online".to_string(),
                enabled_by_default: None,
            },
            device_id: device.id.to_string(),
            slot,
            state: state.clone(),
        })
    }
}

#[async_trait]
impl EntityInstance for VibrantColorLight {
    async fn publish_config(&self, state: &StateHandle, client: &HassClient) -> anyhow::Result<()> {
        self.light.publish(state, client).await
    }

    #[cfg(test)]
    fn unique_id(&self) -> &str {
        &self.light.base.unique_id
    }

    async fn notify_state(&self, client: &HassClient) -> anyhow::Result<()> {
        let Some(device) = self.state.device_by_id(&self.device_id).await else {
            return Ok(());
        };
        let Some(slot) = device.vibrant_slots().get(self.slot).copied() else {
            return Ok(());
        };
        let value = if slot.on {
            let (r, g, b) = slot.rgb;
            json!({
                "state": "ON",
                "color_mode": "rgb",
                "color": {"r": r, "g": g, "b": b},
            })
        } else {
            json!({"state": "OFF"})
        };
        client.publish_obj(&self.light.state_topic, &value).await
    }
}

#[derive(serde::Deserialize)]
pub struct IdAndSlot {
    id: String,
    slot: String,
}

/// The JSON payload Home Assistant sends to one of the colours
#[derive(serde::Deserialize, Debug)]
struct VibrantColorCommand {
    state: String,
    color: Option<DeviceColor>,
}

/// Home Assistant is setting one of the colours of the blend
pub async fn mqtt_vibrant_color_command(
    Payload(payload): Payload<String>,
    Params(IdAndSlot { id, slot }): Params<IdAndSlot>,
    State(state): State<StateHandle>,
) -> anyhow::Result<()> {
    let number: usize = slot
        .parse()
        .with_context(|| format!("vibrant colour '{slot}' for {id}"))?;
    anyhow::ensure!(
        (1..=VIBRANT_SLOTS).contains(&number),
        "there is no vibrant colour {number} for {id}"
    );
    let command: VibrantColorCommand = crate::platform_api::from_json(&payload)
        .with_context(|| format!("vibrant colour command for {id}"))?;
    let on = !command.state.eq_ignore_ascii_case("OFF");

    // Holds the device permit until this function returns. No follow-up
    // poll: the lamp does not report its painting.
    let coordinator = state.resolve_device_for_control_without_poll(&id).await?;
    let device = state
        .device_by_id(&coordinator.id)
        .await
        .with_context(|| format!("device '{id}' not found"))?;
    anyhow::ensure!(
        crate::lamp_painting::can_paint(&device.sku),
        "{device} takes no painting"
    );
    log::info!("Vibrant colour {number} for {device}: {payload}");

    state
        .device_mut(&device.sku, &device.id)
        .await
        .set_vibrant_slot(number - 1, command.color.map(|c| (c.r, c.g, c.b)), on);

    // Show the change at once if the painting is what the lamp shows
    let painted = device.active_scene_name() == Some(VIBRANT_EFFECT);
    let lamp_on = device.device_state().is_none_or(|s| s.on);
    if painted && lamp_on {
        state.device_paint_vibrant(&device).await?;
    }
    state.notify_of_state_change(&device.id).await
}
