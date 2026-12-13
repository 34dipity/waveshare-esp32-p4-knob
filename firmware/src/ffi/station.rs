#![expect(
    unsafe_code,
    reason = "the framework takes the octets of a network name through C alone"
)]

use esp_idf_svc::sys::{self, EspError, esp};

pub struct Station(sys::wifi_sta_config_t);

impl Station {
    #[must_use]
    pub fn new(ssid: &[u8], passphrase: Option<&[u8]>) -> Option<Self> {
        let mut settings = sys::wifi_sta_config_t {
            scan_method: sys::wifi_scan_method_t_WIFI_ALL_CHANNEL_SCAN,
            sort_method: sys::wifi_sort_method_t_WIFI_CONNECT_AP_BY_SIGNAL,
            threshold: sys::wifi_scan_threshold_t {
                rssi: -127,
                authmode: match passphrase {
                    Some(_) => sys::wifi_auth_mode_t_WIFI_AUTH_WPA2_PSK,
                    None => sys::wifi_auth_mode_t_WIFI_AUTH_OPEN,
                },
                ..Default::default()
            },
            ..Default::default()
        };
        settings.ssid.get_mut(..ssid.len())?.copy_from_slice(ssid);
        if let Some(passphrase) = passphrase {
            settings
                .password
                .get_mut(..passphrase.len())?
                .copy_from_slice(passphrase);
        }
        Some(Self(settings))
    }

    pub fn apply(&self) -> Result<(), EspError> {
        let mut settings = sys::wifi_config_t { sta: self.0 };
        // SAFETY: `settings` is a valid station configuration for the whole call, and the framework copies it before it returns.
        esp!(unsafe { sys::esp_wifi_set_config(sys::wifi_interface_t_WIFI_IF_STA, &mut settings) })
    }
}
