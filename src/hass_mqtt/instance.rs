use crate::hass_mqtt::base::EntityConfig;
use crate::service::device::DeviceState;
use crate::service::hass::{
    device_availability_enabled, device_availability_topic_for_id, HassClient,
};
use crate::service::state::StateHandle;
use anyhow::Context;
use async_trait::async_trait;
use serde::Serialize;
use serde_json::{json, Value};
use std::sync::Arc;

#[async_trait]
pub trait EntityInstance: Send + Sync {
    async fn publish_config(&self, state: &StateHandle, client: &HassClient) -> anyhow::Result<()>;
    async fn notify_state(&self, client: &HassClient) -> anyhow::Result<()>;

    #[cfg(test)]
    fn unique_id(&self) -> &str;
}

pub async fn publish_entity_config<T: Serialize>(
    integration: &str,
    state: &StateHandle,
    client: &HassClient,
    base: &EntityConfig,
    config: &T,
) -> anyhow::Result<()> {
    // TODO: remember all published topics for future GC

    let disco = state.get_hass_disco_prefix().await;
    let topic = format!(
        "{disco}/{integration}/{unique_id}/config",
        unique_id = base.unique_id
    );

    if device_availability_enabled() {
        let config = serde_json::to_value(config).context("serializing entity config")?;
        client
            .publish_obj(topic, with_device_availability(config, base))
            .await
    } else {
        client.publish_obj(topic, config).await
    }
}

/// Make a device's entity depend on both the bridge and the device being
/// available. The Status sensor and the "Request Platform API State" button
/// are left alone: they are how you see and recheck an offline device.
fn with_device_availability(mut config: Value, base: &EntityConfig) -> Value {
    let device_id = base
        .device
        .identifiers
        .first()
        .and_then(|identifier| identifier.strip_prefix("gv2mqtt-"));
    let always_available = base.unique_id.ends_with("-gv2mqtt-status")
        || base.unique_id.ends_with("-request-platform-data");

    if let (Some(id), false, Some(map)) = (device_id, always_available, config.as_object_mut()) {
        if let Some(bridge) = map.remove("availability_topic") {
            map.insert(
                "availability".to_string(),
                json!([
                    {"topic": bridge},
                    {"topic": device_availability_topic_for_id(id)},
                ]),
            );
            map.insert("availability_mode".to_string(), json!("all"));
        }
    }
    config
}

/// Whether lights, power switches and humidifiers show as unknown in Home
/// Assistant while Govee has not said whether they are on. Off by default, as an
/// automation that waits for "off" does not take "unknown" for it.
pub fn show_unknown_enabled() -> bool {
    std::env::var("GOVEE_SHOW_UNKNOWN").is_ok_and(|value| value == "true")
}

/// What to tell Home Assistant about the power of a device. `None` is nothing;
/// the payload "None" makes it unknown.
pub fn power_payload(state: Option<&DeviceState>, show_unknown: bool) -> Option<&'static str> {
    match state {
        Some(state) if state.on_known || !show_unknown => Some(if state.on { "ON" } else { "OFF" }),
        _ => show_unknown.then_some("None"),
    }
}

#[derive(Default, Clone)]
pub struct EntityList {
    entities: Vec<Arc<dyn EntityInstance + Send + Sync + 'static>>,
}

impl EntityList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn add<E: EntityInstance + Send + Sync + 'static>(&mut self, e: E) {
        self.entities.push(Arc::new(e));
    }

    /// Append another list's entities. Used to merge a device's entities in
    /// only after that device's enumeration has fully succeeded, so a
    /// failure partway through doesn't leave a partial set behind.
    pub fn extend(&mut self, other: EntityList) {
        self.entities.extend(other.entities);
    }

    pub fn len(&self) -> usize {
        self.entities.len()
    }

    #[cfg(test)]
    pub fn unique_ids(&self) -> Vec<&str> {
        self.entities.iter().map(|e| e.unique_id()).collect()
    }

    pub async fn publish_config(
        &self,
        state: &StateHandle,
        client: &HassClient,
    ) -> anyhow::Result<()> {
        // Allow HASS time to process each entity before registering the next
        let delay = tokio::time::Duration::from_millis(100);
        for e in &self.entities {
            e.publish_config(state, client)
                .await
                .context("EntityList::publish_config")?;
            tokio::time::sleep(delay).await;
        }
        Ok(())
    }

    /// Every entity gets to report its state, also after one that could not.
    /// It is an error only if none could, as when the broker is gone.
    pub async fn notify_state(&self, client: &HassClient) -> anyhow::Result<()> {
        let mut failed = 0;
        let mut first_error = None;
        for e in &self.entities {
            if let Err(err) = e.notify_state(client).await {
                failed += 1;
                first_error.get_or_insert(err);
            }
        }

        let total = self.entities.len();
        match first_error {
            None => Ok(()),
            Some(err) if failed == total => Err(err.context("EntityList::notify_state")),
            Some(err) => {
                log::warn!(
                    "{failed} of {total} entities could not report their state. \
                     The first: {err:#}"
                );
                Ok(())
            }
        }
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use crate::hass_mqtt::base::Device;

    fn entity(identifier: &str, unique_id: &str) -> (Value, EntityConfig) {
        let base = EntityConfig {
            availability_topic: "gv2mqtt/availability".to_string(),
            unique_id: unique_id.to_string(),
            device: Device {
                identifiers: vec![identifier.to_string()],
                ..Default::default()
            },
            ..Default::default()
        };
        (serde_json::to_value(&base).unwrap(), base)
    }

    #[test]
    fn device_entities_also_depend_on_the_device() {
        let (config, base) = entity("gv2mqtt-AABB", "gv2mqtt-AABB");
        let config = with_device_availability(config, &base);

        assert!(config.get("availability_topic").is_none());
        assert_eq!(config["availability_mode"], "all");
        assert_eq!(
            config["availability"],
            json!([
                {"topic": "gv2mqtt/availability"},
                {"topic": "gv2mqtt/AABB/availability"},
            ])
        );
    }

    /// The Platform API answers with an empty value for what it does not know,
    /// such as while a lamp is offline
    #[test]
    fn an_unreported_power_state_is_only_unknown_if_that_is_wanted() {
        const ID: &str = "AA:BB:CC:DD:EE:FF:60:74";
        let state = |power: Value| {
            let mut lamp = crate::service::device::Device::new("H6072", ID);
            lamp.set_http_device_state(
                serde_json::from_value(json!({
                    "sku": "H6072",
                    "device": ID,
                    "capabilities": [{
                        "type": "devices.capabilities.on_off",
                        "instance": "powerSwitch",
                        "state": {"value": power}
                    }]
                }))
                .unwrap(),
            );
            lamp.device_state()
        };
        let on = state(json!(1));
        let off = state(json!(0));
        let unreported = state(json!(""));
        for show_unknown in [false, true] {
            assert_eq!(power_payload(on.as_ref(), show_unknown), Some("ON"));
            assert_eq!(power_payload(off.as_ref(), show_unknown), Some("OFF"));
        }
        assert_eq!(power_payload(unreported.as_ref(), false), Some("OFF"));
        assert_eq!(power_payload(None, false), None);
        assert_eq!(power_payload(unreported.as_ref(), true), Some("None"));
        assert_eq!(power_payload(None, true), Some("None"));
    }

    #[test]
    fn bridge_and_recovery_entities_are_unchanged() {
        for (identifier, unique_id) in [
            ("gv2mqtt", "gv2mqtt-purge-caches"),
            ("gv2mqtt-AABB", "sensor-AABB-gv2mqtt-status"),
            ("gv2mqtt-AABB", "gv2mqtt-AABB-request-platform-data"),
        ] {
            let (config, base) = entity(identifier, unique_id);
            assert_eq!(with_device_availability(config.clone(), &base), config);
        }
    }
}
