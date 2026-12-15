#![expect(
    unsafe_code,
    reason = "the USB transceiver, interrupt, and controller registers belong to the board"
)]

use core::{
    ffi::c_void,
    pin::pin,
    ptr,
    sync::atomic::{AtomicBool, Ordering},
};
use device_core::hid::Report;
use device_runtime::usb::{Buffers, build};
use embassy_futures::poll_once;
use embassy_time::Timer;
use embassy_usb_synopsys_otg::{
    Config, Driver, OtgInstance, PhyType, StateStorage,
    otg_v1::{Otg, vals::Dspd},
};
use esp_idf_svc::{
    hal::{interrupt::IsrCriticalSection, task::block_on},
    sys::{self, EspError, esp},
};
pub use p4knob_bsp::usb::SERIAL_CHUNK;
use p4knob_bsp::usb::{Counts, Event, Usb};
use std::{
    sync::{LazyLock, mpsc},
    thread,
};
use usb_sync::blocking_mutex::{
    Mutex,
    raw::{ConstInit, PanicRawMutex, ScopedRawMutex},
};

const HID: usize = 3;
static CLAIMED: AtomicBool = AtomicBool::new(false);
static CONTROLLER: IsrCriticalSection = IsrCriticalSection::new();

struct InterruptLock(PanicRawMutex);

impl ConstInit for InterruptLock {
    const INIT: Self = Self(PanicRawMutex::new());
}

// SAFETY: The controller guard excludes both cores and the interrupt, and the inner lock prevents a second mutable borrow on the same core.
unsafe impl ScopedRawMutex for InterruptLock {
    fn try_with_lock<R>(&self, f: impl FnOnce() -> R) -> Option<R> {
        let _guard = CONTROLLER.enter();
        self.0.try_with_lock(f)
    }

    fn with_lock<R>(&self, f: impl FnOnce() -> R) -> R {
        let _guard = CONTROLLER.enter();
        self.0.with_lock(f)
    }

    fn is_locked(&self) -> bool {
        self.0.is_locked()
    }
}

static ENDPOINT_LOCK: InterruptLock = InterruptLock::INIT;
static ENDPOINTS: StateStorage<16, &InterruptLock> = StateStorage::new(&ENDPOINT_LOCK);
static PORT: LazyLock<Mutex<InterruptLock, Port>> = LazyLock::new(|| Mutex::new(Port::default()));

#[derive(Default)]
struct Port {
    usb: Usb,
    blocked: bool,
    armed: Option<u32>,
}

impl Port {
    fn event(&mut self, event: Event) {
        match event {
            Event::Reset | Event::Detached | Event::Suspend | Event::Configured => {
                self.armed = None;
                self.blocked = event != Event::Configured;
            }
            Event::Resume => self.blocked = false,
            Event::Line(_) => {}
        }
        self.usb.event(event);
    }

    fn ready(&self) -> bool {
        !self.blocked && self.usb.ready()
    }
}

fn registers() -> Otg {
    // SAFETY: the chip maps its high-speed controller here, and the USB task owns that controller.
    unsafe { Otg::from_ptr(sys::DR_REG_USB2_BASE as *mut ()) }
}

fn turnaround(_: Dspd) -> u8 {
    if registers().gusbcfg().read().phyif() {
        5
    } else {
        9
    }
}

fn wait_for(condition: impl Fn() -> bool) -> Result<(), EspError> {
    for _ in 0..10_000 {
        if condition() {
            return Ok(());
        }
        // SAFETY: the ROM delay takes a count in microseconds and retains no state.
        unsafe { sys::esp_rom_delay_us(1) };
    }
    Err(EspError::from_infallible::<{ sys::ESP_ERR_TIMEOUT }>())
}

fn discard(r: Otg, index: usize) -> bool {
    let ctl = r.diepctl(index);
    let status = r.diepint(index);
    let fifo = ctl.read().txfnum();
    if fifo == 0 || r.grstctl().read().txfflsh() {
        return false;
    }
    if ctl.read().epena() {
        ctl.modify(|w| w.set_snak(true));
        if !(0..128).any(|_| status.read().inepne() || !ctl.read().epena()) {
            return false;
        }
        if ctl.read().epena() {
            ctl.modify(|w| {
                w.set_snak(true);
                w.set_epdis(true);
            });
            if !(0..128).any(|_| status.read().epdisd() || !ctl.read().epena()) {
                return false;
            }
        }
    }
    status.write(|w| {
        w.set_epdisd(true);
        w.set_xfrc(true);
        w.set_toc(true);
    });
    r.grstctl().write(|w| {
        w.set_txfnum(fifo);
        w.set_txfflsh(true);
    });
    (0..128).any(|_| !r.grstctl().read().txfflsh())
}

fn configure(r: Otg) -> Result<(), EspError> {
    if matches!(r.snpsid().read(), 0 | u32::MAX) {
        return Err(EspError::from_infallible::<{ sys::ESP_ERR_NOT_FOUND }>());
    }
    r.gahbcfg().modify(|w| w.set_gint(false));
    let wide = r.hwcfg4().read().utmi_phy_data_width() != 0;
    r.gusbcfg().modify(|w| {
        w.set_physel(false);
        w.set_ulpi_utmi_sel(false);
        w.set_phyif(wide);
    });
    wait_for(|| r.grstctl().read().ahbidl())?;
    r.grstctl().write(|w| w.set_csrst(true));
    wait_for(|| {
        let status = r.grstctl().read();
        !status.csrst() || status.csrstdone()
    })?;
    r.grstctl().modify(|w| w.set_csrst(false));
    wait_for(|| r.grstctl().read().ahbidl())?;
    r.gusbcfg().modify(|w| {
        w.set_fdmod(true);
        w.set_trdt(if wide { 5 } else { 9 });
    });
    wait_for(|| !r.gintsts().read().cmod())
}

unsafe extern "C" fn interrupt(_: *mut c_void) {
    let r = registers();
    let mask = r.diepmsk().read();
    r.diepmsk().modify(|w| w.set_xfrcm(false));
    PORT.lock(|port| {
        let bus = r.gintsts().read();
        if bus.usbrst() || bus.usbsusp() || (bus.otgint() && r.gotgint().read().sedet()) {
            port.blocked = true;
            port.armed = None;
        }
        for index in 0..=4 {
            let status = r.diepint(index).read();
            if status.xfrc() {
                r.diepint(index).write(|w| w.set_xfrc(true));
            }
            if index == HID
                && (status.xfrc() || status.toc() || status.epdisd())
                && let Some(token) = port.armed.take()
            {
                port.usb
                    .complete(token, status.xfrc() && !status.toc() && !status.epdisd());
            }
        }
    });
    // SAFETY: the task keeps the endpoint storage and buffers alive for the duration of the interrupt registration.
    unsafe { embassy_usb_synopsys_otg::on_interrupt(r, &ENDPOINTS.as_state()) };
    r.diepmsk().write_value(mask);
}

fn start_controller() -> Result<(), EspError> {
    let config = sys::usb_phy_config_t {
        controller: sys::usb_phy_controller_t_USB_PHY_CTRL_OTG,
        target: sys::usb_phy_target_t_USB_PHY_TARGET_UTMI,
        otg_mode: sys::usb_otg_mode_t_USB_OTG_MODE_DEVICE,
        otg_speed: sys::usb_phy_speed_t_USB_PHY_SPEED_HIGH,
        ext_io_conf: ptr::null(),
        otg_io_conf: ptr::null(),
    };
    let mut phy = ptr::null_mut();
    // SAFETY: the driver copies the board configuration and returns one transceiver handle.
    esp!(unsafe { sys::usb_new_phy(&config, &raw mut phy) })?;
    configure(registers())
        .and_then(|()| {
            // SAFETY: the handler uses static state and needs no context pointer.
            esp!(unsafe {
                sys::esp_intr_alloc(
                    sys::periph_interrupt_t_ETS_USB_OTG_INTR_SOURCE as i32,
                    sys::ESP_INTR_FLAG_LOWMED as i32,
                    Some(interrupt),
                    ptr::null_mut(),
                    ptr::null_mut(),
                )
            })
        })
        .inspect_err(|_| {
            // SAFETY: setup failed before an interrupt handler took the transceiver.
            unsafe { sys::usb_del_phy(phy) };
        })
}

fn serve(started: mpsc::SyncSender<Result<(), EspError>>) {
    let _port = LazyLock::force(&PORT);
    if let Err(error) = start_controller() {
        let _ = started.send(Err(error));
        return;
    }
    let regs = registers();
    let mut receive = [0; 2 * 512 + 64];
    let instance = OtgInstance {
        regs,
        state: ENDPOINTS.as_state(),
        fifo_depth_words: 1024,
        phy_type: PhyType::InternalHighSpeed,
        extra_rx_fifo_words: 30,
        tx_fifo_count: 8,
        hclk_gating: false,
        calculate_trdt_fn: turnaround,
    };
    let driver = Driver::new(&mut receive, instance, Config::default());
    let mut event = |change| PORT.lock(|port| port.event(change));
    let mut buffers = Buffers::new(&mut event);
    let mut composite = build(driver, &mut buffers);
    let mut run = pin!(composite.device.run());
    let _ = poll_once(run.as_mut());
    let _ = started.send(Ok(()));
    block_on(async {
        loop {
            let _ = poll_once(run.as_mut());
            PORT.lock(|port| {
                if !port.usb.discard_pending(|index| discard(regs, index)) || !port.ready() {
                    return;
                }
                let endpoint = regs.diepctl(HID).read();
                let idle =
                    !endpoint.epena() && !endpoint.stall() && !regs.diepint(HID).read().xfrc();
                if let Some(token) = composite.interfaces.service(&mut port.usb, idle) {
                    port.armed = Some(token);
                }
            });
            Timer::after_millis(1).await;
        }
    });
}

#[derive(Debug, Clone, Copy)]
pub struct UsbDevice(());

impl UsbDevice {
    pub fn start() -> Result<Self, EspError> {
        if CLAIMED.swap(true, Ordering::AcqRel) {
            return Err(EspError::from_infallible::<{ sys::ESP_ERR_INVALID_STATE }>());
        }
        let (started, result) = mpsc::sync_channel(1);
        let launched = thread::Builder::new()
            .name("usb".into())
            .stack_size(32 * 1024)
            .spawn(move || serve(started))
            .map_err(|_| EspError::from_infallible::<{ sys::ESP_ERR_NO_MEM }>())
            .and_then(|_| {
                result
                    .recv()
                    .unwrap_or(Err(EspError::from_infallible::<{ sys::ESP_FAIL }>()))
            });
        launched.inspect_err(|_| CLAIMED.store(false, Ordering::Release))?;
        Ok(Self(()))
    }

    pub fn mounted(&self) -> bool {
        PORT.lock(|port| port.usb.mounted())
    }

    pub fn ready(&self) -> bool {
        PORT.lock(|port| port.ready())
    }

    pub fn counts(&self) -> Counts {
        PORT.lock(|port| port.usb.counts())
    }

    pub fn report(&self, report: Report, downs: u32) -> bool {
        PORT.lock(|port| {
            port.ready()
                && port
                    .usb
                    .queue_report(report.id() as u8, report.payload().as_bytes(), downs)
        })
    }

    pub fn abandon(&self) {
        PORT.lock(|port| {
            port.armed = None;
            port.usb.abandon();
        });
    }

    pub fn midi_dropped(&self) -> u32 {
        PORT.lock(|port| port.usb.midi_dropped())
    }

    pub fn midi(&self, packets: &[[u8; 4]], downs: u32) -> bool {
        PORT.lock(|port| !port.blocked && port.usb.queue_midi(packets, downs))
    }

    pub fn serial_epoch(&self) -> Option<u32> {
        PORT.lock(|port| port.usb.serial_epoch(port.blocked))
    }

    pub fn serial_departures(&self) -> u32 {
        PORT.lock(|port| port.usb.departures())
    }

    pub fn serial_read(&self, chunk: &mut [u8; SERIAL_CHUNK]) -> Option<(usize, u32)> {
        PORT.lock(|port| {
            if port.blocked {
                return None;
            }
            let data = port.usb.read()?;
            chunk[..data.len()].copy_from_slice(&data);
            Some((data.len(), port.usb.departures()))
        })
    }

    pub fn serial_write(&self, bytes: &[u8], departures: u32) -> bool {
        PORT.lock(|port| !port.blocked && port.usb.write(bytes, departures))
    }
}
