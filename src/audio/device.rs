use anyhow::{Context as _, Result};
use cpal::{
    Device, DeviceId,
    traits::{DeviceTrait, HostTrait},
};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OutputDevice {
    id: String,
    pub name: String,
}

impl PartialEq for OutputDevice {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
    }
}

impl OutputDevice {
    pub fn all() -> Vec<Self> {
        let devices = cpal::default_host().output_devices();
        let devices = devices.into_iter().flatten().filter_map(|device| {
            Some(Self {
                id: device.id().ok()?.to_string(),
                name: device.description().ok()?.name().to_owned(),
            })
        });
        devices.collect()
    }

    pub fn is_connected(&self) -> bool {
        self.find().is_some()
    }

    pub(super) fn find(&self) -> Option<Device> {
        let id: DeviceId = self.id.parse().ok()?;
        let device = cpal::default_host().device_by_id(&id)?;
        device.supports_output().then_some(device)
    }
}

pub(super) fn default_device() -> Result<Device> {
    cpal::default_host()
        .default_output_device()
        .context("no audio output device")
}
