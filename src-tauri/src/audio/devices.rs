//! Input device enumeration through CPAL (WASAPI on Windows).

use cpal::traits::{DeviceTrait, HostTrait};
use serde::Serialize;

use crate::error::{AppError, AppResult};

#[derive(Serialize, Clone, Debug)]
#[serde(rename_all = "camelCase")]
pub struct InputDevice {
    /// Stable identifier (CPAL `DeviceId` display form); persist this.
    pub id: String,
    pub name: String,
    pub is_default: bool,
    pub sample_rate: Option<u32>,
    pub channels: Option<u16>,
}

pub fn list_input_devices() -> AppResult<Vec<InputDevice>> {
    let host = cpal::default_host();
    let default_id = host.default_input_device().and_then(|d| d.id().ok()).map(|id| id.to_string());
    let devices = host.input_devices().map_err(|e| AppError::Audio(format!("cannot list input devices: {e}")))?;
    let mut out = Vec::new();
    for d in devices {
        let Ok(id) = d.id() else { continue };
        let id = id.to_string();
        let name = d.description().map(|desc| desc.name().to_string()).unwrap_or_else(|_| "Unknown microphone".into());
        let cfg = d.default_input_config().ok();
        out.push(InputDevice {
            is_default: default_id.as_deref() == Some(id.as_str()),
            sample_rate: cfg.as_ref().map(|c| c.sample_rate()),
            channels: cfg.as_ref().map(|c| c.channels()),
            id,
            name,
        });
    }
    out.sort_by(|a, b| b.is_default.cmp(&a.is_default).then(a.name.cmp(&b.name)));
    Ok(out)
}

/// Resolves the configured device. Returns the device and whether it fell back to the default.
pub fn resolve_device(device_id: Option<&str>, auto_fallback: bool) -> AppResult<(cpal::Device, bool)> {
    let host = cpal::default_host();
    if let Some(id_str) = device_id.filter(|s| !s.is_empty()) {
        let found = id_str.parse::<cpal::DeviceId>().ok().and_then(|id| host.device_by_id(&id));
        match found {
            Some(d) => return Ok((d, false)),
            None if !auto_fallback => {
                return Err(AppError::Audio(
                    "The selected microphone is not available. Reconnect it or choose another device in Settings."
                        .into(),
                ))
            }
            None => {}
        }
        let d = host
            .default_input_device()
            .ok_or_else(|| AppError::Audio("No microphone found. Connect a microphone and try again.".into()))?;
        return Ok((d, true));
    }
    let d = host
        .default_input_device()
        .ok_or_else(|| AppError::Audio("No microphone found. Connect a microphone and try again.".into()))?;
    Ok((d, false))
}
