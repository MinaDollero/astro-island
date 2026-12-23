//! Bluetooth devices Windows knows about (Settings › Connections › Bluetooth).
//!
//! WinRT only, no driver hacks: paired classic + BLE devices from the pairing-state
//! selectors, connection state from the device object, battery from the standard GATT
//! Battery Service (0x180F / level 0x2A19) when a connected BLE device exposes it.
//! Where Windows reports no battery the snapshot says so (`battery: null`) — never an
//! estimate, never a stale number, never 100 as a placeholder.
//!
//! Connect/disconnect: Windows exposes that for BLE only (GattSession
//! MaintainConnection). Classic devices get `canConnect: false` — pairing, unpairing
//! and classic connect stay Windows' job (ms-settings:bluetooth).
use std::collections::HashMap;
use std::sync::Mutex;

use serde_json::{json, Value};
use windows::core::{GUID, HSTRING};
use windows::Devices::Bluetooth::GenericAttributeProfile::{GattCommunicationStatus, GattSession};
use windows::Devices::Bluetooth::{
    BluetoothAdapter, BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice,
};
use windows::Devices::Enumeration::DeviceInformation;
use windows::Devices::Radios::RadioState;
use windows::Storage::Streams::DataReader;

use crate::media::wait;

const BATTERY_SERVICE: GUID = GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb);
const BATTERY_LEVEL: GUID = GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb);

/// Sessions we asked to maintain, kept alive so the connection holds.
static SESSIONS: Mutex<Option<HashMap<String, GattSession>>> = Mutex::new(None);

/// A reported battery byte is a percentage only inside 0..=100.
pub fn battery_percent(byte: Option<u8>) -> Option<u8> {
    byte.filter(|b| *b <= 100)
}

fn radio() -> Option<bool> {
    // None: no adapter at all. Some(on): adapter present, radio state known.
    let adapter = wait(BluetoothAdapter::GetDefaultAsync(), 4000)?;
    let radio = wait(adapter.GetRadioAsync(), 4000)?;
    Some(radio.State().ok()? == RadioState::On)
}

fn paired(selector: windows::core::Result<HSTRING>) -> Vec<(String, String)> {
    let Ok(sel) = selector else { return Vec::new() };
    let Some(list) = wait(DeviceInformation::FindAllAsyncAqsFilter(&sel), 6000) else {
        return Vec::new();
    };
    let n = list.Size().unwrap_or(0);
    (0..n)
        .filter_map(|i| list.GetAt(i).ok())
        .filter_map(|d| Some((d.Id().ok()?.to_string(), d.Name().ok()?.to_string())))
        .filter(|(_, name)| !name.trim().is_empty())
        .collect()
}

fn ble_battery(dev: &BluetoothLEDevice) -> Option<u8> {
    let services = wait(dev.GetGattServicesForUuidAsync(BATTERY_SERVICE), 4000)?;
    if services.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let svc = services.Services().ok()?.GetAt(0).ok()?;
    let chars = wait(svc.GetCharacteristicsForUuidAsync(BATTERY_LEVEL), 4000)?;
    if chars.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let ch = chars.Characteristics().ok()?.GetAt(0).ok()?;
    let read = wait(ch.ReadValueAsync(), 4000)?;
    if read.Status().ok()? != GattCommunicationStatus::Success {
        return None;
    }
    let buf = read.Value().ok()?;
    if buf.Length().ok()? < 1 {
        return None;
    }
    let reader = DataReader::FromBuffer(&buf).ok()?;
    battery_percent(reader.ReadByte().ok())
}

/// {radio: bool, radioOn: bool, devices: [{id, name, kind, connected, battery, canConnect}]}
/// battery is a percentage or null (Windows reports none for this device).
pub fn snapshot() -> Value {
    let Some(on) = radio() else {
        return json!({ "radio": false, "radioOn": false, "devices": [] });
    };
    let mut devices: Vec<Value> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    // BLE first: it carries battery + connect; a dual-mode device then isn't duplicated
    // by its classic entry when the names match.
    for (id, name) in paired(BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)) {
        let dev = wait(BluetoothLEDevice::FromIdAsync(&HSTRING::from(&id)), 4000);
        let connected = dev
            .as_ref()
            .and_then(|d| d.ConnectionStatus().ok())
            .is_some_and(|s| s == BluetoothConnectionStatus::Connected);
        let battery = if connected {
            dev.as_ref().and_then(ble_battery)
        } else {
            None // not connected: Windows reports nothing current; never stale
        };
        seen.push(name.to_lowercase());
        devices.push(json!({
            "id": id, "name": name, "kind": "ble", "connected": connected,
            "battery": battery, "canConnect": true,
        }));
    }
    for (id, name) in paired(BluetoothDevice::GetDeviceSelectorFromPairingState(true)) {
        if seen.contains(&name.to_lowercase()) {
            continue;
        }
        let dev = wait(BluetoothDevice::FromIdAsync(&HSTRING::from(&id)), 4000);
        let connected = dev
            .as_ref()
            .and_then(|d| d.ConnectionStatus().ok())
            .is_some_and(|s| s == BluetoothConnectionStatus::Connected);
        // classic battery is not exposed by the standard device APIs: null, honestly
        devices.push(json!({
            "id": id, "name": name, "kind": "classic", "connected": connected,
            "battery": Value::Null, "canConnect": false,
        }));
    }
    devices.sort_by(|a, b| {
        b["connected"]
            .as_bool()
            .cmp(&a["connected"].as_bool())
            .then(a["name"].as_str().cmp(&b["name"].as_str()))
    });
    json!({ "radio": true, "radioOn": on, "devices": devices })
}

/// BLE connect/disconnect via GattSession. Classic has no such API: false.
pub fn set_connected(id: &str, connect: bool) -> bool {
    let Ok(mut guard) = SESSIONS.lock() else {
        return false;
    };
    let map = guard.get_or_insert_with(HashMap::new);
    if !connect {
        if let Some(s) = map.remove(id) {
            let _ = s.SetMaintainConnection(false);
            let _ = s.Close();
            return true;
        }
        // not a session we hold: still ask Windows to drop maintenance
        if let Some(s) = wait(GattSession::FromDeviceIdAsync(&HSTRING::from(id)), 4000) {
            let _ = s.SetMaintainConnection(false);
            let _ = s.Close();
            return true;
        }
        return false;
    }
    let Some(s) = wait(GattSession::FromDeviceIdAsync(&HSTRING::from(id)), 6000) else {
        return false;
    };
    if s.CanMaintainConnection().unwrap_or(false) && s.SetMaintainConnection(true).is_ok() {
        map.insert(id.to_string(), s);
        true
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::battery_percent;

    #[test]
    fn battery_only_when_reported_and_sane() {
        assert_eq!(battery_percent(Some(0)), Some(0));
        assert_eq!(battery_percent(Some(87)), Some(87));
        assert_eq!(battery_percent(Some(100)), Some(100));
        assert_eq!(battery_percent(Some(255)), None); // sentinel, not a level
        assert_eq!(battery_percent(None), None);
    }
}
