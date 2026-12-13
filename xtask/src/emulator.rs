use std::{
    ffi::OsString,
    path::{Path, PathBuf},
};

pub const ROOT: &str = "target/emulator";
pub const RELEASE: &str = "esp-develop-9.2.2-20261109";
const REPOSITORY: &str = "https://github.com/espressif/qemu";
const PROGRAM: [&str; 3] = ["qemu", "bin", "qemu-system-riscv32"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asset {
    pub os: &'static str,
    pub arch: &'static str,
    pub name: &'static str,
    pub sha256: &'static str,
}

pub const ASSETS: [Asset; 4] = [
    Asset {
        os: "macos",
        arch: "aarch64",
        name: "qemu-riscv32-softmmu-esp_develop_9.2.2_20261109-aarch64-apple-darwin.tar.xz",
        sha256: "18b6b9dc75463abce3a2f4c41feb93cc3c400938ced7d60e2cd7634622e250d7",
    },
    Asset {
        os: "macos",
        arch: "x86_64",
        name: "qemu-riscv32-softmmu-esp_develop_9.2.2_20261109-x86_64-apple-darwin.tar.xz",
        sha256: "9c5b23881f68b74138a40e687e3d1acb31f7907e5ff9b2f2ee28e5e3f963ef9e",
    },
    Asset {
        os: "linux",
        arch: "aarch64",
        name: "qemu-riscv32-softmmu-esp_develop_9.2.2_20261109-aarch64-linux-gnu.tar.xz",
        sha256: "4038e03d6e312b2372106516855a2c72eda02b49f6480917c55e56e04d958781",
    },
    Asset {
        os: "linux",
        arch: "x86_64",
        name: "qemu-riscv32-softmmu-esp_develop_9.2.2_20261109-x86_64-linux-gnu.tar.xz",
        sha256: "afa59465495295b8aa4f804768983fa30b0bbf33d0f68a047f9caa436b9164c0",
    },
];

#[must_use]
pub fn asset(os: &str, arch: &str) -> Option<&'static Asset> {
    ASSETS
        .iter()
        .find(|candidate| candidate.os == os && candidate.arch == arch)
}

#[must_use]
pub fn url(asset: &Asset) -> String {
    format!("{REPOSITORY}/releases/download/{RELEASE}/{}", asset.name)
}

#[must_use]
pub fn chosen(named: Option<OsString>, copy: &Path, copy_exists: bool) -> PathBuf {
    match named {
        Some(named) => PathBuf::from(named),
        None if copy_exists => copy.to_path_buf(),
        None => PathBuf::from(PROGRAM[2]),
    }
}

#[must_use]
pub fn installed(root: &Path) -> PathBuf {
    PROGRAM
        .iter()
        .fold(root.join(RELEASE), |path, part| path.join(part))
}
