#![expect(
    unsafe_code,
    reason = "the board shares one host through the peripheral driver"
)]

use esp_idf_svc::sys::{self, EspError, esp};
use p4knob_bsp::{
    card::{Claim, Controller, Driver, Media, REGULATOR_CHANNEL, Slot},
    fat::{Disk, Fault, Sector},
    pins::{self, Wire},
    sdio::{Bus, Fault as LinkFault, Function},
};
use std::{ptr, thread, time::Duration};

struct Host(sys::sd_pwr_ctrl_handle_t, bool);

// SAFETY: The controller lock serializes access to the handle across both threads.
unsafe impl Send for Host {}

#[expect(
    clippy::disallowed_types,
    reason = "the driver requires one sleeping lock across both slots and their blocking bus transactions"
)]
static HOST: std::sync::Mutex<Controller<Host>> =
    std::sync::Mutex::new(Controller::new(Host(ptr::null_mut(), false)));

fn host() -> std::sync::MutexGuard<'static, Controller<Host>> {
    HOST.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn error(fault: Claim<EspError>) -> EspError {
    match fault {
        Claim::Busy => EspError::from_infallible::<{ sys::ESP_ERR_INVALID_STATE }>(),
        Claim::Failed(error) => error,
    }
}

fn slot_config(slot: Slot) -> sys::sdmmc_slot_config_t {
    let (clock, command, data) = match slot {
        Slot::Card => (pins::CARD_CLOCK, pins::CARD_COMMAND, pins::CARD_DATA),
        Slot::Radio => (pins::RADIO_CLOCK, pins::RADIO_COMMAND, pins::RADIO_DATA),
    };
    let gpio = |wire: Wire| wire.pin.number() as sys::gpio_num_t;
    let [d0, d1, d2, d3] = data.map(gpio);
    sys::sdmmc_slot_config_t {
        clk: gpio(clock),
        cmd: gpio(command),
        d0,
        d1,
        d2,
        d3,
        d4: -1,
        d5: -1,
        d6: -1,
        d7: -1,
        __bindgen_anon_1: sys::sdmmc_slot_config_t__bindgen_ty_1 { cd: -1 },
        __bindgen_anon_2: sys::sdmmc_slot_config_t__bindgen_ty_2 { wp: -1 },
        width: 4,
        flags: 0,
    }
}

impl Driver for Host {
    type Error = EspError;

    fn start(&mut self) -> Result<(), EspError> {
        if self.0.is_null() {
            let config = sys::sd_pwr_ctrl_ldo_config_t {
                ldo_chan_id: i32::from(REGULATOR_CHANNEL),
            };
            let mut supply = ptr::null_mut();
            // SAFETY: The driver reads the channel and writes a fresh handle during the call.
            esp!(unsafe { sys::sd_pwr_ctrl_new_on_chip_ldo(&config, &mut supply) })?;
            self.0 = supply;
        }
        // SAFETY: The lock protects the controller and no slot has started.
        if let Err(error) = esp!(unsafe { sys::sdmmc_host_init() }) {
            self.stop(false)?;
            return Err(error);
        }
        self.1 = true;
        Ok(())
    }

    fn open(&mut self, slot: Slot) -> Result<(), EspError> {
        let config = slot_config(slot);
        // SAFETY: The controller holds the supply and the slot has no other user.
        esp!(unsafe { sys::sdmmc_host_init_slot(slot as i32, &config) })
    }

    fn close(&mut self, slot: Slot) -> Result<(), EspError> {
        // SAFETY: The slot has finished its last transaction and still holds the supply.
        esp!(unsafe { sys::sdmmc_host_deinit_slot(slot as i32) })?;
        #[cfg(esp_idf_version_major = "6")]
        if slot == Slot::Card {
            const D3: usize = 3;
            let mask = 1_u64 << pins::CARD_DATA[D3].pin.number();
            // SAFETY: The card slot closed under the host lock and its D3 pin belongs to no other device.
            unsafe { sys::esp_gpio_revoke(mask) };
        }
        Ok(())
    }

    fn stop(&mut self, empty_host: bool) -> Result<(), EspError> {
        if empty_host && self.1 {
            // SAFETY: The first slot failed to open and no transaction can run.
            esp!(unsafe { sys::sdmmc_host_deinit() })?;
        }
        self.1 = false;
        // SAFETY: The controller returned its last slot and holds the regulator handle.
        esp!(unsafe { sys::sd_pwr_ctrl_del_on_chip_ldo(self.0) })?;
        self.0 = ptr::null_mut();
        Ok(())
    }
}

#[cfg(esp_idf_version_major = "6")]
extern "C" fn wait_for_slot(slot: i32, ticks: u32) -> i32 {
    if slot != Slot::Radio as i32 {
        return sys::ESP_ERR_INVALID_ARG;
    }
    // SAFETY: The radio worker holds the initialized slot throughout the callback.
    let handle = unsafe { sys::sdmmc_get_slot_handle(slot) };
    if handle.is_null() {
        return sys::ESP_ERR_INVALID_STATE;
    }
    // SAFETY: The worker cannot release the slot until the wait returns.
    unsafe { sys::sd_host_slot_wait_io_int(handle, ticks) }
}

fn configuration(slot: Slot, supply: sys::sd_pwr_ctrl_handle_t) -> sys::sdmmc_host_t {
    const WIDTH_FOUR: u32 = 1 << 1;
    const WIDTH_ONE: u32 = 1;
    const DDR: u32 = 1 << 4;
    const SLOT_DEINIT: u32 = 1 << 5;
    sys::sdmmc_host_t {
        flags: SLOT_DEINIT
            | WIDTH_FOUR
            | if slot == Slot::Card {
                WIDTH_ONE | DDR
            } else {
                0
            },
        slot: slot as i32,
        max_freq_khz: sys::SDMMC_FREQ_HIGHSPEED as i32,
        io_voltage: 3.3,
        init: Some(sys::sdmmc_host_init),
        set_bus_width: Some(sys::sdmmc_host_set_bus_width),
        get_bus_width: Some(sys::sdmmc_host_get_slot_width),
        set_bus_ddr_mode: Some(sys::sdmmc_host_set_bus_ddr_mode),
        set_card_clk: Some(sys::sdmmc_host_set_card_clk),
        set_cclk_always_on: Some(sys::sdmmc_host_set_cclk_always_on),
        do_transaction: Some(sys::sdmmc_host_do_transaction),
        __bindgen_anon_1: sys::sdmmc_host_t__bindgen_ty_1 {
            deinit_p: Some(sys::sdmmc_host_deinit_slot),
        },
        io_int_enable: Some(sys::sdmmc_host_io_int_enable),
        #[cfg(esp_idf_version_major = "5")]
        io_int_wait: Some(sys::sdmmc_host_io_int_wait),
        #[cfg(esp_idf_version_major = "6")]
        io_int_wait: Some(wait_for_slot),
        get_real_freq: Some(sys::sdmmc_host_get_real_freq),
        set_input_delay: Some(sys::sdmmc_host_set_input_delay),
        #[cfg(esp_idf_version_major = "6")]
        set_input_delayline: Some(sys::sdmmc_host_set_input_delayline),
        unaligned_multi_block_rw_max_chunk_size: 16,
        pwr_ctrl_handle: supply,
        check_buffer_alignment: Some(sys::sdmmc_host_check_buffer_alignment),
        is_slot_set_to_uhs1: Some(sys::sdmmc_host_is_slot_set_to_uhs1),
        ..Default::default()
    }
}

struct Device {
    slot: Slot,
    card: sys::sdmmc_card_t,
    _aligned: Dma<512>,
}

impl Drop for Device {
    fn drop(&mut self) {
        if let Err(fault) = host().release(self.slot) {
            log::error!("SD slot release failed: {fault:?}");
        }
    }
}

impl Device {
    fn open(slot: Slot) -> Result<Self, EspError> {
        let mut aligned =
            Dma::new().map_err(|_| EspError::from_infallible::<{ sys::ESP_ERR_NO_MEM }>())?;
        let mut config = {
            let mut controller = host();
            controller.claim(slot).map_err(error)?;
            configuration(slot, controller.driver().0)
        };
        config.dma_aligned_buffer = aligned.bytes().as_mut_ptr().cast();
        let mut device = Self {
            slot,
            card: sys::sdmmc_card_t::default(),
            _aligned: aligned,
        };
        let mut attempts = if slot == Slot::Radio { 10 } else { 1 };
        loop {
            let result = {
                let _guard = host();
                // SAFETY: Both structures stay live and the caller owns the initialized slot.
                esp!(unsafe { sys::sdmmc_card_init(&config, &mut device.card) })
            };
            attempts -= 1;
            match result {
                Ok(()) => return Ok(device),
                Err(error) if attempts == 0 => return Err(error),
                Err(_) => thread::sleep(Duration::from_millis(500)),
            }
        }
    }
}

pub struct Card(Device);

impl Card {
    pub fn open() -> Result<Self, Fault> {
        let device = Device::open(Slot::Card).map_err(|_| Fault::Silent)?;
        if device.card.csd.sector_size != 512 || device.card.csd.capacity <= 0 {
            return Err(Fault::Unformatted);
        }
        Ok(Self(device))
    }
}
impl Media for Card {
    fn ready(&mut self) -> bool {
        let _guard = host();
        // SAFETY: The driver reads status through the active card descriptor under the host lock.
        unsafe { sys::sdmmc_get_status(&mut self.0.card) == sys::ESP_OK }
    }
}
impl Disk for Card {
    fn sectors(&self) -> u32 {
        self.0.card.csd.capacity as u32
    }

    fn read(&mut self, index: u32, buffer: &mut Sector) -> Result<(), Fault> {
        if index >= self.sectors() {
            return Err(Fault::Silent);
        }
        let _guard = host();
        // SAFETY: The destination holds one sector of the checked size and the index lies on the card.
        esp!(unsafe {
            sys::sdmmc_read_sectors(
                &mut self.0.card,
                buffer.as_mut_ptr().cast(),
                index as usize,
                1,
            )
        })
        .map_err(|_| Fault::Silent)
    }
}

pub(crate) struct Dma<const N: usize>(std::ptr::NonNull<u8>);

impl<const N: usize> Dma<N> {
    pub(crate) fn new() -> Result<Self, LinkFault> {
        let capabilities = sys::MALLOC_CAP_DMA | sys::MALLOC_CAP_INTERNAL;
        // SAFETY: The allocator returns zeroed storage for N bytes or a null pointer.
        let bytes = unsafe { sys::heap_caps_calloc(1, N, capabilities) };
        std::ptr::NonNull::new(bytes.cast())
            .map(Self)
            .ok_or(LinkFault::NoMemory)
    }
    pub(crate) fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: The allocation holds N initialized bytes and the exclusive borrow ends before release.
        unsafe { std::slice::from_raw_parts_mut(self.0.as_ptr(), N) }
    }
}

impl<const N: usize> Drop for Dma<N> {
    fn drop(&mut self) {
        // SAFETY: The worker owns the allocation and completed every transaction before release.
        unsafe { sys::heap_caps_free(self.0.as_ptr().cast()) };
    }
}

pub(crate) struct Radio(Device);

fn command(status: i32) -> Result<(), LinkFault> {
    if status == sys::ESP_OK {
        Ok(())
    } else if status == sys::ESP_ERR_NO_MEM {
        Err(LinkFault::NoMemory)
    } else {
        Err(LinkFault::Bus(status))
    }
}

impl Radio {
    pub(crate) fn open() -> Result<Self, EspError> {
        Device::open(Slot::Radio).map(Self)
    }
}

pub fn radio_delay(ms: u32) {
    if ms == 1 {
        esp_idf_svc::hal::delay::Ets::delay_ms(ms);
    } else {
        thread::sleep(Duration::from_millis(u64::from(ms)));
    }
}

impl p4knob_bsp::coprocessor::Driver for Radio {
    fn millis(&self) -> u64 {
        crate::time::now().0 / 1000
    }
    fn delay(&mut self, ms: u32) {
        radio_delay(ms);
    }
    fn pending(&mut self, ticks: u32) -> Result<bool, LinkFault> {
        // SAFETY: The worker keeps the radio slot and interrupt handle live until the wait returns.
        let status = unsafe { sys::sdmmc_io_wait_int(&mut self.0.card, ticks) };
        if status == sys::ESP_ERR_TIMEOUT {
            return Ok(false);
        }
        command(status)?;
        Ok(true)
    }
}

impl Bus for Radio {
    fn idle(&mut self) -> Result<(), LinkFault> {
        let _guard = host();
        // SAFETY: The worker holds the radio slot during the reset command.
        command(unsafe { sys::sdmmc_send_cmd_go_idle_state(&mut self.0.card) })
    }
    fn control(&mut self, address: u32, write: Option<u8>) -> Result<u8, LinkFault> {
        let _guard = host();
        let mut value = 0;
        let status = if let Some(byte) = write {
            // SAFETY: The selected register accepts one byte and the response has one byte of storage.
            unsafe { sys::sdmmc_io_write_byte(&mut self.0.card, 0, address, byte, &mut value) }
        } else {
            // SAFETY: The response buffer spans the single byte read by the driver.
            unsafe { sys::sdmmc_io_read_byte(&mut self.0.card, 0, address, &mut value) }
        };
        command(status)?;
        Ok(value)
    }
    fn transfer(
        &mut self,
        function: Function,
        address: u32,
        write: bool,
        blocks: bool,
        buffer: &mut [u8],
    ) -> Result<(), LinkFault> {
        let len = buffer.len();
        if len == 0
            || !len.is_multiple_of(4)
            || (blocks && !len.is_multiple_of(512))
            || (!blocks && len > 512)
        {
            return Err(LinkFault::Size);
        }
        let mut flags = if write {
            sys::SD_ARG_CMD53_WRITE
        } else {
            sys::SD_ARG_CMD53_READ
        };
        if function == Function::Wifi {
            flags |= sys::SD_ARG_CMD53_INCREMENT;
        }
        if blocks {
            flags |= sys::SD_ARG_CMD53_BLOCK_MODE;
        }
        let _guard = host();
        // SAFETY: The driver checks alignment and completes the transfer before returning the borrowed buffer.
        command(unsafe {
            sys::sdmmc_io_rw_extended(
                &mut self.0.card,
                function as i32,
                address,
                flags as i32,
                buffer.as_mut_ptr().cast(),
                len,
            )
        })?;
        Ok(())
    }
}
