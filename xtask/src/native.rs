pub mod link;
pub mod packages;
use std::{
    collections::BTreeSet,
    path::{Component, Path},
};

const COMPONENTS: &[&str] = &[
    "app_update",
    "bootloader",
    "bootloader_support",
    "bt",
    "cxx",
    "driver",
    "efuse",
    "esp_adc",
    "esp_app_format",
    "esp_bootloader_format",
    "esp_common",
    "esp_driver_ana_cmpr",
    "esp_driver_bitscrambler",
    "esp_driver_dma",
    "esp_driver_gpio",
    "esp_driver_gptimer",
    "esp_driver_i2c",
    "esp_driver_i2s",
    "esp_driver_ledc",
    "esp_driver_mcpwm",
    "esp_driver_parlio",
    "esp_driver_pcnt",
    "esp_driver_rmt",
    "esp_driver_sd_intf",
    "esp_driver_sdm",
    "esp_driver_sdmmc",
    "esp_driver_sdspi",
    "esp_driver_spi",
    "esp_driver_tsens",
    "esp_driver_twai",
    "esp_driver_uart",
    "esp_driver_usb_serial_jtag",
    "esp_event",
    "esp_gdbstub",
    "esp_hal_ana_conv",
    "esp_hal_cam",
    "esp_hal_clock",
    "esp_hal_dma",
    "esp_hal_gpio",
    "esp_hal_gpspi",
    "esp_hal_i2c",
    "esp_hal_i2s",
    "esp_hal_lcd",
    "esp_hal_ledc",
    "esp_hal_mcpwm",
    "esp_hal_mspi",
    "esp_hal_parlio",
    "esp_hal_pcnt",
    "esp_hal_pmu",
    "esp_hal_regi2c",
    "esp_hal_rmt",
    "esp_hal_sd",
    "esp_hal_security",
    "esp_hal_systimer",
    "esp_hal_timg",
    "esp_hal_touch_sens",
    "esp_hal_twai",
    "esp_hal_uart",
    "esp_hal_usb",
    "esp_hal_wdt",
    "esp_hid",
    "esp_hw_support",
    "esp_lcd",
    "esp_libc",
    "esp_mm",
    "esp_netif",
    "esp_partition",
    "esp_pm",
    "esp_psram",
    "esp_ringbuf",
    "esp_rom",
    "esp_security",
    "esp_stdio",
    "esp_system",
    "esp_timer",
    "esp_vfs_console",
    "esp_wifi",
    "freertos",
    "hal",
    "heap",
    "log",
    "lwip",
    "mbedtls",
    "micro-ecc",
    "newlib",
    "nvs_flash",
    "nvs_sec_provider",
    "pthread",
    "riscv",
    "sdmmc",
    "soc",
    "spi_flash",
    "vfs",
    "wpa_supplicant",
];

fn registered(file: &Path, root: &Path, out: &Path) -> bool {
    if file.components().any(|part| part == Component::ParentDir) {
        return false;
    }
    if let Ok(generated) = file.strip_prefix(out) {
        return matches!(
            generated.to_str(),
            Some(
                "main/main.c"
                    | "build/project_elf_src_esp32p4.c"
                    | "build/bootloader/project_elf_src_esp32p4.c"
                    | "build/x509_crt_bundle.S"
            )
        );
    }
    let Ok(source) = file.strip_prefix(root) else {
        return false;
    };
    let Some(component) = source.iter().next().and_then(|s| s.to_str()) else {
        return false;
    };
    if source == Path::new("usb/usb_phy.c") {
        return true;
    }
    COMPONENTS.contains(&component) && !source.to_string_lossy().contains("sntp")
}

fn input_matches(command: &str, path: &str) -> bool {
    let Some((options, input)) = command.split_once(" -c ") else {
        return false;
    };
    let source = input
        .strip_prefix('"')
        .and_then(|s| s.strip_suffix('"'))
        .unwrap_or(input);
    source == path
        && !options.split_ascii_whitespace().any(|arg| {
            matches!(
                Path::new(arg.trim_matches('"'))
                    .extension()
                    .and_then(|ext| ext.to_str()),
                Some("c" | "C" | "s" | "S" | "cpp" | "cc" | "cxx")
            )
        })
}

pub fn sources(variant: crate::firmware::Variant) -> [(&'static str, &'static str); 2] {
    use crate::firmware::Variant::{Emulator, Idf61, RadioA, RadioB};
    let app = match variant {
        RadioA | RadioB => "f9a430567fc9710794c7dafdb1036a73ba525353601e53733877f7bf5e36cfb6",
        Emulator => "b13d362ec31dc91d3490c8061812d52c4719db7450732742f2d2d3a6d686a0cc",
        Idf61 => "a13d54702ddf8b503f3c95613b1b3990030ac0cf3296862415e57d243da2a1da",
    };
    let boot = match variant {
        RadioA | RadioB | Emulator => {
            "f5850b7df0f340cf416b15a933ecce65f871c4423bfae5108de2188b59707f88"
        }
        Idf61 => "675192586df71085c02e2ce373cae61ddfa0c5a3eaefb02905e804c210103346",
    };
    [
        ("build/compile_commands.json", app),
        ("build/bootloader/compile_commands.json", boot),
    ]
}

pub struct Inputs {
    names: BTreeSet<String>,
    sources: Vec<String>,
}

impl Inputs {
    pub fn approved(mut self, expected: &str) -> Result<BTreeSet<String>, String> {
        use sha2::{Digest, Sha256};
        self.sources.sort_unstable();
        let mut hash = Sha256::new();
        for path in &self.sources {
            hash.update(path);
            hash.update(b"\n");
        }
        let actual = format!("{:x}", hash.finalize());
        if actual != expected {
            return Err(format!(
                "unregistered compiler inputs ({} paths, SHA-256 {actual}, expected {expected})",
                self.sources.len()
            ));
        }
        Ok(self.names)
    }
}

pub fn check_commands(commands: &str, components: &Path, out: &Path) -> Result<Inputs, String> {
    let entries: Vec<serde_json::Value> =
        serde_json::from_str(commands).map_err(|error| error.to_string())?;
    if entries.is_empty() {
        return Err("missing compiler inputs".into());
    }
    let mut compiled = BTreeSet::new();
    let mut sources = Vec::new();
    let mut rejected = BTreeSet::new();
    for entry in &entries {
        let path = entry["file"].as_str().ok_or("compiler input has no file")?;
        if !entry["command"]
            .as_str()
            .is_some_and(|line| input_matches(line, path))
        {
            return Err(format!("compiler command does not match {path}"));
        }
        let file = Path::new(path);
        let name = file
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("invalid compiler input")?;
        compiled.insert(name.to_owned());
        if path.contains(['\r', '\n']) {
            return Err("line break in compiler input".into());
        }
        if registered(file, components, out) {
            if let Ok(relative) = file.strip_prefix(components) {
                sources.push(format!("components/{}", relative.display()));
            } else if let Ok(relative) = file.strip_prefix(out) {
                sources.push(format!("out/{}", relative.display()));
            }
        } else {
            let relative = file.strip_prefix(components).unwrap_or(file);
            rejected.insert(
                relative
                    .iter()
                    .next()
                    .and_then(|name| name.to_str())
                    .filter(|name| !COMPONENTS.contains(name) && *name != "/")
                    .unwrap_or(path),
            );
        }
    }
    if !rejected.is_empty() {
        return Err(format!(
            "unexpected compiler inputs: {}",
            rejected.into_iter().take(32).collect::<Vec<_>>().join(", ")
        ));
    }
    Ok(Inputs {
        names: compiled,
        sources,
    })
}
