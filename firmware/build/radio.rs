//! Radio payloads extracted from the publisher's unmodified byte arrays.

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Blob {
    Board,
    Registry,
    Calibration,
}

impl Blob {
    pub fn firmware(variant: &str) -> Option<Self> {
        match variant {
            "radio-a" | "idf61" | "emulator" => Some(Self::Board),
            "radio-b" => Some(Self::Registry),
            _ => None,
        }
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

    pub fn decode(self, source: &str) -> Result<Vec<u8>, &'static str> {
        use sha2::{Digest, Sha256};
        let digest = match self {
            Self::Board => "6ca020e5d4a73d225758ba7c61462d3d610580657d5150414d14066939db3da1",
            Self::Registry => "22a17e832b73c0408f8ab4974bf2b18b8cd28592cd032a52b7d31e60d4f75a74",
            Self::Calibration => "7c83ffcbde66978e3118399f2e51899a29a84dd45f15dceb80b212321bbe773b",
        };
        let (_, body) = source.split_once("] = {").ok_or("Missing radio array")?;
        let (data, _) = body.split_once("};").ok_or("Incomplete radio array")?;
        let bytes = data
            .trim()
            .trim_end_matches(',')
            .split(',')
            .map(|token| {
                token
                    .trim()
                    .strip_prefix("0x")
                    .and_then(|hex| u8::from_str_radix(hex, 16).ok())
                    .ok_or("Invalid radio byte")
            })
            .collect::<Result<Vec<_>, _>>()?;
        if format!("{:x}", Sha256::digest(&bytes)) != digest {
            return Err("Radio image digest mismatch");
        }
        Ok(bytes)
    }
}
