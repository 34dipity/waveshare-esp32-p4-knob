#![expect(
    unsafe_code,
    reason = "the framework exposes its Bluetooth input device profile through C alone"
)]

use core::{
    cell::Cell,
    ffi::{CStr, c_void},
    fmt,
    ptr::{self, NonNull},
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
};
use critical_section::Mutex;
use device_core::hid::{Payload, REPORT_DESCRIPTOR, Report};
use esp_idf_svc::sys::{self, ESP_ERR_INVALID_SIZE, ESP_ERR_INVALID_STATE, EspError, esp};
use p4knob_bsp::{link::Central, radio};

const VENDOR: u16 = 0x1209;
const PRODUCT: u16 = 0x0001;
const RELEASE: u16 = 0x0100;
const MANUFACTURER: &CStr = c"P4 knob firmware";
const SERIAL: &CStr = c"bring-up";
const KEYBOARD_MINOR_CLASS: u32 = 0x10;

const STARTED: u32 = 1 << 0;
const CONNECTED: u32 = 1 << 1;
const DISCONNECTED: u32 = 1 << 2;

static CLAIMED: AtomicBool = AtomicBool::new(false);
static PENDING: AtomicU32 = AtomicU32::new(0);
static CENTRAL: Mutex<Cell<Central>> = Mutex::new(Cell::new(Central::new()));
static CONFIRMATION: AtomicU32 = AtomicU32::new(UNCONFIRMED);
const UNCONFIRMED: u32 = u32::MAX;

const _: () = assert!(
    sys::esp_gatt_status_t_ESP_GATT_OK == radio::SENT
        && sys::esp_gatt_status_t_ESP_GATT_CONGESTED == radio::QUEUED
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refused {
    Profile(EspError),
    Confirmation(u32),
}

impl fmt::Display for Refused {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Profile(error) => write!(formatter, "{error}"),
            Self::Confirmation(status) => write!(formatter, "confirmation status {status:#04x}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transport {
    LowEnergy,
    Classic,
}

impl Transport {
    const fn native(self) -> sys::esp_hid_transport_t {
        match self {
            Self::LowEnergy => sys::esp_hid_transport_t_ESP_HID_TRANSPORT_BLE,
            Self::Classic => sys::esp_hid_transport_t_ESP_HID_TRANSPORT_BT,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Events(u32);

impl Events {
    #[must_use]
    pub const fn started(self) -> bool {
        self.0 & STARTED != 0
    }

    #[must_use]
    pub const fn connected(self) -> bool {
        self.0 & CONNECTED != 0
    }

    #[must_use]
    pub const fn disconnected(self) -> bool {
        self.0 & DISCONNECTED != 0
    }
}

extern "C" fn record(
    _argument: *mut c_void,
    _base: sys::esp_event_base_t,
    event: i32,
    _data: *mut c_void,
) {
    let bit = match event {
        sys::esp_hidd_event_t_ESP_HIDD_START_EVENT => STARTED,
        sys::esp_hidd_event_t_ESP_HIDD_CONNECT_EVENT => CONNECTED,
        sys::esp_hidd_event_t_ESP_HIDD_DISCONNECT_EVENT => DISCONNECTED,
        _ => 0,
    };
    PENDING.fetch_or(bit, Ordering::AcqRel);
}

unsafe extern "C" fn serve_gatt(
    event: sys::esp_gatts_cb_event_t,
    interface: sys::esp_gatt_if_t,
    param: *mut sys::esp_ble_gatts_cb_param_t,
) {
    // SAFETY: the stack passes parameters that stay valid for the call.
    if let Some(param) = unsafe { param.as_ref() } {
        match event {
            sys::esp_gatts_cb_event_t_ESP_GATTS_CONNECT_EVT => {
                // SAFETY: a connection event fills the connection member of the parameters.
                let address = unsafe { param.connect.remote_bda };
                keep(|central| central.connect(address));
            }
            sys::esp_gatts_cb_event_t_ESP_GATTS_DISCONNECT_EVT => keep(Central::lose),
            sys::esp_gatts_cb_event_t_ESP_GATTS_CONF_EVT => {
                // SAFETY: a confirmation event fills the confirmation member of the parameters.
                let status = unsafe { param.conf.status };
                CONFIRMATION.store(status, Ordering::Release);
            }
            _ => {}
        }
    }
    // SAFETY: the handler of the profile takes the event that the stack passed, as it did as the registered callback.
    unsafe { sys::esp_hidd_gatts_event_handler(event, interface, param) };
}

fn keep(change: impl FnOnce(&mut Central)) {
    critical_section::with(|section| {
        let cell = CENTRAL.borrow(section);
        let mut central = cell.get();
        change(&mut central);
        cell.set(central);
    });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParsedReport {
    pub identifier: u8,
    pub kind: u8,
    pub protocol: u8,
    pub bytes: u16,
}

#[must_use]
pub fn parsed_reports() -> Option<Vec<ParsedReport>> {
    // SAFETY: the descriptor is a static of the given length, and the parser allocates its own result.
    let map = NonNull::new(unsafe {
        sys::esp_hid_parse_report_map(REPORT_DESCRIPTOR.as_ptr(), REPORT_DESCRIPTOR.len())
    })?;
    // SAFETY: the parser returned a valid map, and the free call below runs after the last read.
    let description = unsafe { map.as_ref() };
    let reports = if description.reports.is_null() {
        Vec::new()
    } else {
        // SAFETY: the map holds `reports_len` initialized items at `reports`.
        let items = unsafe {
            core::slice::from_raw_parts(description.reports, usize::from(description.reports_len))
        };
        items
            .iter()
            .map(|item| ParsedReport {
                identifier: item.report_id,
                kind: item.report_type,
                protocol: item.protocol_mode,
                bytes: item.value_len,
            })
            .collect()
    };
    // SAFETY: the map came from the parser, and no reference to it outlives this call.
    unsafe { sys::esp_hid_free_report_map(map.as_ptr()) };
    Some(reports)
}

#[derive(Debug)]
pub struct HidDevice {
    device: NonNull<sys::esp_hidd_dev_t>,
    transport: Transport,
}

impl HidDevice {
    pub fn start(transport: Transport, name: &CStr) -> Result<Self, EspError> {
        if CLAIMED.swap(true, Ordering::AcqRel) {
            return Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>());
        }
        Self::register(transport, name).inspect_err(|_| CLAIMED.store(false, Ordering::Release))
    }

    fn register(transport: Transport, name: &CStr) -> Result<Self, EspError> {
        match transport {
            Transport::LowEnergy => {
                // SAFETY: the callback is a function of this program, which hands each event to the profile component.
                esp!(unsafe { sys::esp_ble_gatts_register_callback(Some(serve_gatt)) })?;
            }
            Transport::Classic => Self::prepare_classic(name)?,
        }
        let mut map = sys::esp_hid_raw_report_map_t {
            data: REPORT_DESCRIPTOR.as_ptr(),
            len: u16::try_from(REPORT_DESCRIPTOR.len())
                .map_err(|_| EspError::from_infallible::<ESP_ERR_INVALID_SIZE>())?,
        };
        let config = sys::esp_hid_device_config_t {
            vendor_id: VENDOR,
            product_id: PRODUCT,
            version: RELEASE,
            device_name: name.as_ptr(),
            manufacturer_name: MANUFACTURER.as_ptr(),
            serial_number: SERIAL.as_ptr(),
            report_maps: &raw mut map,
            report_maps_len: 1,
        };
        let mut device = ptr::null_mut();
        // SAFETY: `config`, `map`, and `device` are valid for the call, and the component copies the strings and the map.
        esp!(unsafe {
            sys::esp_hidd_dev_init(&config, transport.native(), Some(record), &mut device)
        })?;
        NonNull::new(device)
            .map(|device| Self { device, transport })
            .ok_or_else(EspError::from_infallible::<ESP_ERR_INVALID_STATE>)
    }

    fn prepare_classic(name: &CStr) -> Result<(), EspError> {
        let mut capability = sys::ESP_BT_IO_CAP_NONE as sys::esp_bt_io_cap_t;
        // SAFETY: the host copies the one byte of `capability` before the call returns.
        esp!(unsafe {
            sys::esp_bt_gap_set_security_param(
                sys::esp_bt_sp_param_t_ESP_BT_SP_IOCAP_MODE,
                (&raw mut capability).cast(),
                size_of::<sys::esp_bt_io_cap_t>() as u8,
            )
        })?;
        // SAFETY: the host copies the terminated name before the call returns.
        esp!(unsafe { sys::esp_bt_gap_set_device_name(name.as_ptr()) })?;
        let mut class = sys::esp_bt_cod_t::default();
        class.set_major(sys::esp_bt_cod_major_dev_t_ESP_BT_COD_MAJOR_DEV_PERIPHERAL);
        class.set_minor(KEYBOARD_MINOR_CLASS);
        // SAFETY: the host takes the class of device by value.
        esp!(unsafe {
            sys::esp_bt_gap_set_cod(class, sys::esp_bt_cod_mode_t_ESP_BT_SET_COD_MAJOR_MINOR)
        })
    }

    #[must_use]
    pub const fn transport(&self) -> Transport {
        self.transport
    }

    #[must_use]
    pub fn events(&self) -> Events {
        Events(PENDING.swap(0, Ordering::AcqRel))
    }

    #[must_use]
    pub fn central(&self) -> Option<[u8; 6]> {
        critical_section::with(|section| CENTRAL.borrow(section).get().address())
    }

    #[must_use]
    pub fn met(&self) -> bool {
        let untaken = PENDING.load(Ordering::Acquire) & CONNECTED != 0;
        critical_section::with(|section| CENTRAL.borrow(section).get()).met(untaken)
    }

    #[must_use]
    pub fn connected(&self) -> bool {
        // SAFETY: the handle stays valid, because this type never stops the profile.
        unsafe { sys::esp_hidd_dev_connected(self.device.as_ptr()) }
    }

    pub fn set_discoverable(&self, discoverable: bool) -> Result<(), EspError> {
        let (connection, discovery) = if discoverable {
            (
                sys::esp_bt_connection_mode_t_ESP_BT_CONNECTABLE,
                sys::esp_bt_discovery_mode_t_ESP_BT_GENERAL_DISCOVERABLE,
            )
        } else {
            (
                sys::esp_bt_connection_mode_t_ESP_BT_NON_CONNECTABLE,
                sys::esp_bt_discovery_mode_t_ESP_BT_NON_DISCOVERABLE,
            )
        };
        // SAFETY: the host takes both modes by value.
        esp!(unsafe { sys::esp_bt_gap_set_scan_mode(connection, discovery) })
    }

    pub fn report(&self, report: Report) -> Result<(), Refused> {
        let payload = report.payload();
        let mut bytes = [0_u8; Payload::CAPACITY];
        for (target, source) in bytes.iter_mut().zip(payload.as_bytes()) {
            *target = *source;
        }
        CONFIRMATION.store(UNCONFIRMED, Ordering::Release);
        // SAFETY: the handle stays valid, and the component copies the report bytes during the call.
        esp!(unsafe {
            sys::esp_hidd_dev_input_set(
                self.device.as_ptr(),
                0,
                report.id() as usize,
                bytes.as_mut_ptr(),
                payload.as_bytes().len(),
            )
        })
        .map_err(Refused::Profile)?;
        if self.transport == Transport::Classic {
            return Ok(());
        }
        let status = CONFIRMATION.load(Ordering::Acquire);
        if radio::carried(status) {
            Ok(())
        } else {
            Err(Refused::Confirmation(status))
        }
    }
}
