# Development

Read [.agents/skills/waveshare-esp32-p4-knob/SKILL.md](.agents/skills/waveshare-esp32-p4-knob/SKILL.md) before changing device behavior, rendering, the simulator, or hardware adapters.
The hardware reference applies to the Waveshare `ESP32-P4-Knob-Touch-AMOLED-1.75` alone.
Read the skill's preserved source catalog before following publisher links.
Keep upstream source bytes and notices intact.
Put interpretations in authored references.
Keep physical validation separate from host tests and compiler results.

Run project tools through `mise x -- just`.
Keep decisions in `device-core`, drawing in `device-ui`, and peripheral effects in adapters.
Keep `unsafe` inside the registered foreign function directory of the firmware workspace.
Use English for code, documentation, and interface text.
Use black and white for the interface.
Prohibit optional comments in project code, tests, and configuration.
Keep required safety arguments beside unsafe operations in `firmware/src/ffi`, legal notices, and directives that the interpreter or build requires.
Put usage instructions and design decisions in the project documentation.
Preserve generated files and publisher sources through their existing workflows.

Run a failing behavioral test before changing a contract.
Run `mise x -- just check` before delivery.
Record an unavailable check as unavailable.
For every discovered defect, identify the violated contract and why the existing checks missed it.
Repair the shared enforcement boundary and test the affected transition family.

Keep README and license files generated from `repository.toml`.
Keep hardware source provenance in the skill's `references/sources.toml`.
Preserve third-party notices.
Don't commit, push, publish, or flash a device without an explicit instruction.
