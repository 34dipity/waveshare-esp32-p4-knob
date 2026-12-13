#![expect(
    unsafe_code,
    reason = "the framework sets the static random address, advertises from it, and keeps or removes a bond through C alone"
)]

use esp_idf_svc::sys::{self, EspError, esp};

const SHORTEST_INTERVAL: u16 = 0x20;
const LONGEST_INTERVAL: u16 = 0x40;

pub fn chip_address() -> Result<[u8; 6], EspError> {
    let mut address = [0; 6];
    // SAFETY: the framework writes six bytes into the array during the call.
    esp!(unsafe { sys::esp_efuse_mac_get_default(address.as_mut_ptr()) })?;
    Ok(address)
}

pub fn set_static_address(mut address: [u8; 6]) -> Result<(), EspError> {
    // SAFETY: the stack copies the six bytes before the call returns.
    esp!(unsafe { sys::esp_ble_gap_set_rand_addr(address.as_mut_ptr()) })
}

pub fn advertise() -> Result<(), EspError> {
    let mut parameters = sys::esp_ble_adv_params_t {
        adv_int_min: SHORTEST_INTERVAL,
        adv_int_max: LONGEST_INTERVAL,
        adv_type: sys::esp_ble_adv_type_t_ADV_TYPE_IND,
        own_addr_type: sys::esp_ble_addr_type_t_BLE_ADDR_TYPE_RANDOM,
        channel_map: sys::esp_ble_adv_channel_t_ADV_CHNL_ALL,
        adv_filter_policy: sys::esp_ble_adv_filter_t_ADV_FILTER_ALLOW_SCAN_ANY_CON_ANY,
        ..Default::default()
    };
    // SAFETY: the stack copies the parameters before the call returns.
    esp!(unsafe { sys::esp_ble_gap_start_advertising(&mut parameters) })
}

#[cfg(esp_idf_version_major = "5")]
pub fn protect_bond(mut address: [u8; 6]) -> Result<(), EspError> {
    // SAFETY: the stack reads the six bytes during the call.
    esp!(unsafe { sys::esp_ble_gap_set_bond_device_except(address.as_mut_ptr(), true) })
}

#[cfg(not(esp_idf_version_major = "5"))]
pub fn protect_bond(_address: [u8; 6]) -> Result<(), EspError> {
    Err(EspError::from_infallible::<{ sys::ESP_ERR_NOT_SUPPORTED }>())
}

pub fn forget_bond(mut address: [u8; 6]) -> Result<(), EspError> {
    // SAFETY: the stack copies the six bytes before the call returns.
    esp!(unsafe { sys::esp_ble_remove_bond_device(address.as_mut_ptr()) })
}
