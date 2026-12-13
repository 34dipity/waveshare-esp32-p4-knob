#![expect(
    unsafe_code,
    reason = "the wireless libraries exchange host buffers through callbacks"
)]

use crate::ffi::card::Radio;
use esp_idf_svc::sys::{self, EspError, esp};
use p4knob_bsp::{
    coprocessor::{Receiver, Transport},
    sdio::Fault,
    sip::{Outbox, Queue, Station, Traffic, Wifi},
};
use std::{collections::VecDeque, ffi::c_void, ptr::NonNull, sync::OnceLock};

const MAX_DATA: usize = 2048 - 12;
const MAX_HCI: usize = 1034 - 8;
const HCI_DEPTH: usize = 8;
const DEPTH: usize = 48;

struct Frame(NonNull<sys::esf_buf_t>);

// SAFETY: The Wi-Fi stack transfers each descriptor to the worker until its completion or recycle callback.
unsafe impl Send for Frame {}

impl Frame {
    fn packet(&self) -> Option<(Traffic, Wifi<'_>)> {
        // SAFETY: The callback supplies a live buffer and keeps it exclusive until the worker returns it.
        let buffer = unsafe { self.0.as_ref() };
        // SAFETY: The data descriptor belongs to the buffer and the stack initializes the link before sending.
        let head = unsafe { buffer.ds_head.as_ref() }?;
        // SAFETY: The transmit callback selects the transmit arm of the descriptor union.
        let tx = unsafe { buffer.desc.tx_desc };
        // SAFETY: The transmit descriptor stays live with the buffer until completion.
        let tx = unsafe { tx.as_ref() }?;
        let len = head.length() as usize;
        if head.buf.is_null() || len == 0 || len > MAX_DATA || len > head.size() as usize {
            return None;
        }
        // SAFETY: The descriptor provides the readable start and capacity of the frame for the borrow.
        let data = unsafe { std::slice::from_raw_parts(head.buf, len) };
        Some((
            Traffic::Data {
                kind: buffer.type_,
                callbacks: tx.comp_cb_map(),
            },
            Wifi::Data {
                ampdu: tx.flags & 0x40000 != 0,
                tid: tx.tid() as u8,
                ac: tx.ac() as u8,
                crypto: tx.crypto_type() as u8,
                key: tx.kid() as u8,
                data,
            },
        ))
    }
    fn complete(self, sent: bool) {
        let frame = self.0.as_ptr();
        if !sent {
            // SAFETY: The worker returns the skipped buffer once without a transmission.
            unsafe { sys::esf_buf_recycle(frame) };
            return;
        }
        // SAFETY: The worker owns a live transmitted descriptor until it posts or recycles it.
        if unsafe { sys::esp_wifi_is_tx_callback(frame) } {
            // SAFETY: The stack requested completion and takes the descriptor back on its queue.
            unsafe { sys::net80211_en_txdq(frame) };
            // SAFETY: The descriptor is on the native completion queue before the task wakes.
            unsafe { sys::esp_sip_txd_post() };
        } else {
            // SAFETY: The stack did not request completion and takes the transmitted buffer back once.
            unsafe { sys::esp_sip_recycle(frame) };
        }
    }
}

enum Request {
    Command(u32, Vec<u8>),
    Data(Frame),
}
impl Request {
    fn packet(&self) -> Option<Wifi<'_>> {
        match self {
            Self::Command(code, data) => Some(Wifi::Command { code: *code, data }),
            Self::Data(frame) => frame.packet().map(|(_, packet)| packet),
        }
    }
    fn complete(self, sent: bool) {
        if let Self::Data(frame) = self {
            frame.complete(sent);
        }
    }
}

#[derive(Default)]
struct Pending {
    wifi: Outbox<Request, DEPTH>,
    station: Station,
    hci: VecDeque<Vec<u8>>,
    host: sys::esp_bluedroid_hci_driver_callbacks_t,
}

#[expect(
    clippy::disallowed_types,
    reason = "the two wireless stacks submit work from independent system threads"
)]
static PENDING: OnceLock<std::sync::Mutex<Pending>> = OnceLock::new();

fn pending() -> std::sync::MutexGuard<'static, Pending> {
    PENDING
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn copy(bytes: &[u8]) -> Result<Vec<u8>, i32> {
    let mut data = Vec::new();
    data.try_reserve_exact(bytes.len())
        .map_err(|_| sys::ESP_ERR_NO_MEM)?;
    data.extend_from_slice(bytes);
    Ok(data)
}

fn enqueue(
    pending: &mut Pending,
    code: u32,
    data: Vec<u8>,
    retired: &mut Vec<Request>,
) -> Result<(), i32> {
    let place = pending.station.command(code, &data);
    pending
        .wifi
        .push(
            Request::Command(code, data),
            Traffic::Command(code),
            place,
            |item| retired.push(item),
        )
        .map_err(|_| sys::ESP_ERR_NO_MEM)
}

unsafe extern "C" fn command(code: u32, len: u32, bytes: *mut c_void) -> i32 {
    if len as usize > MAX_DATA || (bytes.is_null() && len != 0) {
        return sys::ESP_ERR_INVALID_ARG;
    }
    let data = if len == 0 {
        Vec::new()
    } else {
        // SAFETY: The host supplies the command payload for the callback and the copy never outlives the call.
        let input = unsafe { std::slice::from_raw_parts(bytes.cast(), len as usize) };
        let Ok(data) = copy(input) else {
            return sys::ESP_ERR_NO_MEM;
        };
        data
    };
    let mut retired = Vec::new();
    if code == 23 && retired.try_reserve_exact(DEPTH).is_err() {
        return sys::ESP_ERR_NO_MEM;
    }
    let result = {
        let mut held = pending();
        if held.wifi.free() == 0 && code != 23 {
            return sys::ESP_ERR_NO_MEM;
        }
        enqueue(&mut held, code, data, &mut retired)
    };
    for item in retired {
        item.complete(false);
    }
    result.map_or_else(|error| error, |()| sys::ESP_OK)
}

unsafe extern "C" fn data(raw: *mut sys::esf_buf_t) -> i32 {
    let Some(raw) = NonNull::new(raw) else {
        return sys::ESP_ERR_INVALID_ARG;
    };
    let frame = Frame(raw);
    let Some((traffic, Wifi::Data { data, .. })) = frame.packet() else {
        return sys::ESP_ERR_INVALID_ARG;
    };
    let mut held = pending();
    if let Some(info) = held
        .station
        .before_auth(data, cfg!(esp_idf_version_major = "6"))
    {
        let Ok(bytes) = copy(&info) else {
            return sys::ESP_ERR_NO_MEM;
        };
        if held.wifi.free() < 2 || enqueue(&mut held, 11, bytes, &mut Vec::new()).is_err() {
            return sys::ESP_ERR_NO_MEM;
        }
    }
    if held
        .wifi
        .push(Request::Data(frame), traffic, Queue::Tail, drop)
        .is_err()
    {
        return sys::ESP_ERR_NO_MEM;
    }
    sys::ESP_OK
}

extern "C" fn coexist() -> i32 {
    3
}

unsafe extern "C" fn send(bytes: *mut u8, len: u16) {
    let len = usize::from(len);
    if bytes.is_null() || len == 0 || len > MAX_HCI {
        return;
    }
    // SAFETY: Bluedroid provides len initialized bytes until the callback returns.
    let input = unsafe { std::slice::from_raw_parts(bytes, len) };
    let Ok(buffer) = copy(input) else {
        return;
    };
    let mut held = pending();
    if held.hci.len() < HCI_DEPTH && held.hci.try_reserve(1).is_ok() {
        held.hci.push_back(buffer);
    }
}
extern "C" fn available() -> bool {
    pending().hci.len() < HCI_DEPTH
}
unsafe extern "C" fn register(callbacks: *const sys::esp_bluedroid_hci_driver_callbacks_t) -> i32 {
    // SAFETY: Bluedroid provides its callback table for this call and the functions have static lifetime.
    let Some(callbacks) = (unsafe { callbacks.as_ref() }) else {
        return sys::ESP_ERR_INVALID_ARG;
    };
    pending().host = *callbacks;
    sys::ESP_OK
}

static MAC: OnceLock<[u8; 6]> = OnceLock::new();

#[unsafe(no_mangle)]
extern "C" fn esp_extconn_get_mac() -> *mut u8 {
    MAC.get().unwrap_or(&[0; 6]).as_ptr().cast_mut()
}

pub(super) fn attach(address: [u8; 6]) -> Result<(), EspError> {
    let ops = sys::esp_bluedroid_hci_driver_operations_t {
        send: Some(send),
        check_send_available: Some(available),
        register_host_callback: Some(register),
    };
    // SAFETY: Bluedroid copies the static callback addresses before its first initialization.
    esp!(unsafe { sys::esp_bluedroid_attach_hci_driver(&ops) })?;
    // SAFETY: The Wi-Fi library stores the command callback for the program lifetime.
    unsafe { sys::sip_register_tx_cmd_cb(Some(command)) };
    // SAFETY: The descriptor callback remains valid for the lifetime of the host stack.
    unsafe { sys::sip_register_tx_data_cb(Some(data)) };
    // SAFETY: The callback has no context and always reports both enabled functions.
    unsafe { sys::sip_register_get_coex_status_cb(Some(coexist)) };
    let _address = MAC.get_or_init(|| address);
    Ok(())
}

pub(super) struct Host;
impl Receiver for Host {
    fn wifi(&mut self, bytes: &mut [u8]) {
        // SAFETY: The validated frame and its header stay live for the synchronous host call.
        unsafe { sys::sip_rx_process(bytes.as_mut_ptr(), bytes.len() as u32) };
    }
    fn bluetooth(&mut self, bytes: &mut [u8]) {
        let host = pending().host;
        if let Some(receive) = host.notify_host_recv {
            // SAFETY: The registered host consumes the bounded payload before the next receive.
            unsafe { receive(bytes.as_mut_ptr(), bytes.len() as u16) };
        }
    }
    fn coexist(&mut self, [wifi, ble, bt]: [u16; 3]) {
        // SAFETY: The Wi-Fi stack takes three status values by value.
        unsafe { sys::coex_schm_status_set(wifi, ble, bt) };
    }
}

fn transmit_wifi(link: &mut Transport<Radio>, out: &mut [u8]) -> Result<bool, Fault> {
    let Some(held) = pending().wifi.take() else {
        return Ok(false);
    };
    let result = held
        .packet()
        .packet()
        .ok_or(Fault::Size)
        .and_then(|packet| link.wifi(packet, out));
    let done = pending().wifi.resolve(held, result != Ok(false));
    if let Some(packet) = done {
        packet.complete(result == Ok(true));
    }
    result
}
fn transmit_hci(link: &mut Transport<Radio>, out: &mut [u8]) -> Result<bool, Fault> {
    if !link.bluetooth_ready() {
        return Ok(false);
    }
    let (bytes, callback) = {
        let mut held = pending();
        let notify = held.hci.len() == HCI_DEPTH;
        let Some(bytes) = held.hci.pop_front() else {
            return Ok(false);
        };
        (
            bytes,
            held.host.notify_host_send_available.filter(|_| notify),
        )
    };
    let result = link.bluetooth(&bytes, out);
    if let Some(ready) = callback {
        // SAFETY: The registered host can enqueue another packet after the worker returns the slot.
        unsafe { ready() };
    }
    result
}

pub(super) fn serve(mut link: Transport<Radio>, rx: &mut [u8], tx: &mut [u8]) {
    let mut wait = 1;
    loop {
        if let Err(error) = link.poll(rx, &mut Host, wait) {
            log::warn!("radio receive failed: {error:?}");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        wait = 1;
        for result in [transmit_wifi(&mut link, tx), transmit_hci(&mut link, tx)] {
            match result {
                Ok(true) => wait = 0,
                Ok(false) => {}
                Err(error) => log::warn!("radio send failed: {error:?}"),
            }
        }
    }
}
