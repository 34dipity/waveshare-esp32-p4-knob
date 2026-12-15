extern crate self as log;

use std::cell::Cell;
use std::ffi::c_void;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::ptr::NonNull;

type PanelHandle = *mut c_void;
use PanelConfig as esp_lcd_dpi_panel_config_t;
use PanelHandle as SemaphoreHandle_t;
use delete_semaphore as vQueueDelete;

const ESP_ERR_INVALID_STATE: i32 = 0x103;
pub struct EspError;
impl EspError {
    fn from_infallible<const CODE: i32>() -> Self {
        Self
    }
}
impl std::fmt::Display for EspError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("injected failure")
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

thread_local! {
    static TRACE: Cell<Vec<String>> = const { Cell::new(Vec::new()) };
    static FAIL: Cell<&'static [&'static str]> = const { Cell::new(&[]) };
}

fn record(step: &str) {
    let mut events = TRACE.take();
    events.push(step.to_owned());
    TRACE.set(events);
}

fn call(step: &str) -> Result<(), EspError> {
    record(step);
    if FAIL.get().contains(&step) {
        Err(EspError)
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
        assert_eq!(events.last().map(String::as_str), Some("bus"));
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
            events
                .iter()
                .any(|line| line.contains("panel") && line.contains("injected failure")),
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
