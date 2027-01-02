// Every handler here returns `Result<Response, Response>`, the idiomatic axum
// shape: the error arm is an already-rendered HTTP response, not an error value
// waiting to be formatted. `result_large_err` measures that arm against a
// 128-byte budget and flags all 13 handlers. Boxing an `axum::response::Response`
// to satisfy it would add an allocation and a deref to every request path while
// changing nothing a user can observe, so the lint is allowed for this module.
//
// The lint began firing when CI's `dtolnay/rust-toolchain@stable` rolled from
// 1.94 to 1.98; the code it flags is unchanged and predates that.
#![allow(clippy::result_large_err)]

use crate::hass_mqtt::lamp_part::{command_lamp_part, shown_part_state};
use crate::hass_mqtt::light::{effect_list, with_no_effect};
use crate::lamp_parts::{self, PartCommand};
use crate::platform_api::DeviceType;
use crate::service::account_login::LoginRefusal;
use crate::service::app_recorder;
use crate::service::coordinator::Coordinator;
use crate::service::device::{Device, DeviceState};
use crate::service::diagnostics;
use crate::service::health::Health;
use crate::service::own_effects::{self, OwnEffect};
use crate::service::scene_versions::{changeable_scenes, SceneVersion};
use crate::service::state::StateHandle;
use crate::version_info::govee_version;
use anyhow::Context;
use axum::extract::rejection::JsonRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Request};
use axum::extract::{Path, Query, State};
use axum::http::header::CACHE_CONTROL;
use axum::http::{HeaderValue, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::net::Ipv4Addr;
use std::net::{IpAddr, SocketAddr};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;

fn response_with_code<T: ToString + std::fmt::Display>(code: StatusCode, err: T) -> Response {
    if !code.is_success() {
        log::error!("err: {err:#}");
    }

    let mut response = Json(serde_json::json!({
        "code": code.as_u16(),
        "msg": format!("{err:#}")
    }))
    .into_response();
    *response.status_mut() = code;
    response
}

fn generic<T: ToString + std::fmt::Display>(err: T) -> Response {
    response_with_code(StatusCode::INTERNAL_SERVER_ERROR, err)
}

fn not_found<T: ToString + std::fmt::Display>(err: T) -> Response {
    response_with_code(StatusCode::NOT_FOUND, err)
}

fn bad_request<T: ToString + std::fmt::Display>(err: T) -> Response {
    response_with_code(StatusCode::BAD_REQUEST, err)
}

async fn resolve_device_for_control(
    state: &StateHandle,
    id: &str,
) -> Result<Coordinator, Response> {
    state
        .resolve_device_for_control(id)
        .await
        .map_err(not_found)
}

async fn resolve_device_read_only(state: &StateHandle, id: &str) -> Result<Device, Response> {
    state.resolve_device_read_only(id).await.map_err(not_found)
}

/// Whether the bridge works, see `govee health`
async fn health(State(state): State<StateHandle>) -> Response {
    let health = Health::of(&state).await;
    let code = if health.healthy {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(health)).into_response()
}

/// Returns a json array of device information
async fn list_devices(State(state): State<StateHandle>) -> Result<Response, Response> {
    let mut devices = state.devices().await;
    devices.sort_by_key(|d| (d.room_name().map(|name| name.to_string()), d.name()));
    let mqtt_connected = state.get_hass_client().await.is_some();
    let api_configured = state.get_platform_client().await.is_some();
    let now = Utc::now();

    /// One of the separate lights of a lamp, see `lamp_parts`
    #[derive(Serialize)]
    struct PartItem {
        pub slug: &'static str,
        pub name: &'static str,
        /// What was last asked of it, as the lamp does not report it. `None`
        /// if that is not known
        pub on: Option<bool>,
    }

    #[derive(Serialize)]
    struct DeviceItem {
        pub sku: String,
        pub id: String,
        pub name: String,
        pub device_type: DeviceType,
        /// The Material Design icon Home Assistant is given for this model
        pub icon: Option<String>,
        pub room: Option<String>,
        pub ip: Option<IpAddr>,
        pub state: Option<DeviceState>,
        pub mqtt_connected: bool,
        pub api_configured: bool,
        pub api_available: bool,
        pub lan_active: bool,
        /// Nothing new has come from it for so long that its Status sensor
        /// reads Missing
        pub missing: bool,
        pub cloud_online: Option<bool>,
        /// Which of these the device takes, as Home Assistant is told
        pub supports_rgb: bool,
        pub supports_brightness: bool,
        /// The lowest and highest white colour temperature, in kelvin, where
        /// the light has one to set
        pub color_temp_range: Option<(u32, u32)>,
        /// False for a Bluetooth-only device, which this bridge cannot reach
        pub controllable: bool,
        /// A group made in the Govee app, for which Govee reports no status
        pub group: bool,
        /// The lights of the lamp that can be switched one by one. They are
        /// only reached over LAN
        pub parts: Vec<PartItem>,
        /// Whether the "Learn from the Govee app" page can record it: it
        /// reports to the Govee account
        pub recordable: bool,
        /// Of the bridge, so that an open page can tell when it was updated
        pub version: &'static str,
    }

    let devices: Vec<_> = devices
        .into_iter()
        .map(|d| {
            let device_state = d.device_state();
            let cloud_online = device_state.as_ref().and_then(|state| state.online);
            let api_available = d.http_device_info.is_some();
            let ip = d.ip_addr();
            let missing = device_state
                .as_ref()
                .is_some_and(|state| state.is_missing(now));
            let supports_brightness = d.supports_brightness()
                || d.http_device_info
                    .as_ref()
                    .is_some_and(|info| info.supports_brightness());
            let parts = lamp_parts::parts(&d.sku)
                .iter()
                .filter(|part| part.has_switch() && d.lan_device.is_some())
                .map(|part| PartItem {
                    slug: part.slug,
                    name: part.name,
                    on: shown_part_state(&d, part.slug).map(|state| state.on),
                })
                .collect();
            DeviceItem {
                name: d.name(),
                device_type: d.device_type(),
                icon: d.resolve_quirk().map(|quirk| quirk.icon.into_owned()),
                room: d.room_name().map(|r| r.to_string()),
                ip,
                state: device_state,
                mqtt_connected,
                api_configured,
                api_available,
                lan_active: ip.is_some(),
                missing,
                cloud_online,
                supports_rgb: d.supports_rgb(),
                supports_brightness,
                color_temp_range: d.get_color_temperature_range(),
                controllable: d.is_controllable(),
                group: d.is_group(),
                parts,
                recordable: d
                    .undoc_device_info
                    .as_ref()
                    .is_some_and(|info| info.entry.device_ext.device_settings.topic.is_some()),
                version: govee_version(),
                sku: d.sku,
                id: d.id,
            }
        })
        .collect();

    Ok(Json(devices).into_response())
}

/// Turns on a given device
async fn device_power_on(
    State(state): State<StateHandle>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    let device = resolve_device_for_control(&state, &id).await?;

    state
        .device_power_on(&device, true)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Turns off a given device
async fn device_power_off(
    State(state): State<StateHandle>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    let device = resolve_device_for_control(&state, &id).await?;

    state
        .device_power_on(&device, false)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Switches one of the separate lights of a lamp, see `lamp_parts`
async fn device_part_power(
    State(state): State<StateHandle>,
    Path((id, part, power)): Path<(String, String, String)>,
) -> Result<Response, Response> {
    let on = match power.as_str() {
        "on" => true,
        "off" => false,
        _ => return Err(bad_request(format!("expected on or off, not {power}"))),
    };
    let device = resolve_device_read_only(&state, &id).await?;
    if !lamp_parts::part(&device.sku, &part).is_some_and(|part| part.has_switch()) {
        return Err(not_found(format!("{device} has no light named {part}")));
    }

    let command = PartCommand {
        on,
        ..Default::default()
    };
    command_lamp_part(&state, &device.id, &part, command)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Sets the brightness level of a given device
async fn device_set_brightness(
    State(state): State<StateHandle>,
    Path((id, level)): Path<(String, u8)>,
) -> Result<Response, Response> {
    let device = resolve_device_for_control(&state, &id).await?;

    state
        .device_set_brightness(&device, level)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Sets the color temperature of a given device
async fn device_set_color_temperature(
    State(state): State<StateHandle>,
    Path((id, kelvin)): Path<(String, u32)>,
) -> Result<Response, Response> {
    let device = resolve_device_for_control(&state, &id).await?;

    state
        .device_set_color_temperature(&device, kelvin)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Sets the RGB color of a given device
async fn device_set_color(
    State(state): State<StateHandle>,
    Path((id, color)): Path<(String, String)>,
) -> Result<Response, Response> {
    let color = csscolorparser::parse(&color)
        .map_err(|err| bad_request(format!("error parsing color '{color}': {err}")))?;
    let [r, g, b, _a] = color.to_rgba8();

    let device = resolve_device_for_control(&state, &id).await?;

    state
        .device_set_color_rgb(&device, r, g, b)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Activates the named scene for a given device
async fn device_set_scene(
    State(state): State<StateHandle>,
    Path((id, scene)): Path<(String, String)>,
) -> Result<Response, Response> {
    activate_scene(&state, &id, &scene).await
}

#[derive(Deserialize)]
struct SceneByName {
    name: String,
}

/// The same, with the name in the query. Home Assistant's ingress hands a path
/// on without escaping it again, so a name holding "#", "?" or "/" would not
/// arrive whole in the path
async fn device_set_scene_by_name(
    State(state): State<StateHandle>,
    Path(id): Path<String>,
    Query(scene): Query<SceneByName>,
) -> Result<Response, Response> {
    activate_scene(&state, &id, &scene.name).await
}

async fn activate_scene(state: &StateHandle, id: &str, scene: &str) -> Result<Response, Response> {
    let device = resolve_device_for_control(state, id).await?;

    state
        .device_set_scene(&device, scene)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// Returns a JSON array of the effects Home Assistant offers for a device
async fn device_list_effects(
    State(state): State<StateHandle>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    let device = resolve_device_read_only(&state, &id).await?;

    let mut effects = effect_list(&state, &device).await.map_err(generic)?;
    if device.supports_rgb() || device.get_color_temperature_range().is_some() {
        effects = with_no_effect(effects);
    }

    Ok(Json(effects).into_response())
}

/// Returns a JSON array of the available scenes with category structure preserved
async fn device_list_scenes_categorized(
    State(state): State<StateHandle>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    let device = resolve_device_read_only(&state, &id).await?;

    let catalog = state
        .device_list_scenes_categorized(&device)
        .await
        .map_err(generic)?;

    Ok(Json(catalog).into_response())
}

/// Returns a JSON array of the available scene names for a given device
async fn device_list_scenes(
    State(state): State<StateHandle>,
    Path(id): Path<String>,
) -> Result<Response, Response> {
    let device = resolve_device_read_only(&state, &id).await?;

    let scenes = state.device_list_scenes(&device).await.map_err(generic)?;

    Ok(Json(scenes).into_response())
}

async fn list_one_clicks(State(state): State<StateHandle>) -> Result<Response, Response> {
    let undoc = state
        .get_undoc_client()
        .await
        .ok_or_else(|| {
            anyhow::anyhow!("Govee cloud API unavailable: is your email/password configured?")
        })
        .map_err(generic)?;
    let items = undoc.parse_one_clicks().await.map_err(generic)?;

    Ok(Json(items).into_response())
}

#[derive(Deserialize)]
struct OneClickByName {
    name: String,
}

/// For the web page: the name can hold characters that do not arrive whole in
/// a path, see `device_set_scene_by_name`
async fn run_one_click_by_name(
    State(state): State<StateHandle>,
    body: Result<Json<OneClickByName>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(OneClickByName { name }) = body.map_err(bad_request)?;
    run_named_one_click(&state, &name).await
}

async fn activate_one_click(
    State(state): State<StateHandle>,
    Path(name): Path<String>,
) -> Result<Response, Response> {
    run_named_one_click(&state, &name).await
}

async fn run_named_one_click(state: &StateHandle, name: &str) -> Result<Response, Response> {
    let undoc = state
        .get_undoc_client()
        .await
        .ok_or_else(|| {
            anyhow::anyhow!("Govee cloud API unavailable: is your email/password configured?")
        })
        .map_err(generic)?;
    let items = undoc.parse_one_clicks().await.map_err(generic)?;
    let item = items
        .iter()
        .find(|item| item.name == name)
        .ok_or_else(|| anyhow::anyhow!("didn't find item {name}"))
        .map_err(not_found)?;

    crate::service::one_click::run_one_click(state, item)
        .await
        .map_err(generic)?;

    Ok(response_with_code(StatusCode::OK, "ok"))
}

/// The sanitized report shown on the "Report a problem" page
async fn diagnostics_report(State(state): State<StateHandle>) -> Response {
    Json(diagnostics::collect(&state).await).into_response()
}

/// Where the Govee account sign-in stands. Holds nothing secret.
async fn login_status(State(state): State<StateHandle>) -> Response {
    Json(state.account_login().status()).into_response()
}

/// Built here rather than with `response_with_code`, which logs its message:
/// nothing about a verification code belongs in the log.
fn login_reply(code: StatusCode, msg: &str) -> Response {
    let mut response = Json(serde_json::json!({
        "code": code.as_u16(),
        "msg": msg,
    }))
    .into_response();
    *response.status_mut() = code;
    response
}

fn login_refused(refusal: LoginRefusal) -> Response {
    let code = match refusal {
        LoginRefusal::NotACode => StatusCode::BAD_REQUEST,
        LoginRefusal::NotWaiting => StatusCode::CONFLICT,
        LoginRefusal::TooSoon(_) | LoginRefusal::TryLater(_) => StatusCode::TOO_MANY_REQUESTS,
    };
    login_reply(code, &refusal.to_string())
}

#[derive(Deserialize)]
struct SubmittedCode {
    code: String,
}

/// Takes the verification code that Govee emailed. It comes in the body, as
/// a URL would end up in the logs of whatever passes the request on.
async fn login_submit_code(
    State(state): State<StateHandle>,
    body: Result<Json<SubmittedCode>, JsonRejection>,
) -> Response {
    // The rejection can quote the body, so it is not passed on
    let Ok(Json(SubmittedCode { code })) = body else {
        return login_refused(LoginRefusal::NotACode);
    };
    match state.account_login().submit_code(&code) {
        Ok(()) => login_reply(StatusCode::ACCEPTED, "ok"),
        Err(refusal) => login_refused(refusal),
    }
}

/// Has Govee email another verification code. A JSON body is asked for,
/// though nothing in it is used: a page on another site can post a form to
/// this address, but cannot send JSON, and each email it caused would make the
/// code the user is typing useless.
async fn login_resend(
    State(state): State<StateHandle>,
    body: Result<Json<serde_json::Value>, JsonRejection>,
) -> Response {
    if body.is_err() {
        return login_reply(StatusCode::BAD_REQUEST, "a JSON body is expected");
    }
    match state.account_login().request_resend() {
        Ok(()) => login_reply(StatusCode::ACCEPTED, "ok"),
        Err(refusal) => login_refused(refusal),
    }
}

#[derive(Deserialize)]
struct WhatToRecord {
    device: String,
}

/// Starts to record what a device reports, for the "Learn from the Govee app"
/// page. A JSON body is asked for, as in `login_resend`.
async fn recording_start(
    State(state): State<StateHandle>,
    body: Result<Json<WhatToRecord>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(WhatToRecord { device }) = body.map_err(bad_request)?;
    let device = resolve_device_read_only(&state, &device).await?;
    if !app_recorder::start(&state, &device)
        .await
        .map_err(generic)?
    {
        return Err(response_with_code(
            StatusCode::CONFLICT,
            format!("{device} cannot be asked for its status through the Govee account"),
        ));
    }
    Ok(Json(state.app_recorder().view()).into_response())
}

async fn recording_stop(
    State(state): State<StateHandle>,
    body: Result<Json<serde_json::Value>, JsonRejection>,
) -> Result<Response, Response> {
    let _ = body.map_err(bad_request)?;
    app_recorder::stop(&state).await.map_err(generic)?;
    Ok(Json(state.app_recorder().view()).into_response())
}

/// The latest recording, or null
async fn recording_view(State(state): State<StateHandle>) -> Response {
    Json(state.app_recorder().view()).into_response()
}

/// The effects that the user has saved, for the "My effects" page
async fn own_effects_list(State(state): State<StateHandle>) -> Response {
    #[derive(Serialize, Clone)]
    struct Light {
        id: String,
        name: String,
        model: String,
    }

    #[derive(Serialize)]
    struct Item {
        #[serde(flatten)]
        effect: OwnEffect,
        /// The lights that can play it
        lights: Vec<Light>,
        /// Whether its colours can be changed
        has_colors: bool,
    }

    let mut devices = state.devices().await;
    devices.retain(Device::takes_own_effects);
    devices.sort_by_key(Device::name);
    let lights: Vec<Light> = devices
        .iter()
        .map(|device| Light {
            id: device.id.clone(),
            name: device.name(),
            model: device.sku.clone(),
        })
        .collect();
    let effects: Vec<Item> = state
        .own_effects()
        .all()
        .into_iter()
        .map(|effect| Item {
            lights: lights
                .iter()
                .filter(|light| light.model.eq_ignore_ascii_case(&effect.model))
                .cloned()
                .collect(),
            has_colors: !effect.colours().is_empty(),
            effect,
        })
        .collect();
    Json(serde_json::json!({
        "effects": effects,
        "lights": lights,
        "has_account": state.get_undoc_client().await.is_some(),
    }))
    .into_response()
}

/// The effects in the Tap-to-Runs of the Govee app
async fn own_effects_found(State(state): State<StateHandle>) -> Result<Response, Response> {
    let found = own_effects::look(&state).await.map_err(generic)?;
    Ok(Json(found).into_response())
}

#[derive(Deserialize)]
struct FoundToSave {
    id: String,
    name: String,
}

/// These take a JSON body, as `login_resend` does
async fn own_effects_save(
    State(state): State<StateHandle>,
    body: Result<Json<FoundToSave>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(FoundToSave { id, name }) = body.map_err(bad_request)?;
    let effect = state
        .own_effects()
        .save_found(&id, &name)
        .map_err(bad_request)?;
    state.announce_own_effects();
    Ok(Json(effect).into_response())
}

#[derive(Deserialize)]
struct SharedEffect {
    text: String,
}

/// Saves an effect that somebody else has shared
async fn own_effects_add(
    State(state): State<StateHandle>,
    body: Result<Json<SharedEffect>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(SharedEffect { text }) = body.map_err(bad_request)?;
    let effect = OwnEffect::from_shared_text(&text).map_err(bad_request)?;
    let own = state.own_effects();
    if own.get(&effect.model, &effect.name).is_some() {
        return Err(response_with_code(
            StatusCode::CONFLICT,
            format!(
                "there is already an effect called \"{}\" for the {}",
                effect.name, effect.model
            ),
        ));
    }
    let effect = own.save(effect).map_err(bad_request)?;
    state.announce_own_effects();
    Ok(Json(effect).into_response())
}

#[derive(Deserialize)]
struct EffectToDelete {
    model: String,
    name: String,
}

async fn own_effects_delete(
    State(state): State<StateHandle>,
    body: Result<Json<EffectToDelete>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(EffectToDelete { model, name }) = body.map_err(bad_request)?;
    let is_removed = state.own_effects().remove(&model, &name).map_err(generic)?;
    if !is_removed {
        return Err(not_found(format!("there is no effect \"{name}\"")));
    }
    state.announce_own_effects();
    Ok(response_with_code(StatusCode::OK, "ok"))
}

#[derive(Deserialize)]
struct LightById {
    device: String,
}

/// The scenes of a light that can be played in other colours or at another speed
async fn own_effects_scenes(
    State(state): State<StateHandle>,
    Query(LightById { device }): Query<LightById>,
) -> Result<Response, Response> {
    let device = resolve_device_read_only(&state, &device).await?;
    let scenes = changeable_scenes(&state, &device).await.map_err(generic)?;
    Ok(Json(scenes).into_response())
}

/// Plays a changed scene without saving it
async fn own_effects_try_scene(
    State(state): State<StateHandle>,
    body: Result<Json<SceneVersion>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(version) = body.map_err(bad_request)?;
    let device = resolve_device_for_control(&state, &version.device).await?;
    let effect = version.effect(&state, &device).await.map_err(bad_request)?;
    state
        .device_try_effect(&device, &effect)
        .await
        .map_err(generic)?;
    Ok(response_with_code(StatusCode::OK, "ok"))
}

#[derive(Deserialize)]
struct SceneToSave {
    name: String,
    #[serde(flatten)]
    version: SceneVersion,
}

async fn own_effects_save_scene(
    State(state): State<StateHandle>,
    body: Result<Json<SceneToSave>, JsonRejection>,
) -> Result<Response, Response> {
    let Json(SceneToSave { name, version }) = body.map_err(bad_request)?;
    let device = resolve_device_read_only(&state, &version.device).await?;
    let effect = version.effect(&state, &device).await.map_err(bad_request)?;
    let effect = state
        .own_effects()
        .save(OwnEffect { name, ..effect })
        .map_err(bad_request)?;
    state.announce_own_effects();
    Ok(Json(effect).into_response())
}

async fn redirect_to_index() -> Response {
    axum::response::Redirect::to("assets/index.html").into_response()
}

/// Without this a browser guesses how long to keep the page's files, and can
/// go on showing the old page after the bridge has been updated. With it the
/// browser asks each time, and an unchanged file is not sent again
async fn check_for_newer(mut response: Response) -> Response {
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    response
}

fn build_router(state: StateHandle) -> Router {
    Router::new()
        .route("/api/devices", get(list_devices))
        .route("/api/diagnostics", get(diagnostics_report))
        .route("/api/health", get(health))
        .route("/api/device/{id}/power/on", get(device_power_on))
        .route("/api/device/{id}/power/off", get(device_power_off))
        .route(
            "/api/device/{id}/part/{part}/power/{power}",
            get(device_part_power),
        )
        .route(
            "/api/device/{id}/brightness/{level}",
            get(device_set_brightness),
        )
        .route(
            "/api/device/{id}/colortemp/{kelvin}",
            get(device_set_color_temperature),
        )
        .route("/api/device/{id}/color/{color}", get(device_set_color))
        .route("/api/device/{id}/scene/{scene}", get(device_set_scene))
        .route("/api/device/{id}/scene", get(device_set_scene_by_name))
        .route("/api/device/{id}/scenes", get(device_list_scenes))
        .route("/api/device/{id}/effects", get(device_list_effects))
        .route(
            "/api/device/{id}/scene-catalog",
            get(device_list_scenes_categorized),
        )
        .route("/api/oneclicks", get(list_one_clicks))
        .route("/api/oneclick/activate/{scene}", get(activate_one_click))
        .route(
            "/api/oneclick/run",
            post(run_one_click_by_name).layer(DefaultBodyLimit::max(8 * 1024)),
        )
        .route("/api/login", get(login_status))
        .route(
            "/api/login/code",
            post(login_submit_code).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/login/resend",
            post(login_resend).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/api/recording", get(recording_view))
        .route(
            "/api/recording/start",
            post(recording_start).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/recording/stop",
            post(recording_stop).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/api/own-effects", get(own_effects_list))
        .route("/api/own-effects/found", get(own_effects_found))
        .route("/api/own-effects/scenes", get(own_effects_scenes))
        .route(
            "/api/own-effects/scene/try",
            post(own_effects_try_scene).layer(DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/own-effects/scene/save",
            post(own_effects_save_scene).layer(DefaultBodyLimit::max(8 * 1024)),
        )
        .route(
            "/api/own-effects/save",
            post(own_effects_save).layer(DefaultBodyLimit::max(1024)),
        )
        .route(
            "/api/own-effects/add",
            post(own_effects_add).layer(DefaultBodyLimit::max(64 * 1024)),
        )
        .route(
            "/api/own-effects/delete",
            post(own_effects_delete).layer(DefaultBodyLimit::max(1024)),
        )
        .route("/", get(redirect_to_index))
        .nest_service("/assets", ServeDir::new("assets"))
        .layer(middleware::map_response(check_for_newer))
        .with_state(state)
}

/// The web page has to work without the internet
#[cfg(test)]
#[test]
fn pages_load_nothing_from_other_sites() {
    let mut pages = 0;
    for entry in std::fs::read_dir("assets").unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "html") {
            pages += 1;
            let text = std::fs::read_to_string(&path).unwrap();
            let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
            // What is left are links to click on
            let text: String = text.split("<a ").map(after_tag).collect();
            assert!(!text.contains("://"), "{path:?}");
        }
    }
    assert!(pages > 3);

    fn after_tag(part: &str) -> &str {
        part.split_once("</a").map_or(part, |(_, after)| after)
    }
}

#[cfg(test)]
#[test]
fn test_build_router() {
    // axum has a history of chaning the URL syntax across
    // semver bumps; while that is OK, the syntax changes
    // are not caught at compile time, so we need a runtime
    // check to verify that the syntax is still good.
    // This next line will panic if axum decides that
    // the syntax is bad.
    let _ = build_router(StateHandle::default());
}

/// Home Assistant's Supervisor makes every ingress request from this address
const SUPERVISOR_ADDR: IpAddr = IpAddr::V4(Ipv4Addr::new(172, 30, 32, 2));

fn is_supervisor(addr: IpAddr) -> bool {
    addr.to_canonical() == SUPERVISOR_ADDR
}

async fn only_supervisor(
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    request: Request,
    next: Next,
) -> Response {
    if is_supervisor(peer.ip()) {
        next.run(request).await
    } else {
        log::warn!(
            "refused a request on the ingress port from {ip}",
            ip = peer.ip()
        );
        StatusCode::FORBIDDEN.into_response()
    }
}

/// Serves the web page to Home Assistant's ingress, which has already checked
/// who is asking. Anyone else is turned away, as the port is open to the
/// network when the add-on uses host networking.
async fn serve_ingress(state: StateHandle, listener: TcpListener) -> anyhow::Result<()> {
    let app = build_router(state).layer(middleware::from_fn(only_supervisor));
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .await
    .context("ingress server stopped")
}

pub async fn run_ingress_server(state: StateHandle, port: u16) -> anyhow::Result<()> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))
        .await
        .with_context(|| format!("run_ingress_server: binding to port {port}"))?;
    log::info!("ingress server is on port {port}");
    serve_ingress(state, listener).await
}

/// Takes the port, so that a failure to do so is known before anything else
/// is started
pub async fn bind_http_server(addr: IpAddr, port: u16) -> anyhow::Result<TcpListener> {
    let sa = SocketAddr::new(addr, port);
    let listener = TcpListener::bind(sa)
        .await
        .with_context(|| format!("bind_http_server: binding to port {port}"))?;
    let addr = listener.local_addr()?;
    log::info!("http server addr is {addr:?}");
    Ok(listener)
}

pub async fn serve_http(state: StateHandle, listener: TcpListener) {
    if let Err(err) = axum::serve(listener, build_router(state)).await {
        log::error!("http server stopped: {err:#}");
    }
}

#[cfg(test)]
mod device_list_test {
    use super::*;
    use crate::commands::serve::POLL_INTERVAL;
    use serde_json::{json, Value};

    /// revived#57: the page went on showing a lamp without power as reachable
    /// on the local network
    #[tokio::test]
    async fn a_device_that_went_silent_is_listed_as_missing() -> anyhow::Result<()> {
        let state = std::sync::Arc::new(crate::service::state::State::new());
        let now = Utc::now();
        let silent_since = now - *POLL_INTERVAL - chrono::Duration::minutes(6);
        for (id, updated) in [
            ("AA:01", Some(now)),
            ("AA:02", Some(silent_since)),
            ("AA:03", None),
        ] {
            let mut device = state.device_mut("H6076", id).await;
            if let Some(updated) = updated {
                device.set_http_device_state(serde_json::from_value(
                    json!({"sku": "H6076", "device": id, "capabilities": []}),
                )?);
                device.last_http_device_state_update = Some(updated);
            }
        }

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://{}", listener.local_addr()?);
        tokio::spawn(serve_http(state, listener));
        let devices: Vec<Value> = reqwest::get(format!("{base}/api/devices"))
            .await?
            .json()
            .await?;

        // One that has never been heard has no state to be missing from
        for (id, missing) in [("AA:01", false), ("AA:02", true), ("AA:03", false)] {
            let device = devices.iter().find(|device| device["id"] == id).unwrap();
            assert_eq!(device["missing"], missing, "{id}");
        }
        Ok(())
    }

    /// revived#97: the lights of a lamp can be switched one by one, and one
    /// that nothing is known of does not read "off"
    #[tokio::test]
    async fn the_lights_of_a_lamp_are_listed_and_switched() -> anyhow::Result<()> {
        const LAMP: &str = "H6:0B:00:PA:RT:00:00:21";
        let lamp = tokio::net::UdpSocket::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        crate::lan_api::set_test_cmd_port(LAMP, lamp.local_addr()?.port());
        let state = std::sync::Arc::new(crate::service::state::State::new());
        for (sku, id) in [
            ("H60B0", LAMP),
            ("H16B0", "AA:16"),
            ("H7025", "AA:70"),
            ("H6076", "AA:60"),
        ] {
            let lan_device = crate::lan_api::LanDevice {
                ip: "127.0.0.1".parse()?,
                device: id.to_string(),
                sku: sku.to_string(),
                ble_version_hard: String::new(),
                ble_version_soft: String::new(),
                wifi_version_hard: String::new(),
                wifi_version_soft: String::new(),
            };
            state.device_mut(sku, id).await.set_lan_device(lan_device);
        }
        // Without LAN control there is no way to reach them
        drop(state.device_mut("H60B0", "AA:61").await);

        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://{}/api", listener.local_addr()?);
        tokio::spawn(serve_http(state, listener));
        let parts = |id: &'static str| {
            let url = format!("{base}/devices");
            async move {
                let devices: Vec<Value> = reqwest::get(url).await?.json().await?;
                let device = devices.iter().find(|device| device["id"] == id);
                let parts = device.context("listed")?["parts"]
                    .as_array()
                    .context("an array")?
                    .iter()
                    .map(|part| (part["slug"].clone(), part["on"].clone()))
                    .collect::<Vec<_>>();
                anyhow::Ok(parts)
            }
        };
        let switch = |path: &'static str| {
            let url = format!("{base}/device/{LAMP}/part/{path}");
            async move { anyhow::Ok(reqwest::get(url).await?.status().as_u16()) }
        };

        let unknown = |slug: &str| (json!(slug), Value::Null);
        assert_eq!(
            parts(LAMP).await?,
            [unknown("ripple"), unknown("side"), unknown("lower")]
        );
        // Only what has an off switch of its own
        assert_eq!(
            parts("AA:16").await?,
            [unknown("bar"), unknown("upper"), unknown("lower")]
        );
        for id in ["AA:70", "AA:60", "AA:61"] {
            assert_eq!(parts(id).await?, [], "{id}");
        }

        assert_eq!(switch("side/power/on").await?, 200);
        let mut buf = [0u8; 2048];
        let limit = std::time::Duration::from_secs(2);
        let (len, _) = tokio::time::timeout(limit, lamp.recv_from(&mut buf)).await??;
        let sent: Value = serde_json::from_slice(&buf[..len])?;
        let packet = crate::ble::Base64HexBytes::with_bytes(vec![0x33, 0x30, 2, 1]).base64();
        assert_eq!(sent["msg"]["data"]["command"], json!(packet));
        assert_eq!(
            parts(LAMP).await?,
            [
                unknown("ripple"),
                (json!("side"), json!(true)),
                unknown("lower")
            ]
        );

        assert_eq!(switch("kitchen/power/on").await?, 404);
        assert_eq!(switch("side/power/maybe").await?, 400);
        Ok(())
    }
}

#[cfg(test)]
mod login_test {
    use super::*;
    use crate::service::account_login::LoginAction;
    use crate::undoc_api::TwoFactorPrompt;
    use serde_json::{json, Value};

    async fn serve() -> anyhow::Result<(String, StateHandle)> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://{}", listener.local_addr()?);
        let state = std::sync::Arc::new(crate::service::state::State::new());
        tokio::spawn(serve_http(state.clone(), listener));
        Ok((base, state))
    }

    /// From "Record" to "Stop", with a lamp that answers each status request
    #[tokio::test]
    async fn what_a_lamp_reports_is_recorded() -> anyhow::Result<()> {
        const ID: &str = "AA:BB:CC:DD:EE:FF:11:22";
        let (base, state) = serve().await?;
        let ask = |what: &str, body: Value| {
            let url = format!("{base}/api/recording/{what}");
            async move { reqwest::Client::new().post(url).json(&body).send().await }
        };
        let latest = || async { reqwest::get(format!("{base}/api/recording")).await };

        assert_eq!(latest().await?.json::<Value>().await?, Value::Null);
        assert_eq!(ask("start", json!({"device": ID})).await?.status(), 404);
        drop(state.device_mut("H2800", ID).await);
        // No Govee account, so nothing would be heard
        assert_eq!(ask("start", json!({"device": ID})).await?.status(), 409);
        assert_eq!(latest().await?.json::<Value>().await?, Value::Null);
        // As a form on another site could send it
        let form = reqwest::Client::new()
            .post(format!("{base}/api/recording/start"))
            .body(format!("device={ID}"))
            .send()
            .await?;
        assert_eq!(form.status(), 400);

        let published = crate::service::state::tests::account_lamp(&state, "H2800", ID).await;
        let listed: Value = reqwest::get(format!("{base}/api/devices"))
            .await?
            .json()
            .await?;
        assert_eq!(listed[0]["recordable"], true);

        let started: Value = ask("start", json!({"device": ID})).await?.json().await?;
        assert_eq!(started["running"], true);
        assert_eq!(started["ready"], false);
        assert_eq!(published.lock().unwrap().len(), 1);
        let recorder = state.app_recorder();
        recorder.note(include_bytes!("../../test-data/h2800-iot-status.json"));

        // The last status arrives while the page waits for the answer
        let lamp = async {
            while published.lock().unwrap().len() < 2 {
                tokio::time::sleep(std::time::Duration::from_millis(5)).await;
            }
            recorder.note(include_bytes!(
                "../../test-data/h2800-iot-scene-status.json"
            ));
        };
        let (stopped, ()) = tokio::join!(ask("stop", json!({})), lamp);
        let stopped: Value = stopped?.json().await?;
        assert_eq!(stopped["running"], false);
        assert_eq!(
            stopped["report"]["changed"]["state"]["mode"],
            json!({"was": 5, "is": 7})
        );
        assert!(!stopped["report"].to_string().contains(ID));
        assert_eq!(latest().await?.json::<Value>().await?["running"], false);
        Ok(())
    }

    /// What the "My effects" page asks for
    #[tokio::test]
    async fn effects_are_added_listed_and_deleted() -> anyhow::Result<()> {
        use crate::service::own_effects::test::{place, stripes};
        const ID: &str = "AA:BB:CC:DD:EE:FF:19:0A";
        let (base, state) = serve().await?;
        let file = place("http");
        state.own_effects().load(file.clone());
        state
            .device_mut("H619A", ID)
            .await
            .set_lan_device(crate::lan_api::LanDevice {
                ip: "127.0.0.1".parse()?,
                device: ID.to_string(),
                sku: "H619A".to_string(),
                ble_version_hard: String::new(),
                ble_version_soft: String::new(),
                wifi_version_hard: String::new(),
                wifi_version_soft: String::new(),
            });
        let ask = |what: &str, body: Value| {
            let url = format!("{base}/api/own-effects/{what}");
            async move { reqwest::Client::new().post(url).json(&body).send().await }
        };
        let list = || async {
            reqwest::get(format!("{base}/api/own-effects"))
                .await?
                .json::<Value>()
                .await
        };
        let listed = list().await?;
        assert_eq!(listed["effects"], json!([]));
        assert_eq!(listed["has_account"], false);
        assert_eq!(listed["lights"][0]["id"], ID);
        assert_eq!(listed["lights"][0]["model"], "H619A");

        let text = json!({"text": serde_json::to_string(&stripes("Stripes"))?});
        assert_eq!(ask("add", text.clone()).await?.status(), 200);
        assert_eq!(ask("add", text).await?.status(), 409);
        let listed = list().await?;
        assert_eq!(listed["effects"][0]["name"], "Stripes");
        assert_eq!(listed["effects"][0]["model"], "H619A");
        assert_eq!(listed["effects"][0]["lights"][0]["id"], ID);
        // The text to share is made from this
        let again = serde_json::to_string(&listed["effects"][0])?;
        assert_eq!(OwnEffect::from_shared_text(&again)?, stripes("Stripes"));

        assert_eq!(ask("add", json!({"text": "{}"})).await?.status(), 400);
        let unknown = json!({"id": "0", "name": "X"});
        assert_eq!(ask("save", unknown).await?.status(), 400);
        let found = reqwest::get(format!("{base}/api/own-effects/found")).await?;
        assert_eq!(found.status(), 500);
        let error: Value = found.json().await?;
        assert!(error["msg"].as_str().unwrap().contains("Govee account"));
        assert_eq!(listed["effects"][0]["has_colors"], true);
        let in_blue = json!({
            "device": ID, "scene": "Stripes", "own": true, "name": "Blue",
            "colors": ["#0000ff", "#00ff00"],
        });
        assert_eq!(ask("scene/save", in_blue).await?.status(), 200);
        assert_eq!(list().await?["effects"][0]["name"], "Blue");
        let blue = json!({"model": "H619A", "name": "Blue"});
        assert_eq!(ask("delete", blue).await?.status(), 200);
        let version = json!({"device": "nowhere", "scene": "X", "colors": [], "name": "X"});
        for what in ["scene/try", "scene/save"] {
            assert_eq!(ask(what, version.clone()).await?.status(), 404, "{what}");
            assert_eq!(ask(what, json!({})).await?.status(), 400, "{what}");
        }
        // As a form on another site could send it
        let form = reqwest::Client::new()
            .post(format!("{base}/api/own-effects/delete"))
            .body("model=H619A&name=Stripes")
            .send()
            .await?;
        assert_eq!(form.status(), 400);

        let stripes = json!({"model": "H619A", "name": "Stripes"});
        assert_eq!(ask("delete", stripes.clone()).await?.status(), 200);
        assert_eq!(ask("delete", stripes).await?.status(), 404);
        assert_eq!(list().await?["effects"], json!([]));
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
        Ok(())
    }

    async fn post_code(base: &str, body: &Value) -> anyhow::Result<reqwest::Response> {
        Ok(reqwest::Client::new()
            .post(format!("{base}/api/login/code"))
            .json(body)
            .send()
            .await?)
    }

    #[tokio::test]
    async fn login_status_is_reported() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        let get = || async {
            anyhow::Ok(
                reqwest::get(format!("{base}/api/login"))
                    .await?
                    .json::<Value>()
                    .await?,
            )
        };
        assert_eq!(
            get().await?,
            json!({"state": "not_configured", "prompt": null, "resend_in": 0, "submit_in": 0})
        );

        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeRejected);
        assert_eq!(
            get().await?,
            json!({
                "state": "code_required",
                "prompt": "code_rejected",
                "resend_in": 0,
                "submit_in": 0,
            })
        );
        Ok(())
    }

    /// Wrong codes cannot be tried one after another
    #[tokio::test]
    async fn another_code_waits_its_turn() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        let login = state.account_login();
        login.code_required(TwoFactorPrompt::CodeSent);
        assert_eq!(
            post_code(&base, &json!({"code": "111111"}))
                .await?
                .status()
                .as_u16(),
            202
        );
        login.code_required(TwoFactorPrompt::CodeRejected);

        let refused = post_code(&base, &json!({"code": "222222"})).await?;
        assert_eq!(refused.status().as_u16(), 429);
        let text = refused.text().await?;
        assert!(text.contains("seconds"), "{text}");
        assert!(!text.contains("222222"), "{text}");
        let status = reqwest::get(format!("{base}/api/login"))
            .await?
            .json::<Value>()
            .await?;
        assert_eq!(status["state"], "code_required");
        assert_eq!(status["submit_in"], 5);

        login.age_last_code_for_test(std::time::Duration::from_secs(5));
        assert_eq!(
            post_code(&base, &json!({"code": "222222"}))
                .await?
                .status()
                .as_u16(),
            202
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_code_is_taken_once() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        let body = json!({"code": "123456"});
        assert_eq!(post_code(&base, &body).await?.status().as_u16(), 409);

        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeSent);
        assert_eq!(post_code(&base, &body).await?.status().as_u16(), 202);
        // As a second browser tab would
        let second = post_code(&base, &json!({"code": "654321"})).await?;
        assert_eq!(second.status().as_u16(), 409);

        match state.account_login().wait_for_action().await {
            LoginAction::Code(code) => assert_eq!(code, "123456"),
            LoginAction::Resend => panic!("expected the code"),
        }
        Ok(())
    }

    #[tokio::test]
    async fn junk_is_refused() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeSent);
        let client = reqwest::Client::new();
        let url = format!("{base}/api/login/code");
        let long = format!(r#"{{"code":"{}"}}"#, "7".repeat(10_000));

        for (body, json) in [
            ("MARKER not json", true),
            (r#"{"other":"MARKER"}"#, true),
            (r#"{"code":"<MARKER>"}"#, true),
            (r#"{"code":"MARKÉR"}"#, true),
            (r#"{"code":""}"#, true),
            (long.as_str(), true),
            // A number, which the parser's complaint would quote
            (r#"{"code":7777123}"#, true),
            // What a page on another site can post: no JSON type
            ("code=123456", false),
            (r#"{"code":"123456"}"#, false),
        ] {
            let request = client.post(&url).body(body.to_string());
            let request = if json {
                request.header("content-type", "application/json")
            } else {
                request.header("content-type", "application/x-www-form-urlencoded")
            };
            let response = request.send().await?;
            let status = response.status().as_u16();
            let text = response.text().await?;
            assert!((400..500).contains(&status), "{status} for {body:.40}");
            assert!(!text.contains("MARK"), "{text}");
            assert!(!text.contains("7777"), "{text}");
        }

        // None of it was taken for a code
        assert_eq!(
            state.account_login().status().state,
            crate::service::account_login::LoginPhase::CodeRequired
        );
        Ok(())
    }

    #[tokio::test]
    async fn a_code_in_the_url_is_not_a_route() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeSent);
        for path in ["/api/login/code/123456", "/api/login/code?code=123456"] {
            let status = reqwest::get(format!("{base}{path}")).await?.status();
            assert!(matches!(status.as_u16(), 404 | 405), "{path} gave {status}");
        }
        Ok(())
    }

    /// As a form on another site would send it
    #[tokio::test]
    async fn resend_wants_json() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeNotSent);
        let client = reqwest::Client::new();
        let url = format!("{base}/api/login/resend");

        for request in [
            client.post(&url),
            client
                .post(&url)
                .header("content-type", "text/plain")
                .body("{}"),
            client
                .post(&url)
                .header("content-type", "application/x-www-form-urlencoded")
                .body("a=b"),
        ] {
            assert_eq!(request.send().await?.status().as_u16(), 400);
        }
        assert_eq!(state.account_login().status().resend_in, 0);
        Ok(())
    }

    #[tokio::test]
    async fn resend_respects_the_cooldown() -> anyhow::Result<()> {
        let (base, state) = serve().await?;
        let resend = || async {
            anyhow::Ok(
                reqwest::Client::new()
                    .post(format!("{base}/api/login/resend"))
                    .json(&json!({}))
                    .send()
                    .await?
                    .status()
                    .as_u16(),
            )
        };
        assert_eq!(resend().await?, 409);

        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeSent);
        assert_eq!(resend().await?, 429);

        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeNotSent);
        // The email just before still counts
        assert_eq!(resend().await?, 429);

        let (base, state) = serve().await?;
        state
            .account_login()
            .code_required(TwoFactorPrompt::CodeNotSent);
        let status = reqwest::Client::new()
            .post(format!("{base}/api/login/resend"))
            .json(&json!({}))
            .send()
            .await?
            .status()
            .as_u16();
        assert_eq!(status, 202);
        assert!(matches!(
            state.account_login().wait_for_action().await,
            LoginAction::Resend
        ));
        Ok(())
    }
}

#[cfg(test)]
mod ingress_test {
    use super::*;

    #[test]
    fn only_the_supervisor_may_use_the_ingress_port() {
        let ok = |addr: &str| is_supervisor(addr.parse().unwrap());
        assert!(ok("172.30.32.2"));
        assert!(ok("::ffff:172.30.32.2"));
        assert!(!ok("172.30.32.1"));
        assert!(!ok("192.168.1.59"));
        assert!(!ok("127.0.0.1"));
        assert!(!ok("::1"));
    }

    #[tokio::test]
    async fn others_are_refused_on_the_ingress_port() -> anyhow::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://{}", listener.local_addr()?);
        let state = std::sync::Arc::new(crate::service::state::State::new());
        tokio::spawn(serve_ingress(state, listener));

        for path in [
            "/",
            "/api/devices",
            "/assets/index.html",
            "/api/device/x/power/on",
        ] {
            let response = reqwest::get(format!("{base}{path}")).await?;
            assert_eq!(response.status().as_u16(), 403, "{path}");
        }
        for path in ["/api/login/code", "/api/login/resend"] {
            let response = reqwest::Client::new()
                .post(format!("{base}{path}"))
                .json(&serde_json::json!({"code": "123456"}))
                .send()
                .await?;
            assert_eq!(response.status().as_u16(), 403, "{path}");
        }
        Ok(())
    }

    #[tokio::test]
    async fn browsers_are_told_to_check_for_a_newer_page() -> anyhow::Result<()> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).await?;
        let base = format!("http://{}", listener.local_addr()?);
        let state = std::sync::Arc::new(crate::service::state::State::new());
        tokio::spawn(async move { axum::serve(listener, build_router(state)).await });

        for path in ["/assets/index.html", "/assets/components/devices.js"] {
            let response = reqwest::get(format!("{base}{path}")).await?;
            assert_eq!(response.status().as_u16(), 200, "{path}");
            assert_eq!(response.headers()["cache-control"], "no-cache", "{path}");
        }
        Ok(())
    }

    /// The page sends a colour without its "#", which ingress would drop
    #[test]
    fn a_colour_is_understood_without_its_hash() {
        let color = csscolorparser::parse("ff8000").unwrap();
        assert_eq!(color.to_rgba8(), [255, 128, 0, 255]);
    }

    #[test]
    fn a_scene_name_arrives_whole_in_the_query() {
        let uri = "/api/device/x/scene?name=A%23B%3FC%2FD%26E%25%20F"
            .parse()
            .unwrap();
        let Query(scene) = Query::<SceneByName>::try_from_uri(&uri).unwrap();
        assert_eq!(scene.name, "A#B?C/D&E% F");
    }

    #[test]
    fn the_page_has_the_verification_code_form() {
        let page = include_str!("../../assets/index.html");
        assert!(page.contains("<gv-login></gv-login>"));
        assert!(page.contains(r#"src="components/login.js""#));

        // The code goes in the body of a request, never in its address
        let form = include_str!("../../assets/components/login.js");
        assert!(form.contains(r#"method: "POST""#));
        assert!(form.contains("body: JSON.stringify(body)"));
        assert!(!form.contains("?code"));
    }

    /// Ingress serves the page below a path of its own, where a link that
    /// starts with "/" would leave the bridge
    #[test]
    fn the_web_page_uses_only_relative_links() {
        for (name, text) in [
            ("index.html", include_str!("../../assets/index.html")),
            ("report.html", include_str!("../../assets/report.html")),
            ("report.js", include_str!("../../assets/report.js")),
            ("effects.html", include_str!("../../assets/effects.html")),
            ("effects.js", include_str!("../../assets/effects.js")),
            ("theme.js", include_str!("../../assets/theme.js")),
            (
                "devices.js",
                include_str!("../../assets/components/devices.js"),
            ),
            ("login.js", include_str!("../../assets/components/login.js")),
        ] {
            for quote in ['"', '\'', '`'] {
                for root in ["/assets", "/api"] {
                    let absolute = format!("{quote}{root}");
                    assert!(!text.contains(&absolute), "{name} links to {absolute}");
                }
            }
        }
    }
}
