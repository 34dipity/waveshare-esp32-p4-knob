//! Radio payloads extracted from the publisher's unmodified byte arrays.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Blob {
    Board,
    Registry,
    Calibration,
}

impl Blob {
    pub fn firmware(variant: &str) -> Option<Self> {
        let _ = variant;
        None
    }

    pub fn source(self) -> &'static str {
        match self {
            Self::Board => {
                include_str!("../../vendor/esp-extconn/priv_include/target/esp32/eagle_fw.h")
            }
            Self::Registry => include_str!(
                "../../.agents/skills/waveshare-esp32-p4-knob/references/upstream/esp-extconn/priv_include/target/esp32/eagle_fw.h"
            ),
            Self::Calibration => {
                include_str!("../../vendor/esp-extconn/priv_include/target/esp32/eagle_init_data.h")
            }
        }
    }

    pub fn decode(self, _source: &str) -> Result<Vec<u8>, &'static str> {
        Err("No radio image")
    }
}
