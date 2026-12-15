---
date: 2026-12-15
---

# Pace the second core during scheduler startup

## Status

Proposed.

## Context

The board reset before `app_main` on two of six starts of the `idf61` diagnostic.
Core 0 faulted while allocating memory for the first tasks.
[Other boards](https://github.com/espressif/esp-idf/issues/19369) show similar faults, but the cause on this board remains unconfirmed.

## Decision

On framework 6.1, let core 1 check the [scheduler state](https://github.com/espressif/esp-idf/blob/v6.1/components/freertos/FreeRTOS-Kernel/tasks.c#L2382-L2440) at intervals of at least 10 microseconds while core 0 creates tasks.
Then enter the original [startup routine](https://github.com/espressif/esp-idf/blob/v6.1/components/freertos/app_startup.c#L103-L126) for its own readiness check, watchdog, interrupts, and scheduler.
Keep both cores and the standard startup on release 5.5.6.

## Alternatives

The standard loop reads a shared flag continuously.
A fixed delay before the loop can expire during task creation.
A single core would change task placement throughout the firmware.

## Consequences

The Rust adapter runs before the scheduler and depends on a framework symbol.
The build gives the original routine a distinct name without editing the framework files.

## Confirmation

Check both linked programs and repeat starts on the affected board with both cores active.
Keep the cause open because changes to the program layout can affect the failure rate.
Reconsider the adapter when the framework changes its wait loop.
