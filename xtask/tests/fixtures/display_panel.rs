extern crate self as log;

use std::cell::Cell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;
use std::{thread, time::Duration};

type PanelHandle = *mut c_void;
use PanelConfig as esp_lcd_dpi_panel_config_t;
use PanelHandle as SemaphoreHandle_t;
use delete_semaphore as vQueueDelete;

const ESP_ERR_INVALID_STATE: i32 = 0x103;
pub struct EspError(&'static str);
impl EspError {
    fn from_infallible<const CODE: i32>() -> Self {
        Self("invalid state")
    }
}
impl std::fmt::Display for EspError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "injected failure at {}", self.0)
    }
}

macro_rules! esp {
    ($result:expr) => {
        $result
    };
}

#[macro_export]
macro_rules! error {
    ($($args:tt)*) => { record(&format!($($args)*)) };
}

macro_rules! println {
    ($($args:tt)*) => { record(&format!($($args)*)) };
}

pub struct NoDpiPanel;
pub struct WithDpiPanel;
pub trait DpiPanelState {}
impl DpiPanelState for NoDpiPanel {}
impl DpiPanelState for WithDpiPanel {}
#[derive(Clone, Copy)]
struct PanelConfig;
struct LcdConfig {
    use_dma2d: bool,
    dpi_config: PanelConfig,
}

include!(env!("PANEL_DRIVER"));

struct Onboard {
    display: Option<DisplayParts>,
}

struct DisplayParts {
    regulator: (),
    link: (),
    reset: Pin,
}

struct Pin;
const PANEL_IN_RESET: Pin = Pin;

impl Pin {
    fn when(self, _: bool) -> Self {
        self
    }

    fn is_high(&self) -> bool {
        false
    }

    fn set_level(&mut self, _: bool) -> Result<(), EspError> {
        Ok(())
    }
}

enum ResetStep {
    Line { asserted: bool },
    Wait { ms: u16 },
}
const RESET: [ResetStep; 2] = [
    ResetStep::Line { asserted: false },
    ResetStep::Wait { ms: 0 },
];

struct Supply {
    regulator_millivolts: u16,
}

const LINK: Supply = Supply {
    regulator_millivolts: 0,
};

struct LdoChannelConfig;
impl LdoChannelConfig {
    fn new(_: i32) -> Self {
        Self
    }
}

struct LdoChannel;
impl LdoChannel {
    fn new(_: (), _: &LdoChannelConfig) -> Result<Self, EspError> {
        Ok(Self)
    }
}

fn link_config() {}

impl LcdDriver<'static, NoDpiPanel> {
    fn new(_: (), _: &()) -> Result<Self, EspError> {
        Ok(driver(true, None))
    }

    fn rx_param(&self, _: i32, _: &mut [u8]) -> Result<(), EspError> {
        Ok(())
    }
}

impl LcdDriver<'_, WithDpiPanel> {
    fn frame_buffer(&self) -> Result<*mut u8, EspError> {
        call("frame").map(|()| NonNull::dangling().as_ptr())
    }
}

thread_local! {
    static TRACE: Cell<Vec<String>> = const { Cell::new(Vec::new()) };
    static FAIL: Cell<&'static [&'static str]> = const { Cell::new(&[]) };
}

fn record(step: &str) {
    let mut events = TRACE.take();
    events.push(step.to_owned());
    TRACE.set(events);
}

fn call(step: &'static str) -> Result<(), EspError> {
    record(step);
    if FAIL.get().contains(&step) {
        Err(EspError(step))
    } else {
        Ok(())
    }
}

fn esp_lcd_new_panel_dpi(
    _: PanelHandle,
    _: *mut PanelConfig,
    out: &mut PanelHandle,
) -> Result<(), EspError> {
    *out = NonNull::dangling().as_ptr();
    call("create")
}

fn esp_lcd_dpi_panel_enable_dma2d(_: PanelHandle) -> Result<(), EspError> {
    call("enable")
}

fn esp_lcd_dpi_panel_disable_dma2d(_: PanelHandle) -> Result<(), EspError> {
    call("disable")
}

fn esp_lcd_panel_del(_: PanelHandle) -> Result<(), EspError> {
    call("delete")
}

fn esp_lcd_panel_io_del(_: PanelHandle) -> Result<(), EspError> {
    call("io")
}

fn esp_lcd_del_dsi_bus(_: PanelHandle) -> Result<(), EspError> {
    call("bus")
}

fn delete_semaphore(_: SemaphoreHandle_t) {
    record("free")
}

fn create_binary_semaphore() -> Result<SemaphoreHandle_t, EspError> {
    call("allocate").map(|()| NonNull::dangling().as_ptr())
}

fn register_draw_done_cb(_: PanelHandle, _: SemaphoreHandle_t) -> Result<(), EspError> {
    call("register")
}

fn driver<S: DpiPanelState>(use_dma2d: bool, dpi_panel: Option<DpiPanel>) -> LcdDriver<'static, S> {
    LcdDriver {
        bus_handle: NonNull::dangling(),
        dbi_io_handle: NonNull::dangling(),
        control_panel_handle: None,
        dpi_panel,
        config: LcdConfig {
            use_dma2d,
            dpi_config: PanelConfig,
        },
        _p: PhantomData,
        _state: PhantomData,
    }
}

fn run(fail: &'static [&'static str], use_dma2d: bool) -> Vec<String> {
    FAIL.set(fail);
    let panel = driver::<NoDpiPanel>(use_dma2d, None).create_dpi_panel();
    let setup_failed = fail
        .iter()
        .any(|op| matches!(*op, "create" | "enable" | "allocate" | "register"));
    assert_eq!(panel.is_err(), setup_failed);
    drop(panel);
    TRACE.take()
}

#[test]
fn an_external_panel_keeps_control_of_its_own_copier() {
    FAIL.set(&[]);
    let panel = DpiPanel {
        handle: NonNull::dangling(),
        config_box: None,
        draw_done_sem: NonNull::dangling().as_ptr(),
    };
    drop(driver::<WithDpiPanel>(true, Some(panel)));
    assert_eq!(TRACE.take(), ["delete", "free", "io", "bus"]);
}

#[test]
fn cleanup_releases_acquired_resources_in_order() {
    assert_eq!(run(&["create"], true), ["create", "io", "bus"]);
    assert_eq!(
        run(&[], false),
        [
            "create", "allocate", "register", "delete", "free", "io", "bus"
        ]
    );
    assert_eq!(
        run(&[], true),
        [
            "create", "enable", "allocate", "register", "disable", "delete", "free", "io", "bus"
        ]
    );
    assert_eq!(
        run(&["enable"], true),
        ["create", "enable", "delete", "io", "bus"]
    );
    assert_eq!(
        run(&["allocate"], true),
        [
            "create", "enable", "allocate", "disable", "delete", "io", "bus"
        ]
    );
    assert_eq!(
        run(&["register"], true),
        [
            "create", "enable", "allocate", "register", "disable", "delete", "free", "io", "bus"
        ]
    );
}

#[test]
fn cleanup_reports_a_failed_disable_even_when_the_panel_can_close() {
    for faults in [
        &["disable"][..],
        &["allocate", "disable"],
        &["register", "disable"],
    ] {
        let events = run(faults, true);
        assert!(
            events
                .iter()
                .any(|line| line.contains("DMA2D") && line.contains("injected failure")),
            "{events:?}"
        );
        assert!(
            matches!(&events[..], [.., last_release, report]
                if last_release == "bus" && report.contains("restart") && report.contains("injected failure at disable")),
            "{events:?}"
        );
    }
}

#[test]
fn a_live_panel_keeps_its_semaphore_and_bus_on_delete_failure() {
    for faults in [
        &["delete"][..],
        &["disable", "delete"],
        &["enable", "delete"],
        &["register", "delete"],
        &["allocate", "delete"],
    ] {
        let events = run(faults, true);
        assert!(
            events.iter().any(|line| line.contains("panel")
                && line.contains("injected failure")
                && line.contains("restart")),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|op| matches!(op.as_str(), "free" | "io" | "bus")),
            "{events:?}"
        );
    }
}

fn onboard() -> Onboard {
    Onboard {
        display: Some(DisplayParts {
            regulator: (),
            link: (),
            reset: Pin,
        }),
    }
}

#[test]
fn a_second_probe_needs_a_restart_without_touching_the_panel() {
    let mut board = Onboard { display: None };
    assert!(board.display().is_err());
    let events = TRACE.take();
    assert!(
        matches!(&events[..], [line] if line.contains("restart")),
        "{events:?}"
    );
}

#[test]
fn a_live_control_panel_keeps_the_bus_and_command_channel() {
    FAIL.set(&["delete"]);
    let mut link = driver::<NoDpiPanel>(false, None);
    link.control_panel_handle = Some(NonNull::dangling().as_ptr());
    drop(link);
    let events = TRACE.take();
    assert!(
        matches!(&events[..], [op, line] if op == "delete" && line.contains("restart")),
        "{events:?}"
    );
}

#[test]
fn a_frame_buffer_is_reported_only_after_the_probe_releases_the_bus() {
    FAIL.set(&[]);
    let mut board = onboard();
    assert!(board.display().is_ok());
    let events = TRACE.take();
    assert!(
        events.ends_with(&[
            "bus".to_owned(),
            format!(
                "display frame buffer at {:p}",
                NonNull::<u8>::dangling().as_ptr()
            )
        ]),
        "{events:?}"
    );
    assert!(board.display.is_none());
}

#[test]
fn a_probe_that_cannot_release_the_display_requires_a_restart() {
    for (faults, cause) in [
        (&["disable", "delete"][..], "delete"),
        (&["delete"], "delete"),
        (&["io"], "io"),
        (&["bus"], "bus"),
        (&["frame", "delete"], "frame"),
        (&["register", "delete"], "register"),
    ] {
        FAIL.set(faults);
        let mut board = onboard();
        let error = board.display().err().map(|error| error.0);
        let events = TRACE.take();
        assert_eq!(
            error,
            Some(cause),
            "{faults:?} returned {error:?}: {events:?}"
        );
        assert!(
            events.iter().any(|line| line.contains("restart")),
            "{events:?}"
        );
        assert!(
            !events
                .iter()
                .any(|line| line.starts_with("display frame buffer")),
            "{events:?}"
        );
        assert_eq!(
            events.iter().filter(|op| *op == "delete").count(),
            1,
            "{events:?}"
        );
        if !faults.contains(&"bus") {
            assert!(!events.iter().any(|op| op == "bus"), "{events:?}");
        }
        assert!(board.display().is_err());
        assert!(!TRACE.take().iter().any(|op| op == "create"));
    }
}

#[test]
fn a_failed_copier_shutdown_fails_the_probe_even_if_the_bus_closes() {
    FAIL.set(&["disable"]);
    let error = onboard().display().err().map(|error| error.0);
    let events = TRACE.take();
    assert_eq!(error, Some("disable"), "{events:?}");
    assert_eq!(
        events.iter().filter(|op| *op == "bus").count(),
        1,
        "{events:?}"
    );
    assert!(
        !events
            .iter()
            .any(|line| line.starts_with("display frame buffer")),
        "{events:?}"
    );
}
