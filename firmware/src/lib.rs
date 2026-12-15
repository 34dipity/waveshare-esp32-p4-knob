pub mod audio;
pub mod board;
pub mod broker;
pub mod bus;
pub mod card;
pub mod console;
pub mod display;
pub mod ffi;
pub mod link;
pub mod motor;
pub mod network_time;
pub mod order;
pub mod output;
pub mod panel;
pub mod program;
pub mod radio;
pub mod sampler;
pub mod serial;
pub mod store;
pub mod time;
pub mod update;
pub mod wifi;

pub fn initialize_network_stack() -> std::io::Result<()> {
    esp_idf_svc::netif::NetifStack::initialize().map_err(std::io::Error::other)
}

const SOURCE_MARK: &str = match option_env!("KNOB_SOURCE_MARK") {
    Some(mark) => mark,
    None => "knob-source=unknown;",
};
const SOURCE_PREFIX_BYTES: usize = "knob-source=".len();

#[must_use]
pub fn source() -> &'static str {
    let mark = core::hint::black_box(SOURCE_MARK);
    mark.get(SOURCE_PREFIX_BYTES..mark.len().saturating_sub(1))
        .unwrap_or("unknown")
}
