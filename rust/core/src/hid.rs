//! hidraw / HID access through the `hidapi` crate, plus device discovery.
//!
//! Both the pad and the dock speak the same `5A A5` envelope; only the report id
//! and the meaning of the payload differ. Discovery has to work on Windows too,
//! where `hidapi` enumerates every collection and there is no `/sys`.

use serde::Serialize;

pub const VID: u16 = 0x37D7;
/// Product ids: pad family nibble 2 (Vader 5 Pro is 0x2401), dock family nibble 6
/// (CD2 is 0x6001). The nibble is what Flydigi key on as well, so the rest of
/// the family is not hard-coded.
pub const PAD_PID: u16 = 0x2401;
pub const DOCK_PID: u16 = 0x6001;

/// Usage page of the vendor command collection on the pad. The pad also
/// publishes a keyboard/mouse collection under the same ids; only this one
/// takes the `5A A5` frames.
pub const VENDOR_USAGE_PAGE: u16 = 0xFFA0;

#[derive(Debug, Clone, Serialize)]
pub struct HidNode {
    pub path: String,
    pub vendor_id: u16,
    pub product_id: u16,
    pub product: String,
    pub usage_page: u16,
    pub interface: i32,
}

#[derive(Debug)]
pub struct HidDevice {
    pub dev: hidapi::HidDevice,
    pub info: HidNode,
}

fn collect(api: &hidapi::HidApi) -> Vec<HidNode> {
    api.device_list()
        .filter(|d| d.vendor_id() == VID)
        .map(|d| HidNode {
            path: d.path().to_string_lossy().into_owned(),
            vendor_id: d.vendor_id(),
            product_id: d.product_id(),
            product: d.product_string().unwrap_or("").to_string(),
            usage_page: d.usage_page(),
            interface: d.interface_number(),
        })
        .collect()
}

pub fn list_flydigi() -> Result<Vec<HidNode>, String> {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    Ok(collect(&api))
}

fn is_vendor_collection(n: &HidNode) -> bool {
    n.usage_page == VENDOR_USAGE_PAGE
}

/// Find the pad's vendor command interface.
///
/// On Linux the Vader 5 Pro's vendor collection reports usage page 0xFFA0 and
/// no report id; on Windows hidapi shows the same page. When several of the
/// family are attached the first one that opens wins, which matches the
/// behaviour of the Python tool it replaces.
pub fn find_pad() -> Result<HidDevice, String> {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    let nodes = collect(&api);
    let mut candidates: Vec<HidNode> = nodes
        .into_iter()
        .filter(|n| (n.product_id >> 12) == 2 && is_vendor_collection(n))
        .collect();
    if candidates.is_empty() {
        // Some Windows builds do not expose the usage page on every collection;
        // fall back to the family nibble alone.
        candidates = collect(&api)
            .into_iter()
            .filter(|n| (n.product_id >> 12) == 2 && n.interface == 1)
            .collect();
    }
    for info in candidates {
        if let Ok(dev) = api.open_path(std::ffi::CString::new(info.path.clone()).unwrap().as_c_str()) {
            return Ok(HidDevice { dev, info });
        }
    }
    Err("controller not found: plug it in or press a button to wake it".into())
}

pub fn find_dock() -> Result<HidDevice, String> {
    let api = hidapi::HidApi::new().map_err(|e| e.to_string())?;
    for info in collect(&api).into_iter().filter(|n| (n.product_id >> 12) == 6) {
        if let Ok(dev) = api.open_path(std::ffi::CString::new(info.path.clone()).unwrap().as_c_str()) {
            return Ok(HidDevice { dev, info });
        }
    }
    Err("charging dock not found: check that it is plugged into this computer".into())
}
