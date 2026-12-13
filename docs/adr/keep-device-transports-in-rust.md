---
date: 2026-12-13
---

# Keep device transports in Rust

## Status

Proposed.

## Context

A USB write fills a [send buffer](https://docs.rs/embassy-usb-synopsys-otg/0.5.0/src/embassy_usb_synopsys_otg/lib.rs.html).
A later interrupt reports delivery.
The [radio](run-firmware-on-esp-idf-for-the-coprocessor-radio.md) requires Espressif libraries.

## Decision

Write transports in Rust.
Confine foreign calls to `firmware/src/ffi`.

Keep OS scheduling, sockets, and windows until Rust supports each platform.
`ESP-IDF` boots the chip and [recovers update slots](https://docs.espressif.com/projects/esp-idf/en/v5.5.6/esp32p4/api-reference/system/ota.html) until a replacement preserves rollback.
Keep `NVS` until migration preserves settings and bonds.
Peripheral drivers control clocks and pins until Rust drivers support the board wiring.

Keep Wi-Fi and Bluetooth stacks until replacements support the coprocessor.
The [radio images](https://github.com/espressif/esp-extconn) require replacements with compatible protocols.

## Alternatives

Retaining C would preserve hardware coverage but duplicate test adapters.

## Consequences

Rust must track pending transfers across disconnects.

## Confirmation

Check dependency trees, compiler inputs, and linked symbols for each variant.
Compare both USB speeds and replay disconnects on the host.
Revisit exceptions after hardware tests.
