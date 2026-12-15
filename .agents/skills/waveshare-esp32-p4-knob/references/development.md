# Development contracts

## Workspace

The root workspace holds host tools and portable crates on stable Rust 1.99.1 with the 2024 edition.
`xtask` owns development commands and validation.
`rust-toolchain.toml` and `mise.toml` pin the compiler and command versions, and `Cargo.lock` pins dependency resolutions.
Every dependency pins an exact version.
The workspace lint table forbids unsafe code and denies panics, unwraps, and wildcard matches on enumerations.
`clippy.toml` disallows heap indirection and shared mutation types, so a necessary use needs an item-scoped expectation with a reason.
The root workspace excludes the firmware, the fuzz targets, and vendored crates, which keep their own lockfiles.
The firmware gates build with `--locked`, so a new path dependency of a crate that the firmware uses enters `firmware/Cargo.lock` through `cargo metadata --offline --format-version 1` in `firmware`.
That command adds the new package and keeps every other resolution, and its `--no-deps` form writes nothing.
The [decision records](../../../../docs/adr) define the architecture that later changes build.

## Portable core

`crates/device-core` is a `no_std` crate without dependencies, and every device decision belongs there.
Its knob decoder turns timestamped switch samples into steps.
Its report model owns the report descriptor, the report identifiers, and the report encoders for every link.
The USB stack, Bluetooth profile, and emulator probe read the same descriptor from the core.
`xtask` derives the probe's expected reports from the core's layouts.
`App::transition` takes one event and returns the next state with one effect record.
The record holds at most one report to send, one haptic tick with its strength, one signal of an end, one view to show, and one light of the panel.
It holds at most one sound for the speaker, which is the signal of an end or a tick with the loudness in effect.
The sound module turns a row of tones into samples, with a parabola for each half wave and a ramp at both ends of a tone.
It also holds at most one set of instrument messages, which is one message or the note-on and note-off of one note.
It also holds at most one step or press of the dial of a host and whether the `PWR` key closed that dial.
It also holds at most one event for the dial entity of Home Assistant, which a binding of the action `Assistant` publishes.
That action takes one event for each detent, so the acceleration of a layer leaves its events alone.
The [light decision record](../../../../docs/adr/dim-and-turn-off-the-panel-and-wake-it-without-an-action.md) states how the core dims, darkens, and wakes the panel.
It also holds the settings in effect and the kept settings at most once, so a transition allocates nothing and can't exceed it.
The core names the view of the panel, and the [view decision record](../../../../docs/adr/name-the-view-of-the-panel-in-the-core.md) states why.
The view is one layer, the ring menu, a list, the values of one setting, or a page of soft keys, each with its highlight.
A list is the system list, the settings list, the display list, the device list, or the diagnostics list.
It can also be the tool list, the timers list, the wireless list, or the Bluetooth list.
The view can also be the battery view or one diagnostics sheet.
It can also be the dial of a host, which takes the place of the layer view.
The sheet `Gauges` counts among those sheets, and the tool list opens it.
It can also be the readout of one tool, which names its time in whole seconds, so the view changes with each second that the panel has to show.
The [tools decision record](../../../../docs/adr/reach-the-tools-from-the-system-list-and-run-them-with-the-side-keys.md) states how a person reaches the tools and meets an end.
An end shows over the screen under it, so a change of that screen keeps the end, and the core moves the tools at the instant of each event.
The [navigation decision record](../../../../docs/adr/reach-every-screen-with-the-knob-and-the-two-side-keys.md) states how a person moves between views.
One function of the core changes the screen, and it closes the gestures of the earlier screen first.
The core holds the kept settings and the highlighted value of one setting.
The [settings decision record](../../../../docs/adr/preview-a-setting-in-the-core-and-write-it-when-a-key-keeps-it.md) states why the core previews a value and the runtime writes it.
A setting offers its values as a short list, and the interface crate holds the words of each value.
The Message Queuing Telemetry Transport (MQTT) module writes the topics and payloads that announce the dial to Home Assistant.
The [dial decision record](../../../../docs/adr/report-each-detent-and-tap-as-an-event-of-one-home-assistant-entity.md) states why each detent and tap is an event of one entity.
A node identifier takes 1 through 32 bytes of `[a-zA-Z0-9_-]`, the topic characters of Home Assistant, and the bound of 32 bytes is a choice of the core.
The module escapes the quotation mark, the reverse solidus, and each control character of a caller text, as section 7 of RFC 8259 requires for a JSON string.
It reads the status of Home Assistant as `online` or `offline` alone.
A topic of a node takes at most 60 bytes, the discovery topic of the longest node.
An event payload takes at most 33 bytes, the payload of a counterclockwise step.
A test pins both capacities, and the broker task sizes its buffers by them.
The node of a knob is `p4knob-` and the last three bytes of the address of its chip in lowercase hexadecimal, and Home Assistant shows it as `P4 knob` and the same digits.
The broker session of the core decides each start, restart, stop, and announcement of the client from the kept broker, the link, the client, and Home Assistant.
A kept broker starts a client once the link comes up, and the client then runs through lost links and lost connections until a forget.
A broker that a host keeps while a client runs restarts the client, and each connection and each `online` of Home Assistant under a connection asks for the announcement.
A late report of a stopped client moves no session.
The [announcement decision record](../../../../docs/adr/announce-the-dial-at-each-broker-connection-and-each-home-assistant-start.md) states why the knob announces at each connection and never retains its discovery payload.
The Wi-Fi module holds the credentials of one network: a network name with a passphrase, or a network name alone for an open network.
A network name holds 1 to 32 octets other than zero.
The [802.11-2020 management information base](https://www.ieee802.org/11/MIB/802.11-2020mib.txt) gives `dot11DesiredSSID` 0 to 32 octets, and an empty name stands for every network there.
The station configuration `wifi_sta_config_t` of the framework holds a name of 32 bytes without a length field, as `esp_wifi_types_generic.h` of release `v5.5.6` declares it.
The configuration of an access point beside it adds `ssid_len`, and the vendored `esp-idf-svc` writes a zero byte after a shorter name, so a zero octet would end the name there.
A passphrase holds 8 to 63 characters from 32 to 126, or a raw key as 64 hexadecimal digits.
Section 4.3.5.4 of the [Wi-Fi Easy Connect Specification v3.0](https://www.wi-fi.org/system/files/Wi-Fi_Easy_Connect_Specification_v3.0.pdf) states both forms for WPA2-Personal.
No session has read the pass-phrase annex of the 802.11 standard itself, so its rule came from a quotation alone.
A [NetworkManager list post](https://lists.gnome.org/archives/networkmanager-list/2012-December/msg00039.html) quotes the length of 8 to 63 and the range from 32 to 126 from annex M.4 of the 2012 edition.
Section 8.1 of the [WPA3 Specification v4.0](https://www.wi-fi.org/system/files/WPA3%20Specification%20v4.0.pdf) lets a password for Simultaneous Authentication of Equals (SAE) alone hold any octets.
The core reaches no network of WPA3-Personal Only Mode whose password fits neither form.
Section 2.3 of the [deployment guide](https://www.wi-fi.org/system/files/WPA3%20and%20Wi-Fi%20Enhanced%20Open%20Deployment%20Guide%20v1.1.pdf) uses a raw key with WPA2-Personal alone.
The debug forms of the credentials show lengths alone, no display form exists, and a fault names no byte of a name or a passphrase.
`Credentials::reveal` hands the bytes to the radio adapter, and the record encoder is the only other way out.
`Credentials::lengths` gives the octets of the name and the characters of the passphrase, which a log shows in place of the bytes.
The core accepts a name that isn't UTF-8, which the `&str` name and password of the vendored `esp-idf-svc` can't carry.
The radio adapter writes the octets of the name and the passphrase into the station configuration of the framework through `ffi/station.rs` for that reason.
The station of the Wi-Fi module reads the events of the radio and the answers of the clock.
It decides when to join, when to wait, and when to ask for the time.
It also decides when the link counts as up or lost.
It starts unset, kept credentials join at once from every state, and a forget leaves the network from every state but the unset one.
A failed join waits 2 s after the first failure of a row and doubles the wait with each later failure up to 300 s.
The end of a wait joins again.
A joined link counts as up and asks for the clock at once, and a lost link joins again at once without a counted failure.
A report that the state no longer awaits changes nothing, so a late report of the radio or a late answer of the clock moves no link.
The station holds no instant, because the core names each wait as a length and the runtime reports its end.
A synchronization that gave the time waits 3,600 s, the default 3,600,000 ms of `LWIP_SNTP_UPDATE_DELAY` in release `v5.5.6`, and then asks for the clock again.
A failed synchronization waits as a failed join does, and the end of the wait asks again.
The link counts its failed synchronizations in a row while it stays up, and a loss or a forget drops the count with the link.
The update module checks the first 288 bytes of an app image before an over-the-air update writes it.
It follows `esp_app_format.h` and `esp_app_desc.h` of release `v5.5.6`, and release `v6.1` keeps each field that it reads in its place.
It refuses another magic, a chip other than `0x0012`, a chip revision outside the revisions of the image, and a segment count outside 1 to 16.
A highest revision of 0 or 0xFFFF sets no bound, as `IS_FIELD_SET` in `bootloader_common_loader.c` decides.
The bootloader skips a set highest revision on a chip whose eFuse turns that check off, and the core applies it on every chip.
It also refuses a first segment shorter than the descriptor and another descriptor magic.
It refuses a version, a project name, or a framework release without a zero byte in its 32 bytes.
Those texts hold printable ASCII alone, a choice of the core that keeps control characters off the screen and out of a terminal.
A fault other than a truncation holds for every image that starts with the checked bytes.
A caller can refuse an image of another chip from its first 24 bytes for that reason.
The image check of `xtask` reads the app of each merged image through the same check.
It still requires the lowest revision of the build and the framework release of the variant.
Each firmware build takes the mark `knob-source=COMMIT;` through `KNOB_SOURCE_MARK`, where the commit gets `-dirty` while a file outside the ignore rules changed or stands untracked.
Each program prints the commit at its start, and the image check refuses an app without a whole mark or with a mark of another source.
The framework fills the version of the descriptor once at its first configuration and keeps it through later builds.
The defaults fix that version to `knob`, and the mark names the source instead.
The transfer of the update module takes the chunks of an image in order up to the length that a host opened.
It refuses an opened length below the 288 checked bytes, so each whole image has passed the check.
It refuses a chunk elsewhere than at the end of the bytes so far, then a chunk past the opened length, then a first chunk that fails the check.
The first chunk has to carry the 288 checked bytes, the check takes the revision of the chip, and a later chunk meets no check.
The update module also judges when a running image counts as good, so no later reset returns to the image before it.
Three status statements have to show reads of the sampler that grow at each statement and waits of the tasks that grow from the first to the last.
A finish of fewer bytes than the opened length fails, and a refusal changes nothing, so a host can send the right chunk next.
The host module holds the dial of a host with a label, two bounds, and a value between them.
The label follows the rule of a profile name, and the lowest bound lies below the highest one.
A step moves the value by one and keeps it at a bound, and a value from the host takes the nearer bound.
The module also holds one to four gauges of a host, each a label of one to eight printable ASCII characters with a percentage from 0 to 100.
It marks the last gauges of a host that left, and it names the state before any host gives gauges.
Write a failing test with a failing assertion before each behavior, and write a first implementation that proves a test of absence can fail.

## Stored records

A stored record starts with four magic bytes, one format byte, and the body length in two little-endian bytes.
It ends with a 32-bit cyclic redundancy check over the format byte, the length, and the body.
The `crc32` function of the record module computes that check with the reflected polynomial `0xEDB88320`.
A decoder rejects a short record, another magic, another format, surplus bytes, and a failed check before it reads the body.
The profile record uses the magic `P4KP`, and the settings record uses the magic `P4KS`.
The profile record uses format 1, and a layout change takes a new format number beside the code that reads it.
Slot 0 provides the built-in `DESK` profile when the firmware can't load a valid record for that slot.
An export of slot 0 can return `DESK` even if the slot has no stored record.
The settings record uses format 4, whose body ends with the set minute of `Alarm` in two little-endian bytes.
The armed flag, the sound, and the radio host follow in one byte each.
A settings record in an earlier format yields the defaults, and the next save writes format 4.
The profile decoder also rejects a count beyond the capacity, a name outside its character set, an unknown flag, an unknown tag, and a usage out of range.
It rejects an icon code without an icon.
A profile record ends with its pages of soft keys.
The decoder rejects a page without a key, and a key whose action fits no layer, no macro, or no report of the profile.
It rejects a release inside a macro, bytes left over, and a reference to a layer or a macro that the profile lacks.
It rejects a binding whose report presses nothing, as the profile constructor does.
A hold action takes the tag 6 with its modifiers, its opening key, and its moving key.
Each layer holds its channel as one byte from 0 to 15 after its strokes per step, and the decoder rejects a larger byte.
An instrument action takes the tag 8 with its kind and its fields.
Kind 0 is a relative control change with its controller and encoding, and kind 1 a control change with its value.
Kind 2 is a note with its velocity, and kind 3 a program change.
The decoder rejects a controller past 119, a data byte past 127, a velocity of zero, an unknown kind, and an unknown encoding.
An action for Home Assistant takes the tag 9 with its event type: 0 for a clockwise step, 1 for a counterclockwise step, and 2 for a tap.
The decoder rejects another event type with its value.
The decoder rejects a hold without a modifier or with an unknown key.
It rejects a hold on a soft key and on a trigger without a modifier contact, as the profile constructor does.
An accepted profile record encodes back to the same bytes.
The settings decoder rejects each field outside its range and a pair of idle times that the [interaction rules](interaction.md) exclude.
It rejects a set minute past 23:59 and an armed flag other than 0 and 1.
The credentials record uses the magic `P4KW` and format 1, and its body holds the length and the octets of the network name and then a kind byte.
Kind 0 marks an open network, and kind 1 adds the length and the bytes of the passphrase as given.
The credentials decoder reads each field through the constructor of its type, so it rejects every name and passphrase that a constructor refuses.
A length outside its rule gives the capacity fault, and an octet or a character outside its rule gives the text fault.
It also rejects an unknown kind and bytes left over, and an accepted credentials record encodes back to the same bytes.
The replay log writes each stored settings record in hexadecimal, so a store of the credentials has to log their lengths alone.
The `credentials` line of the replay log names those two lengths, or `open` in place of a passphrase, and no byte of either.
The broker module holds the broker for Home Assistant as a host, a port, and a user with an optional password, or no user.
A host takes 1 to 64 bytes of labels between dots, and each label takes 1 to 63 letters, digits, and hyphens without a hyphen at either end.
That rule takes a name and an IPv4 address alike, and the core takes no IPv6 address.
A port takes 1 to 65,535, and an address without a port takes port 1883.
A user and a password each take 1 to 64 characters from 32 to 126, because a console line carries them after tabs.
The broker record uses the magic `P4KB` and format 1.
Its body holds the length and the bytes of the host, the port in two little-endian bytes, and a kind byte.
Kind 0 marks a broker without a user, kind 1 adds the length and the bytes of a user, and kind 2 adds a password after the user.
The broker decoder reads each field through the constructor of its type, so it rejects every host, user, and password that a constructor refuses.
A length outside its rule gives the capacity fault, a character or a label outside its rule gives the text fault, and port zero gives the range fault.
The debug forms of a host, a user, a password, and a broker show their lengths alone.

## Interface crate

`crates/device-ui` is a `no_std` crate that draws on a luminance canvas of one byte per pixel.
The canvas takes black or white ink through a coverage, and it writes no pixel off the round panel.
Shapes fade over one pixel from integer distances in 1/256 pixel.
A shape compares squared distances and takes a square root in its faded edges alone.
No frame time from the device exists, so the panel adapter work has to measure a whole frame before it sets a refresh rate.
The panel takes each frame through a table of 16-bit pixels whose red, green, and blue stay equal.
The screens draw plain values, and the layouts of their targets come from the core.
`scene.rs` draws the screen of one view of a profile, so the display task and the tests share one mapping from a view to its screen.
`gallery.rs` lists the sample frames that `mise x -- just screens` exports to `target/screens` as images.
The command prints the digest of each frame, and the frame test records those digests.
Whoever changes a frame views its exported image before recording the new digest.

## Coverage tables

The [asset inventory](../../../../crates/device-ui/assets/sources.toml) pins the Roboto font, the Material Symbols outlines, and their license texts.
`mise x -- just sources` retrieves absent or altered files and refuses bytes whose digest differs.
`mise x -- just assets` renders the text and icon coverage tables into `crates/device-ui/assets/generated`.
`mise x -- just assets check` compares the committed tables with a new generation, and the fast gate runs that comparison.
The generator uses the scalar path of its rasterizer and one rounding rule.
Both processor architectures of the development host gave equal table bytes.
The interface crate reads both tables while it compiles, so a table that the code can't follow stops the build.
To add an icon, add its record to the inventory, retrieve the file, generate the tables, and then add its variant in the order of the file names.
The generator links the interface crate, so the icon list has to match the committed tables while the generator runs.
The variant comes last, because the generator needs the interface crate and that crate refuses a table of another size.
The icon sheet of the gallery holds a fixed count of places, and a constant assertion refuses an icon list that outgrows it.
The icon `speed` of the sheet `Gauges` took the fortieth and last place of the icon sheet, so the next icon needs a larger sheet.
The core owns the icon list, and each icon has a code that a stored profile keeps, so a new icon takes a new code.

## Board and chip crates

`crates/p4knob-bsp` is a `no_std` crate that owns the pins, the active levels, the bus addresses, and the display link values of the board.
It also owns the sample periods and the limits that the decoders of the core take on this board.
It stops the build when two wires share a pin or two devices share a bus address.
Its `wire!` takes a pin field of the framework crates and stops the build unless the field is the pin of the named wire.
Its sampling module holds the settle rule and the clock rule that the firmware adapters apply.
The stack module sets the main stack to 64 KiB and limits the task future and shared state to 8 KiB in total.
The rest of the stack holds the decode of a written profile record, which the serial task runs under the future.
The firmware gate requires the generated configuration to carry that main stack.
Its haptics module holds the levels of the two motor driver inputs for spin, brake, and coast.
Its audio module holds the format of the stream, the tones of the tick and of the signal, the peak of each loudness, and the lag of the stream.
It also holds the ring of the stream adapter, eight buffers of 160 frames, and the packing of a sample into both channels of a frame.
It holds the unpacking of a frame of the microphones and the period of 40 ms between two drains of the input channel.
Its pin module holds the first level of each output wire.
The fast gate rejects firmware source that takes a pin field outside `wire!`.
`xtask` takes the coprocessor pins of the required configuration from the same wires.
Its contact module turns a position of the capacitive controller into a point of the panel, as the [hardware reference](hardware.md) describes.
Its console module collects bytes into lines and reads a line as a command.
The console drops a whole line that exceeds its buffer, that isn't UTF-8 text, or that holds a control character other than a tab.
A join passes the network name and the password unchanged, and a tab separates the two.
The debug forms of a command and of the line buffer show no password and no broker address.
`crates/pcf85063` is a `no_std` crate without dependencies that turns the registers of the real-time clock into universal time and an offset.
It reads `Control_1` through the years register and refuses a stopped clock, hours of twelve, a stopped oscillator, an unknown free byte, and each field outside its range.
It writes the free byte and the time in one access and refuses a time outside 2000 through 2099 and an offset off the quarter hours.
The free byte holds the offset in quarter hours plus `80h`, so the reset value `00h` names no offset.
The [clock decision record](../../../../docs/adr/keep-universal-time-in-the-real-time-clock-and-the-offset-in-its-free-byte.md) states why the offset lives in that byte.
`crates/axp2101` is a `no_std` crate without dependencies that turns four registers of the power manager into a battery reading.
It names the identity, the two status registers, and the percentage in the order of the publisher's example.
It reads a missing battery whatever the percentage, and it refuses another identity and a percentage past 100 with a battery.
The core keeps the percentage of a battery as a state of charge, which takes 0 through 100 and nothing past it.
`crates/qmi8658` is a `no_std` crate without dependencies that holds the setup writes of the motion sensor and reads its samples.
It ties the counts of one standard gravity to the range byte of the setup with a constant assertion.
The motion detector of the core compares each reading with a held reference and keeps the reading that began the still period.

## Host link crate

`crates/host-link` is a `no_std` crate without dependencies that holds the messages between a host and the device.
The [profile selection decision record](../../../../docs/adr/select-a-stored-profile-on-a-host-message-and-restart-after-a-write.md) states which messages change a profile and when the device starts again.
A frame stuffs the payload and its 32-bit check, so the only zero of a frame ends it.
The decoder fills a buffer that its owner provides, drops a frame that outgrows it up to the next zero, and reports each fault once.
A reset of the decoder drops a partial frame and the rest of an overlong one, so a host that leaves inside a frame leaves nothing for the next frame.
Each message starts with the format byte and a kind byte, and the fields of the kind follow in little-endian order.
A host sends a greeting, a selection, a write, a read, its volume, and the time.
A host also hands over the record of the credentials of one Wi-Fi network as kind `0x07` and asks the device to forget its credentials as kind `0x08`.
A host hands over the record of a broker as kind `0x10` and asks the device to forget its broker as kind `0x11`.
The device sends a welcome, a record, a host action number, a write confirmation, and a refusal with its reason.
The device confirms a keep of the credentials or of a broker as kind `0x86` and a forget as kind `0x87`, and neither confirmation holds a field.
A host sends one request at a time, so each confirmation belongs to the request before it.
The decoder refuses another format, an unknown kind, a payload of another length than the layout of its kind, and a field outside its range.
A credentials message carries its record whole, from 0 to 128 bytes, so the credentials decoder of the core judges an empty record too.
A broker message carries its record whole in the same way, from 0 to 256 bytes.
A host opens an update with the length of its image as kind `0x09`, sends each chunk with its offset as `0x0A`, and ends it as `0x0B`.
The device confirms an opened update as kind `0x88`, a written chunk with the bytes that the image holds as `0x89`, and a finished update as `0x8A`.
A length, an offset, and the count of held bytes each take four little-endian bytes, and a chunk carries 1 to 2,045 bytes after its offset.
A chunk of 2,045 bytes fills the longest message, so the frame limit and the decoder buffers of both sides keep their size.
A refusal of an update names the check of the first bytes, the order, the length, a missing update, or the store as reason 6, 7, 8, 9, or 4.
Reasons 6 to 9 come with the update kinds alone, so an earlier decoder refuses each refusal that carries one for its unknown kind.
The new kinds keep format 1, because every earlier kind keeps its layout and an earlier decoder refuses an unknown kind.
The [host link format record](../../../../docs/adr/add-host-link-kinds-under-format-1-until-a-release.md) states when a kind takes a new format.
A slot, a volume level, and a local offset have types that hold their range, so an encoder never writes a message that the decoder refuses.
A credentials record and a broker record have such types too, and their debug forms show their lengths alone, because the records hold a passphrase or a password as given.
A chunk has such a type too, and its debug form shows its length alone, because a chunk holds up to 2,045 bytes.
A host shows a dial as kind `0x0C` with its lowest bound, its highest bound, and its value.
A label of 1 to 12 bytes fills the rest of that message.
It sets the value of the dial as kind `0x0D` and closes the dial as kind `0x0E`.
A host gives one to four gauges as kind `0x0F`, whose first byte counts them.
Each gauge follows as its percentage from 0 to 100, the length of its label, and a label of 1 to 8 bytes.
The device confirms a dial as kind `0x8B` and sends a close by the `PWR` key as `0x8E`.
It sends a step with its direction and the value after it as `0x8C` and a press with its value as `0x8D`.
A bound and a value each take two little-endian bytes, and a direction takes 1 for a clockwise step and 0 for the other one.
A refusal names a dial that the core refuses as reason 10 and gauges with a label that the core refuses as reason 11.
The messages name no dial, so a close by the `PWR` key that crosses a new dial can reach the host after the confirmation of the new dial.
A dial label and a gauge list have types that hold their lengths, and the core judges the characters of each label, the bounds, and the value.

`crates/co5300` and `crates/cst9217` are `no_std` crates without dependencies that hold the sequences of the panel and of the capacitive controller.
A reset sequence holds line levels and waits, and every other sequence holds waits with commands or bus transfers.
The crates perform no effect, so an adapter walks the steps and stops at the first one that fails.
The controller crate reads ten report bytes as a contact, a release, or a fault that states neither.
`crates/es8389` is a `no_std` crate without dependencies that holds the register steps of the playback codec.
A step writes a register, updates the bits of a register inside a mask, or switches the amplifier.
Its open, format, start, and stop sequences follow the publisher's driver for a codec that follows the stream clocks.
The open sequence leaves both output levels at register value 191, and no sequence changes them.
`crates/es7210` holds the register steps of the input codec in the same form.
Its steps also keep the value of a read register and restore that value later, because the driver writes back at its start what it read at its open.
The runtime that walks those steps has to hold the kept value from the open sequence to the start sequence.
The open sequence leaves the gain of each input at 30 dB, and no sequence changes it.
`crates/vendor-trace` reads the driver traces that the [verification reference](verification.md) describes.

## Runtime

`crates/device-runtime` is a `no_std` crate whose `run` joins every task of the device behind peripheral ports.
The firmware and the host tests call the same `run`.
Its return type has no value, so the compiler rejects a set of tasks that ends.
A port is a trait in `ports.rs`, and one `Ports` implementation names the port types of a board.
Time is a port too, so the runtime names no timer of the framework and each host test owns its clock.
The clock of that port never moves backward, and each wait ends at an instant of it.
The plan named a mock time driver, and the time port replaces that choice.
An adapter stamps each knob and key sample when it takes it and queues it, and the runtime drains the queue.
A full adapter queue has to count its loss and never block the sampler.
After a level change, an adapter has to take the settle samples of the board before it pauses, as the interaction reference explains.
A task that draws or talks to a chip can hold the thread without losing a detent.
The core runs in one task and hands each report to the link task with the number of link changes that it has taken.
The link task drops a report from before a change that the core hasn't taken yet, so no press from an earlier link reaches the next one.
`HidIo::send` completes when the host took the report or the link dropped, so an acknowledgement belongs to its report.
The link task holds two `HidIo` ports, the USB link and the radio link, and a function of the core chooses the one that carries the reports.
The USB link carries them while a host holds it, and the radio link carries them otherwise.
A change of the carrying link reaches the core as a loss and a new link, so the guard of the link changes holds across both links.
A change of the other link reaches the core as nothing.
The radio port also fills `BluetoothIo`, which states whether the board holds the Bluetooth part of the radio and moves the radio to a host.
The link task passes the stored host to the radio before it watches a link, and later each host that a key keeps.
It sends the releases to a radio host that carries before the move, and it counts the radio as lost until the next host comes up.
After a move, the adapter reports the link of the chosen host alone, so a change that the earlier host left never counts.
A pairing takes the same releases and counts the radio as lost until a new host bonds in the place of the chosen one.
The radio adapter keeps the bond of the chosen host until a new host bonds, so a pairing that ends without a new host leaves the earlier host in place.
The core forgets what was down on a lost link.
A link that stops carrying while its host stays takes the releases of every report from the link task first.
The firmware fills the radio port with `RadioHid` of `radio.rs`, whose thread on the second core starts the coprocessor at once.
The thread then starts the Bluetooth host and the input profile over Bluetooth Low Energy, and it carries out the asks of the radio of the core in order.
The thread advertises nothing at its start, and the first choice of the runtime advertises the stored slot, even when that slot is the first one.
The radio of the core decides the address of each slot, each pairing and bond, and the link, as the [host address decision record](../../../../docs/adr/give-each-radio-host-an-address-of-its-own-and-a-fresh-one-for-each-pairing.md) states.
Each slot advertises its own static random address, which the core derives from the base address of the chip, the slot, and a pairing count.
An empty slot and a pairing accept a new host and let hosts that look for a new device find the slot.
A slot with a bond refuses a pairing that the central starts and drops a peer of another bond.
The input profile starts the security of each connection, and the stack then completes a pairing that the central answers without a security request for the radio.
The core drops such a link at its security event, and the stack keeps the keys of that peer, which the verification reference records as an open defect.
The stack evicts the oldest disconnected bond beyond its 15 bonds, so the thread marks the bond of each slot host as excepted from that eviction.
It marks them at its start and after each keep of the hosts, and the protection rule of the board crate names them.
The framework release `v6.1` offers no such mark, so its variant logs each missing mark and leaves every bond open to eviction.
A pairing advertises the next count of the slot, so the earlier host can't reconnect into it, and the earlier bond stays until a new host bonds.
The stack keeps one bond for each peer, so a peer that bonds a second slot leaves its first one.
The thread changes the address after the stack confirms the stop of the advertising, because the stack refuses a new address while it advertises.
The radio hands out no key of its own identity, so each slot address stays the identity that a host bonds.
The thread disconnects the central that holds the link, whose address the connection event of the stack names.
The stack can refuse that ask at its queue and the controller can miss it, so the thread asks again each second while that central still holds the link.
The drop rule of the board crate decides when the next ask falls due, and a loss or another central ends the asks.
The input profile starts the security of each connection, and a central that never secures the link still takes the disconnect.
The central rule of the board crate keeps the first central of a link and forgets it at each loss, as the input profile does.
The thread takes the events of the input profile and of the stack before each order of its port.
A choice or a pairing then acts on the link as it stands.
The port tags each change of the link with the generation of the last choice or pairing and drops a change of an earlier generation.
A choice or a pairing that the full queue of the thread refused waits in the port, and the port offers it again at each read of its changes.
The held order rule of the board crate keeps the last such order alone, because each choice or pairing supersedes the ones before it.
Each pairing order carries the host that the port chose last, and the thread chooses that host before it pairs.
A pairing that replaced a held choice then pairs the chosen host.
The pairing steps of the board crate keep the advertising of the pairing alone and one disconnect.
No bonded host of an earlier count then reconnects between the choice and the pairing.
A link that the radio of the core asked to drop secures nothing until its loss, and a pairing request that the central starts on that link meets a refusal.
A stored key that completes after a choice or a pairing then bonds no host.
The thread looks for a central after it stops an advertising and before it advertises a moved state.
A central found then connected to the earlier advertising, so the radio drops it, and its loss advertises the moved state.
The look also counts a connection that the profile reported and the thread hasn't handed to the core, because a central can connect and leave before the look.
The rule of that look sits in the board crate.
The stack reports a connection to the profile after the stop, at the first of three exchanges of the link.
Those are the first data, the change of encryption, and the end of the version and feature exchange, and each takes a round trip of the link layer.
Before a moved state, the thread waits 500 ms between the stop and the look, an estimate from the sources that no device measured.
The specification permits connection intervals up to 4 s, so a central at a long interval can still reach the profile after the look and meet the moved state.
A send orders one numbered report and waits up to 5 s for the thread to answer whether the input profile took it.
The profile returns after the confirmation event of the stack over Bluetooth Low Energy, and after the stack queued the report over Classic Bluetooth.
The profile ignores the status of that event, so the callback of the stack keeps the status before it hands the event to the profile.
A report counts as taken when the status names a sent notification or one that the stack queued on a channel that became congested.
The stack drops a notification on a channel that was already congested and names that drop as busy.
The confirmation rule of the board crate counts each other status as a refusal.
The thread offers a refused report again every 10 ms for up to 250 ms while its host stays connected.
A congested stack refuses or drops a notification for a moment.
A report that the stack still refuses, a full queue, and a missing answer count as lost.
The thread skips a report whose wait ran out, unless the input profile already holds it, and a held one can still reach the host after the loss.
The link rule of the board crate then shows a down and an up while the thread holds the link.
The port counts each fall of the level that the thread reports, so one rule decides the changes of both report links.
The thread tries a failed start of the coprocessor again after 30 s and doubles the wait up to 600 s.
A failed worker releases its transfer buffers and its slot before another start.
The caller joins the worker before the link leaves the starting state.
A failed first start in a run that power or the reset line began restarts the program once, as `p4knob_bsp::radio::restart_after_failed_start` decides.
Before the double reset, the radio started on the first attempt in 63 of 100 trials.
A 20 MHz bus and a longer reset pulse gave no clear improvement.
With the double reset, earlier firmware started the radio on the first attempt in 42 of 44 trials.
The [device measurements](../../../../docs/acceptance/device-measurements.toml) include both the earlier firmware and the Rust transport.
The merged Rust build started the radio on 12 of 21 first attempts, with one watchdog reset during a retry.
The probe now checks the one-millisecond wait that the radio adapter uses between writes.
With the timed wait, the radio started on the first attempt on all 44 resets through the console bridge.
Six copies of 4 MiB to the spare slot ran without a pause or a watchdog reset on two diagnostic builds.
The cause of the earlier watchdog resets remains open.
A run that a restart or a fault began keeps the tries, so a coprocessor that never answers restarts the board once, as the emulator shows.
The store keeps the record of the hosts in the entry `radio_hosts` of the namespace `knob`.
The port states that the board holds the Bluetooth part once its thread started with the radio parts.
The firmware keeps the credentials record in the entry `credentials` of the namespace `knob` in the storage partition, and a forget removes that entry.
A store whose partition failed to open refuses each keep and forget, and its logs name the error of the framework and never a byte of the record.
It refuses each load too, and the network task counts a refused load or a missing entry as no credentials.
The firmware keeps the broker record in the entry `broker` of the same namespace, and its store refuses and logs as the credentials store does.
The broker adapter runs the Rust client of `device-sockets` on a separate thread.
The diagnostic and the program share the client and its packet codec.
The diagnostic accepts `mqtt://` addresses and rejects `mqtts://` without opening a plain connection.
A full queue defers a start or stop until the port polls for changes.
The program subscribes to the status topic on each connection and announces the connection after the broker acknowledges the subscription.
The client requests a keep-alive interval of 120 s and sends a ping every 60 s.
It tracks up to eight outstanding publications that need a reply and retries a failed connection after 10 s.
The broker publishes the retained `offline` message on connection loss.
On a clean stop, the client publishes `offline` before disconnecting.
The worker clears its copy of the password when it drops the connection settings.
The adapter names the node from the base address of the chip in the fuses, and from zeros when the fuses hold none.
The settings files turn on neither flash encryption nor storage encryption, so the partition holds the record as plain bytes.
The Wi-Fi port takes `RadioWifi` of `wifi.rs`, which starts a thread of its own on the second core after the USB port started.
The port states that the board holds the Wi-Fi part once that thread started with the radio parts.
A missing system event loop or a failed spawn leaves the row `Wi-Fi` off the wireless list.
The thread requests the shared radio link at the first join and retries on a later join after a failed start.
A failed start fails its join, so the waits of the station pace the starts and the program keeps running.
The thread starts the `EspWifi` of the vendored `esp-idf-svc` and joins with the station settings of `ffi/station.rs`.
A leave waits up to 5 s for the driver to report the left network, because the blocking driver of the vendored crate waits without a limit.
A leave that runs out of time fails the join that needed it.
The normal program, the diagnostic program, and the emulator probe call `wifi::in_memory_driver` to start the Wi-Fi driver without a storage partition.
The driver keeps scan defaults and station settings in memory, so forgetting a network leaves no driver copy in flash.
The credential store and the Bluetooth driver still use flash for saved networks and pairing data.
Clippy rejects direct calls to `EspWifi::new` and `WifiDriver::new` outside the shared constructor.
The thread checks a joined link every 500 ms, and the port reads the changes of the thread every 50 ms and drops a change of an earlier join.
A leave that the full queue of the thread refused waits in the port as its number alone, and the port offers it again at each read of its changes.
A later join that enters the queue replaces that leave, because the thread leaves the network before each join.
A refused join still fails at once with its passphrase dropped, and the held leave stays.
The program and the diagnostic use the Rust time client of `device-sockets`.
A worker sends a datagram to a connected peer and checks that the reply echoes the request timestamp.
The task polls for a reply for up to 30 s and drops the receiver on a network change.
Each request has its own reply channel.
The `knob` program caps the log target `esp_idf_svc::wifi` at the information level and the tag `wifi` at the warning level, because their lower levels write the network name.
The console of each program reads UART0 through `UartRxDriver` on GPIO38.
Both programs wait for the boot messages to leave the port before `uart_param_config` resets the output buffer.
The driver moves incoming bytes from the 128-byte hardware buffer to a 904-byte ring buffer on an interrupt.
The threshold of 64 bytes leaves room for incoming data while the interrupt runs.
The ring buffer holds four lines of 224 bytes with a carriage return and a line feed on each.
The device task checks for bytes every 20 ms when idle and writes replies to standard output.
The diagnostic command `bt scan` groups reports by Bluetooth address and address type for up to 32 peers.
The callback keeps the strongest signal for each peer and counts reports from other peers once the buffer fills.
After the scan, the console task prints one line per peer and the counts of peers, reports, and dropped reports.
Clippy rejects direct console prints in the scan callback and the buffer.
The asynchronous `UpdateIo` port sends orders to a worker that owns the free update slot.
The worker uses the update API of the vendored `esp-idf-svc` to write the image in order, verify it, and choose the boot slot.
It checks the serial connection again before activation.
Both slots of 7 MiB end inside the first 16 MiB of the flash, because the cache maps flash through 24-bit addresses.
A device refused the end of an update into a slot at `0xd10000`, where `spi_flash_mmap` failed past 16 MiB.
The image check of the gate refuses a slot that ends past that window.
The update thread logs the error of the framework behind each failed order, because the host link names it with the one refusal `Store`.
The worker holds the update session for the lifetime of the borrowed slot.
The serial task waits asynchronously for the result of each order while the other tasks continue.
The adapter opens each update for sequential writes, so the framework erases each sector of the slot when the writes reach it.
The device image runs its code and read-only data from PSRAM, so a flash write keeps the cache of external memory on and the pixel stream keeps its frame.
A device that ran the code from flash flashed the panel blue during each write, as [the decision](../../../../docs/adr/run-the-program-from-psram.md) records.
The firmware gate refuses a device build without `CONFIG_SPIRAM_XIP_FROM_PSRAM`, and the emulator build, which has no PSRAM, runs from flash.
It reads the chip revision from the chip report of the framework, which counts the major revision times 100 plus the minor revision, as the update check does.
A finished update restarts the chip 300 ms after its confirmation, so the bootloader starts the new image.
The panel adapter registers a restart step that holds the panel in reset for 1 ms, so each restart of the program meets a dark panel.
A device without the step showed a blue frame right before the restart at the end of an update, because the restart stopped the pixel stream of a lit panel.
A panic skips the restart steps of the framework, so a panic can still show the blue frame.
The framework refuses an update while the running image waits for its confirmation, so the adapter confirms such an image before it opens an update.
A `Confirmer` of the adapter hands the thread a confirmation from another thread and waits up to 2 s for its answer.
The [link decision record](../../../../docs/adr/carry-the-reports-over-the-usb-link-first-and-the-radio-link-otherwise.md) states why the USB link comes first.
The bus task owns the shared bus, starts the capacitive controller, and reads it every 10 ms.
Each later device of the bus joins that task between two readings, because the lint policy refuses shared interior mutability.
The bus task reads the real-time clock once in each run, and a kept time reaches the core with the instant of the read.
A host time reaches the core and the clock with the instant of its arrival.
A network time reaches the core as an event of its own.
The core keeps the offset of the last time that a host or the real-time clock gave, or takes universal time without one.
The transition of a network time names that wall time, and the core task passes it to the bus task as the serial task passes a host time.
The bus task writes it between two readings or after a restart pause, moved on by the whole seconds since then, and a refused write leaves without a retry.
The bus task reads the power manager every two seconds between two readings and after each restart pause, so a dead controller leaves the battery reading alone.
A refused transfer or a refused reading names no battery.
Once in each power period, the bus task passes the battery and the answers of the three bus chips to the core task when either changed.
The core task puts the battery in the scene at once and the answers only while the bus sheet shows, so a changing sample draws no frame elsewhere.
A written host time reads the clock again, so the clock answer follows the write.
The bus task sets up the motion sensor once in each run and reads it at the same places on a grid of 100 ms.
The grid keeps the period whatever the length of a contact reading.
Another identity or a refused setup transfer ends the setup for the run, and a reading that the detector counts reaches the core as a motion.
An unreadable report changes no contact, and five of them in a row cancel the contact and start the controller again.
The display task starts the panel, draws the scene that the core names into a canvas that the caller lends, and presents one frame per change.
It copies the canvas to the frame with the rotation of the settings and then the offset of the scene, both in panel space.
The copy leaves black each pixel past the round edge and each pixel that the offset uncovers.
The core names the offset from its forward time, which adds the forward part of each step of its clock.
A scene holds the view and the settings in effect as one value, so a value and its redraw arrive together.
The display task sends the brightness of the light of a scene before its frame when that brightness differs from the one that the panel took last.
A dark scene turns the pixels off with the display-off command, puts the panel to sleep, and draws nothing, while the stream goes on.
A wake leaves the sleep no sooner than 120 ms after sleep-in and turns the pixels on 120 ms after sleep-out, as the [sleep decision record](../../../../docs/adr/put-a-dark-panel-to-sleep.md) states.
The next lit scene draws its frame before the display-on command, so a wake shows the present scene.
The copy of a frame to the panel turns the content by the rotation of its scene, and the core turns each contact back by the same rotation.
The [rotation decision record](../../../../docs/adr/turn-the-content-and-the-contacts-by-one-kept-rotation.md) states why both mappings sit at those two edges.
It keeps starting when the identity read fails, where the publisher's driver stops, because those bytes serve diagnostics alone.
The runtime reads the settings once at its start and takes the defaults when the store gives no valid record.
The core task writes the settings that a key kept when they differ from the record that the store last gave or took.
The motor task spins and brakes the motor once per haptic tick with the strength that the tick carries, and ticks inside one pulse share the next pulse.
The signal of an end has a slot of its own beside the slot of the tick.
A step that ends a timer keeps its tick, and the motor plays the signal whatever the strength.
The audio task plays each sound that the core cues, and it keeps the output path of the playback codec running while a sound needs it.
It asks the bus task for the path, writes the samples of the tones to the stream port, and lets the path go after the last sample.
One ask is open at a time, and the bus task answers each one, so the failure of an earlier ask never answers a later one.
The bus task serves an ask at each contact reading and during the restart pause of a silent controller.
It walks the open, format, and start sequences for a closed codec and the start sequence for a stopped one.
It lets the other tasks run after each eight steps of a walk.
A refused step turns the amplifier off and closes the codec, and the next sound asks again.
The audio task keeps the instant at which the stream has played its samples, and it stops the path after that instant and the stream lag.
The core names whether the microphones page shows on a lit panel, and the core task passes each change to the audio task.
The audio task asks the bus task for the input path then, and it drains the input channel every 40 ms.
It drains in a function of its own, so the frames stay out of the future of the task.
It drops the frames that wait in the input channel after each answer to a start, so frames from before the input path ran reach no reading.
It merges the loudest sample of each microphone into the shared reading, and the core task takes that reading and clears its samples on its tick of one second.
The bus task walks the open, format, and start sequences of the input codec for a closed codec and the start sequence for a stopped one.
It keeps the clock gates that the open reads while the codec stays open, and a refused step closes the codec and drops them.
It serves the asks for the input path wherever it serves the asks for the output path.
The signal of the speaker and its tick have separate slots, as the two of the motor have.
A changed sound setting reaches the audio task ahead of the sound of the same transition.
A task that loses its peripheral starts it again after one second, and no task waits for the peripheral of another one.
A test bounds the future of `run` and the shared state of the tasks together at an eighth of the main stack that the board crate states.
The caller of `run` builds the shared state and lends it, so the future holds a reference in its place, and the `knob` program keeps it in the frame beside the future.
Each firmware build checks the sum at compile time.
The emulator probe checks both sizes on each start, including the start after a radio failure.
The [verification reference](verification.md) records the size of the future after each change that grew it.
The `knob` program of the firmware takes the peripherals once and runs `run` with the built-in profile on the main task.
Its board module binds each pin through `wire!` and builds the ports.
The module keeps the enable line of the coprocessor at its inactive level until its adapter exists.
The shared radio adapter drives the enable line during reset and startup.
It builds the amplifier line off ahead of the stream and hands that line to the bus adapter.
The main stack holds the task future and its shared state.
The screen buffer lives on the heap.
The clock of the firmware reads the framework's timer through the clock rule of the board crate, so it never moves backward.
That clock repeats one instant when the timer steps back and then runs on with the timer.
The adapter reads the timer inside the critical section of the rule.
The readings of the tasks and of the sampler then enter the rule in the order of their reads.
A forward jump of the timer by more than 100 ms between two readings counts as the repair of a step and takes back the lead of that step.
The timer guard repairs a step within 500 µs, so a repaired step leaves no leap in the instants.
A wait ends at the timer reading of its instant, so a step back before a wait changes no later wait.
A step back during a wait stretches that wait until the guard repairs the step.
A wait that arms inside a step would end at the repair.
Each wait takes a new reading after each wake and arms again until the clock reaches its instant.
Every wait of the firmware measures its time through that clock, because the instants of `embassy-time` and of the standard library follow the raw timer.
An instant of `embassy-time` panics when the timer falls below an earlier instant, and a deadline that a step moved back ends its wait early after the repair.
The lint configuration of the firmware refuses both raw instants outside the clock module.
The network time worker records the local clock reading when it receives a valid answer.
The port adds elapsed time since that reading.
Clippy also rejects the system clock of the standard library in the firmware.
Clippy reads the nearest configuration of a crate, so the firmware configuration keeps every disallowed type and method of the root configuration.
The fast gate refuses a firmware configuration that lacks one of those rules and names each missing rule.
One timer callback reads both knob switches every 500 µs and both side keys every 10 ms, and it stamps each sample with that clock.
The settle rule of the board crate offers each sample to the queue of its port, so the firmware decides nothing about a sample.
A full queue counts its loss, and the present levels enter once the queue has room.
The knob queue holds 512 samples, which cover a quarter of a second of a turning knob while a task holds the thread.
The callback reads on its period and uses no pin interrupt, which costs two thousand short reads a second.
The panel port takes the adapter of `panel.rs`, which holds the reset line of the panel and the display link.
A start thread on the second core powers regulator channel 3 and creates the bus of the link, because the framework blocks until the clock generator of the link locks.
The thread hands the regulator and the bus to the adapter, and each call of the adapter faults until they arrive.
The frame takes its memory when the link arrives and stays empty without it, so the display task faults before it presents.
A command and a read go over the command channel of the link before the pixel stream starts and while it runs.
The first start of the stream creates the pixel panel of the link and then runs its init, and a later start keeps it.
That init starts the transfer, the video mode, and the pixel output of the bridge, as the publisher driver does after its commands.
The hardware layer offers the init for a control panel alone, so the foreign module `display.rs` calls it on the pixel panel.
A pixel panel that fails to start takes the bus with it, and a present refuses a frame without its full length.
A present draws the frame into the frame of the link and looks for the end of the copy every 250 µs between waits of the clock.
The wait blocks no other task.
A copy that outlasts 100 ms faults the present, and the copy rule of the board crate keeps the frame empty for the display task until each copy ends.
No write and no second copy then meet the copy that still runs, and the display task starts the panel again after its pause.
The vendored hardware layer offers the look at the end of a copy that never waits.
The pixel panel source of framework release `v5.5.6`, `components/esp_lcd/dsi/esp_lcd_panel_dpi.c`, decides how that copy runs.
The frame of the adapter lies outside the frame of the link, so the driver copies it.
The vendored driver turns on the 2D copier for that copy and gives the link one frame, and the capabilities of the chip include that copier.
The copier takes one contiguous block without row padding after a cache write-back that accepts any alignment.
The copy function of the framework checks only that its arguments exist, and the driver of the 2D engine below it stays unread.
Its completion comes from an interrupt, and the vendored driver gives a binary semaphore there, which the wait of the adapter takes without a time limit.
A second draw before that completion fails with an invalid state, and the adapter waits after each draw, so no draw overlaps another.
The wait runs on the thread of the device tasks, so every task waits for each copy.
The link has one frame, so the copier writes into the frame that the stream reads.
The framework sends a command and a read over the command channel at low power speed.
A command waits for room in the command queue of the link without a time limit, and that path checks nothing about the stream.
One start of the coprocessor serves both radio adapters: a start after a successful one returns at once, and a start during another one waits for it.
The board, diagnostic program, and emulator probe pass both radio pins to `RadioLink::bind`.
The output helper drives the enable line and boot strap low.
The same drivers stay in place across retries.
The board crate times two reset pulses with a second in download mode between them.
The controller port takes the adapter of `bus.rs`, which holds the shared bus and the reset line of the capacitive controller.
Each write and each read runs as one bus transfer to the address of the controller in the board crate, and it waits at most 20 ms.
The board module builds the bus once with the first generation of the bus driver, because the firmware gate forbids the second one.
The framework warns at the start that the first generation is old.
The settings store port takes the adapter of `store.rs`, which keeps one settings record in the non-volatile storage partition of the framework.
Each store adapter writes through the vendored service crate, whose blob write replaces the blob of a key without an erase first.
The storage library writes the new blob before it removes the old one, so a failed write keeps the record before it.
The record lives under the namespace `knob` and the key `settings`, and a write commits before it returns.
A missing entry or one of another length fails the load, so the runtime takes the defaults.
The profile store port takes `NvsProfiles` of the same module, which keeps the record of each slot under the keys `profile0` to `profile3` of that namespace.
The knob program loads the four slots onto the heap before the tasks start, and the first slot falls back to the built-in profile.
It loads them in a frame of its own, because the frame that holds the future can't also hold a profile.
It restarts the chip when the run ends after a profile write.
A placeholder faults at each call, and its issue replaces it with an adapter.
The playback codec port takes the bus adapter too, which holds the amplifier line.
The input codec port takes the bus adapter as well, at the address of the input codec in the board crate.
The stream adapter also reads the frames of the microphones without a wait, one buffer of the ring at most in each call.
It writes and reads one register in one transfer at the address of the codec in the board crate.
The stream port takes the adapter of `audio.rs`, which holds both channels of the stream driver.
The board module builds the pair, and the adapter starts the input channel and then the output channel, because the input channel leads the stream clocks.
The clocks run until the program ends, and the driver clears each buffer after its turn, so a stream without samples plays silence.
The adapter packs at most one buffer of frames at each call and writes them without a wait.
The driver takes what fits into the buffers that already played, so a call takes nothing while the ring is full.
A stream that fails to start takes no sample, and the bus adapter then refuses each codec transfer and keeps the amplifier off.
The format names 16 bits, two channels, and a master clock of 256 samples, and constant assertions fail the build when the board crate states another value.
The slots take the framework's Philips format with its left alignment, which the vendored hardware layer leaves off.
They also require a ring of more than two buffers and a lowest accepted chip revision of 3.0, which the 160 MHz clock source needs.
One more assertion requires at least six master clock cycles in a bit clock, which a following output channel needs.
The motor port takes the adapter of `motor.rs`, which drives both inputs of the motor driver with the drive levels of the board crate.
It drives the second input first, so a change from brake to coast passes no reverse drive.
The adapter spins the motor only after the timer guard confirms that it runs, so a guard that failed to start leaves the motor silent.
The Rust interrupt handler in `firmware/src/ffi/guard.rs` samples both system timer counters every 500 µs.
The board crate uses elapsed processor cycles to correct a counter that moved back.
The timer needs a valid clock sample before the motor can start.
An earlier check accepted the lock even if the sample had no counter.
Tests now reject zero and out-of-range scales before the timer starts and exercise a retry with a valid scale.
The handler runs in internal instruction memory and calls no external functions.
The guard runs during each spin and for 200 ms after the motor stops.
The stop callback checks the most recent deadline, so an earlier callback can't stop a later spin.
The diagnostics read the cumulative repair count.
Every output pin takes its first level from the board crate through the helper of `output.rs`, and each line starts inactive or in reset.
The USB task runs `embassy-usb` with `embassy-usb-synopsys-otg`.
It awaits a 1 ms timer between polls.
A [thread sleep](https://github.com/espressif/esp-idf/blob/v5.5.6/components/newlib/src/time.c) shorter than the 10 ms kernel tick occupied the processor instead of yielding.
The adapter configures the physical interface, controller registers, and interrupts.
The USB task and interrupt share one `IsrCriticalSection` across both cores.
Separate locks for the port and endpoints reject a second mutable borrow of the same state.
The earlier `CriticalSectionRawMutex` reached a FreeRTOS task mutex through `esp-idf-hal` in both paths.
[FreeRTOS excludes mutexes from interrupt handlers](https://docs.espressif.com/projects/esp-idf/en/v5.5.6/esp32p4/api-reference/system/freertos_idf.html).
The simulated bus exercises the descriptors without a hardware interrupt, and the emulator has no USB controller.
The firmware check rejects linked symbols that pair the port or the Synopsys driver with `CriticalSectionRawMutex`.
The runtime builds the composite device with human interface, serial and musical instrument interfaces at both bus speeds.
The board crate tracks configuration, suspension, endpoint tokens, and serial sessions.
A reset, departure, suspension or new configuration cancels the pending report.
The interrupt blocks the port on a reset, suspension, or departure.
The device task clears pending endpoint data before reuse.
A return after a departure between two polls still produces a down event followed by an up event.

The report sender polls every 500 µs while a transfer waits.
A write fills the endpoint buffer and arms a token.
The interrupt completes the matching token when the controller reports the outcome.
The adapter abandons a report after one second, so a late completion can't acknowledge another report.
A port that fails to start leaves the link down while the remaining tasks run.

The serial adapter polls at intervals from 500 µs to 8 ms and retries a full queue every 500 µs.
Each queue holds 64-byte chunks.
The task reserves enough space for a complete incoming packet before reading it.
A program that drops its line state or a bus that goes down counts as a departure, which empties both queues and the buffers of the interface.
A reset interrupt can block the port between a line check and a read of the departure count.
The adapter reads both values under one lock.
The update worker requires the same open connection before it opens a slot and before it activates a verified image.
Each chunk carries the count of departures at its production, and the device task discards an outgoing chunk of an earlier program before the bus takes it.
A write that finds no program or too little room for every chunk fails whole, so the bus never takes part of a frame.
The adapter reports a departure once before the bytes of the next program, and a reply after a departure that the reader hasn't reported fails.
The chunk rule of the board crate sorts each chunk by the count of departures at its arrival, the count that the reader holds, and the present count.
A chunk of a program that left drops unread, because a departure counts before it empties the incoming queue.
The settings store port reads and writes one record, and a write blocks the thread until the store has taken it.
The profile store port reads and writes the record of one slot, and the board reads all four slots before the run.
`run` takes the slots read only and the buffers of the host link from the board, and it ends with `Restart` once the profile store took a written profile.
The serial task decodes the frames of the host serial port and answers a greeting, a selection, a read, and a write.
It hands a credentials record that the credentials decoder of the core accepts to the `CredentialsStore` port, which keeps the bytes as given.
It refuses a record that the decoder refuses as a record, and a keep or a forget that the store refuses as a store fault.
The run goes on after a keep and after a forget.
The serial task decodes a credentials record inside its synchronous answer, so the decoded value lives across no wait of `run`.
The serial task and the network task share the `CredentialsStore` port by reference, because the serial task keeps and forgets a record and the network task loads it.
A keep or a forget wakes the network task, which reads the store again and counts a store without a valid record as one without credentials.
The serial task hands a broker record that the broker decoder of the core accepts to the `BrokerStore` port in the same way, with the same refusals.
The serial task and the console task share the `BrokerStore` port by reference, and the answer function takes both secret stores as one value.
The network task carries out each join, leave, wait, and ask for the clock of the station of the core through the `WifiIo` and `NetworkTime` ports.
It loads and decodes the record for each join in a synchronous function, so no byte of the credentials lives across a wait of `run` or in the shared state.
A join and a leave of the `WifiIo` port return at once, and its `changed` reports the outcome of the last join alone.
The `NetworkTime` port asks the joined network for universal time, and the network task hands each answer to the core with the instant of its arrival.
The network task hands each answer, a time or none, to the station as well, which decides when to ask again.
The end of each wait clears its instant, because a station that keeps its state after the wait would otherwise wake the task at that instant again.
The network task keeps the link and the last synchronization in the shared state, and the core task reads them on its tick of one second.
It signals a scene for a change only while the sheet `Wi-Fi` shows.
The network task signals each change of the link between up and down to the broker task.
The broker task carries out each start, restart, stop, and announcement of the session of the core through the `BrokerIo` port.
It loads and decodes the kept broker for each start in a synchronous function, so no field of the broker lives across a wait of `run`.
A start hands the client the broker fields, the node as the identifier of the client, the availability topic, and the status topic of Home Assistant.
The broker publishes a retained `offline` on the availability topic when the client leaves without a word.
An announcement publishes the discovery payload at least once, which the broker forgets, and then a retained `online` at least once.
A stop or a restart publishes a retained `offline` first when the client held a connection.
The core task queues the event of each transition in a queue of four, which drops an event once full.
The broker task publishes an event at most once while the client holds a connection, and the broker keeps none of them.
The task drops an event that finds no connection.
The caller of `run` lends a buffer of 640 bytes for the discovery payload, and a test writes the payload of each chip into it.
The broker task keeps where the client stands in the shared state, and the core task reads it on its tick of one second.
The sheet `Wi-Fi` and the console name that phase.
The core task ends the effects of a transition before it waits on the outbox, so no copy of the effects waits beside a report.
The console task reads the `ConsoleIo` port and collects each line in the line buffer of the core, which the caller of `run` lends.
The line buffer hands each completed line to the task and wipes its bytes before it takes the next byte, so no typed passphrase stays after its line.
The command parser of the core takes `help`, `info`, `wifi status`, `wifi forget`, and `wifi join NAME`, where a tab separates the passphrase of a protected network from its name.
It also takes `broker forget` and `broker HOST[:PORT]`, where a tab separates a user and another tab its password.
The address drops its spaces, and the user and the password keep theirs.
The word `forget` after `broker` names the forget, so the console keeps no broker of the host `forget`.
A console line holds 224 bytes, which the longest broker line of 207 bytes fits.
A join checks the name and the passphrase as the credentials record does, encodes the record inside a synchronous function, and wipes the record after the store took it.
A keep and a forget wake the network task as the serial task does, and a store fault replies `console wifi store refused`.
A broker keep encodes and wipes its record in the same way and replies with the lengths of the host, the user, and the password with the port.
A store fault of a broker replies `console broker store refused`.
`broker status` replies `console broker state=` with `unset`, `waiting`, `connecting`, or `connected`.
Each reply is one line that starts with `console`, names lengths in place of the bytes of credentials, and leaves an empty line without a reply.
The serial task enforces the 7 MiB slot limit and checks that the image prefix supports the chip revision before writing.
It awaits each write before acknowledging the chunk.
Opening another image, losing the connection or failing a write abandons the incomplete transfer.
The worker activates a verified image while the original serial session remains current.
The board restarts after confirmation, and the simulator continues the run.
It passes a volume and a wall time of the host to the core task without a reply.
It hands the core task a dial that the constructor of the core accepts before it confirms the dial, and it refuses another dial with reason 10.
It passes a value and a close of the dial to the core task without a reply.
It keeps gauges whose labels the core accepts in the shared state in place of the earlier ones.
It refuses other gauges with reason 11, and the earlier ones stay.
A departure of the program closes the dial and marks the gauges as the gauges of a host that left.
The serial task sends each host action and each step and press of the dial from the queue of asks.
The close of the `PWR` key has a signal of its own, and the serial task sends it after the asks that wait.
The core task reads the gauges on its tick of one second and signals a scene for them only while the sheet `Gauges` shows.
A selection of a filled slot reaches the core task, which takes the profile of that slot from the next event and shows the slot in each scene.
A profile action of the core reaches the same selection, after the slot rule of the core turns the change, the filled slots, and the active slot into a slot.
The core task takes that slot before it reads the next event, so each event that waits runs under the selected profile.
The core task drops an ask for the host when the queue of four asks is full, so no wait for the host holds the core.
The core task passes the instrument packets of each transition to the `MidiIo` port, which queues every packet or none without waiting.
The core task reads the `UsbWatch` port on the first tick of each second and keeps the counters for the scene.
It signals a scene for changed counters only while the sheet `USB` shows, so the counters of a busy link draw no frame elsewhere.
The serial task counts the frames, the refused frames, and the departures of the program in the shared state.
The core task reads those counters on the same tick and signals a scene for them only while the sheet `Host link` shows.
The core task reads the `ProgramIo` port on the same tick, and a function of the core divides the growth of the sampler reads by the time since the reading before.
The display task counts each start of the panel that it begins in the shared state, and the core task reads that count on the same tick.
The core task signals a scene for a changed reading of the program only while the sheet `Program` shows.
The core names the answer for the output path, which the bus task gives and the sheet `Audio` shows.
The audio task keeps the last answer and counts what became of each sound in the shared state.
The core task reads those counters on the same tick too and signals a scene for them only while the sheet `Audio` shows.
The display task names the profile of each slot for the sheet `Profiles` from the slots that the run holds.
The board crate associates each group of musical instrument packets with the current USB connection.
When a write accepts part of a group, the next write starts with the unsent packets, including any pending Note Off.
A disconnect discards the unsent packets before another host can receive them.

The card worker reads slot 0 on a four-bit bus.
The Rust reader checks partition bounds and reads the allocation table and root directory on FAT12, FAT16, and FAT32 volumes.
The reader distinguishes an unformatted card from a slot that gives no answer.
The disk interface exposes capacity and sector reads.
It provides no write or format operation.
The radio uses slot 1 on the same controller.
The first user claims `LDO_VO4`, and the last release returns the channel.
Failure on one slot leaves the other slot available.
The Rust radio worker loads the coprocessor image, initializes the radio and exchanges packets for both wireless stacks.
It releases the queue lock before a bus transfer and spends a send credit after a successful write.
A departure of the program resets the frame decoder, and a reply or a host action that finds no program goes nowhere.

## Host program

`crates/knobctl` is the program on a Mac that talks to the device over the host link, and `mise x -- just knobctl` runs it.
`--port PATH` opens the serial port of the device in raw mode, and `--simulator PATH` connects to the socket of the simulator.
`status` prints the active slot, the filled slots, and the firmware, and `select SLOT` selects a slot.
`export SLOT` writes the profile of a slot as text, and `apply FILE SLOT` writes the profile of a text file into a slot.
`wifi SSID` hands the device the credentials of a network with the passphrase from the first line of standard input.
`wifi --open SSID` hands it an open network, and `wifi --forget` asks it to forget its credentials.
`broker HOST[:PORT]` hands the device a broker without a user, and `--user USER` adds a user with the password from the first line of standard input.
`--no-password` after the user keeps a user without a password and leaves the input unread, and `broker --forget` asks the device to forget its broker.
The line ends at its first line feed, a carriage return before that feed leaves with it, and every other byte belongs to the passphrase.
The command checks the name and the passphrase with the constructors of the core before it opens the channel, and neither its output nor its faults show the passphrase.
The program takes its words as UTF-8 text and refuses a word that isn't with a usage fault, though the core accepts such a name.
A run through `mise x -- cargo run` handed the program the replacement character `U+FFFD` in place of such a byte, so the program couldn't refuse the word on that path.
The terminal echoes a passphrase typed at the prompt, because the program reads standard input without turning the echo off.
`update FILE` opens an update with the length of the file and sends the file in chunks of 2,045 bytes, each after the confirmation of the one before.
It ends the image after the last chunk and reports each refusal of the device with its step and the offset of a refused chunk.
A confirmation of another end belongs to an earlier chunk, so it drops.
A layer of the text takes a `channel` from 1 to 16 and leaves it out for the first channel.
A binding or a soft key takes a `midi` action, such as `{ midi = { relative = { controller = 16, encoding = "binary_offset" } } }`.
A note takes `note` and `velocity`, a control change takes `controller` and `value`, and a program change takes its number.
A field outside its range fails with its name, and a relative control change off the knob steps fails as a profile that the core refuses.
A binding or a soft key takes an `assistant` action with `clockwise`, `counterclockwise`, or `tap`, such as `{ assistant = "tap" }`.
A binding or a soft key takes a `profile` action with `next`, `previous`, or a slot from `0` to `3`, such as `{ profile = "next" }`, and refuses another slot.
An apply waits up to 20 s for the device to return after its restart, greets it, and compares the stored record with the written one.
A write without a confirmation counts as unknown, because the device can restart before the confirmation leaves, so the read back decides.
The knob program waits 300 ms after a profile write before it restarts the chip, so the confirmation can leave the serial interface.
The client sends one request at a time and takes the answer that matches that request, so a late answer of an earlier request drops.
It keeps the host actions that arrive while a request waits.
`daemon CONFIG` reads a TOML configuration with a default slot, the slot of each app by its bundle identifier, and the command words of each host action number.
The configuration can also hold `gauge_interval_s`, the seconds between two sets of gauges, from 1 to 3,600 and 2 when left out.
Every 500 ms it reads the frontmost app with `lsappinfo` and the output volume with `osascript`, and it selects the slot of that app once for each change.
It sends the volume once for each change, and it runs the command words of a host action without a shell and never runs text from the device.
It opens the channel again after the device leaves it, takes the active and filled slots of the welcome, and sends the volume again.
It sends the system time with the local offset that `date +%z` prints, such as `+0900`, after each welcome.
It sends the time again after an hour, after a change of the offset, and after the Mac sets its clock back.
An offset that it can't read sends no time.
An app whose slot the device holds empty or refuses takes the default slot.
`dial --label TEXT` shows a dial and prints `turn +1 VALUE`, `turn -1 VALUE`, or `tap VALUE` on a line of its own for each step and press until the device closes the dial.
`--min N` and `--max N` give the bounds, 0 and 100 when left out, and `--value N` gives the first value, the lowest bound when left out.
The command judges the dial with the constructor of the core before it opens the channel, and it ends without a fault once the device closes the dial.
An output without a reader ends the command, which closes the dial first, and any other end leaves the channel, whose departure closes the dial.
The daemon sends the gauges `Load` and `Memory` after each welcome and then once in each interval of the gauges.
`Load` divides the load average of the last minute that `sysctl -n vm.loadavg` prints by the logical processors of `hw.logicalcpu` and holds at 100.
`Memory` shows the share of memory that isn't free, from the free percentage that `sysctl -n kern.memorystatus_level` prints.
The tool `memory_pressure` prints the same kernel value as its [system-wide memory free percentage](https://github.com/apple-oss-distributions/system_cmds/blob/408bba7453608006b89772db185defbac8fe2fd0/memory_pressure/memory_pressure.c#L686).
The kernel [declares the sysctl](https://github.com/apple-oss-distributions/xnu/blob/f6217f891ac0bb64f3d375211650a4c1ff8ca1ea/bsd/kern/kern_memorystatus.c#L875) on that value.
The text form is TOML with one `[[layer]]` table for each layer, a `[layer.bindings]` table of triggers, and optional `[[macro]]` and `[[page]]` tables.
It names keys, modifiers, consumer controls, icons, and triggers by name, and it takes a number such as `0x238` for a usage without a name.
The key and control numbers follow the keyboard and consumer pages of the usage tables of the Human Interface Device class.
A `[[macro]]` table takes a `text` of printable ASCII in place of its `steps`, and `knobctl` turns each character into one stroke of its key.
The profile text names the layout of the host as `layout = "us"` or `layout = "jis"`, and the American layout is the default.
The Japanese layout takes the key positions of common Japanese keyboards, with the vertical bar on the yen key.
No source of the project confirms that table, so it stays an inference until a device session types each character on a Mac.
It refuses the backslash and the underscore, whose keys and modifiers on macOS no source settles.
A macro holds 8 strokes, so a longer text fails, and the text that `knobctl` writes back names the steps, because the record keeps no layout.
The keyboard layout of the settings record stays unread, and no host message carries it.

## Simulator

`crates/preview` is the library `device-preview`, which owns the host board that the runtime tests and the simulator share.
The board holds one fake for each port, and a bench runs the production `run` on it under a clock that the bench moves.
The [simulator decision record](../../../../docs/adr/simulate-the-device-with-the-production-tasks-on-a-host-board.md) states why the simulator runs the tasks.
`--serial SOCKET` makes the window listen on a local socket that stands in for the serial port of the device.
A program that connects arrives on the serial fake, its bytes reach the serial task, and the bytes of the device reach the program.
A new program hears no byte from before its arrival, and a profile write starts the tasks again with the stored profiles and drops the program.
`--card DIRECTORY` lets a directory stand for a card of 8,000,000,000 bytes in the card slot of the window.
Each check takes the bytes of the files under the directory from that size, and the slot answers that no card answered without the option.
An event script holds one command per line.
The parser accepts lines that start with `#` in external scripts.
The fast gate rejects comments in project scripts and preserves the literal input of `console`.
`wait` lets milliseconds pass, `turn` turns the knob by detents, and `press` presses the `boot` or the `power` key.
`link` raises or drops the host link, and `touch`, `lift`, `tap`, and `swipe` move a finger over panel pixels.
`battery` sets a connected battery at a percentage with `charging`, `charged`, `discharging`, or `idle`, or no battery with `absent`.
`tilt` turns the motion sensor a quarter turn about its X axis.
`voice LEFT RIGHT` gives the left and the right microphone those sizes from then on, and the sign of each sample turns at each frame.
The fake input channel carries the microphones while the input path runs and the frames that a stopped codec leaves otherwise, zero unless a case sets them.
`fail` makes the `usb`, `guard`, `store`, or `stream` part of the program fail at its start, and `lose SAMPLES` adds lost samples.
`radio` raises or drops the link of the chosen radio host with `up` or `down`, as `link` does for the USB link.
`network` brings the access point of the Wi-Fi network up or takes it down with `up` or `down`, and a network that goes down drops the joined link.
The network of the bench answers each join while its access point is up, and it holds no time server until a case sets one.
`console` types the rest of its line on the console, where each written `\t` stands for a tab.
`host` lets a program arrive on the serial channel or leave it with `up` or `down`.
`dial show LOWEST HIGHEST VALUE LABEL` shows a dial as that program, with the rest of the line as its label, and `dial set VALUE` and `dial close` change and close it.
`gauges` gives one to four gauges as pairs of a label word of up to eight bytes and a percentage.
`broker` raises the broker of the network with `up` or drops it with its connection with `down`.
`assistant` lets Home Assistant publish `online` or `offline` on the broker.
The fake client connects when the broker comes online and reconnects after an outage.
The chip of the bench names the node `p4knob-0a1b2c`.
The bench holds both radio parts.
The preparation of a case takes the Bluetooth part off with `RadioHosts::remove` or the Wi-Fi part with `Network::remove_radio`.
The fake of the radio drops a change of a host other than the chosen one, as the port contract asks.
The instrument port of the bench refuses a group while the USB link has no host.
The fake of the program reads at the period of the sampler and gives no free stack, because the host holds no main task to measure.
A script line with an unknown command, a missing or surplus argument, or a number outside its range fails with its line number.
A replay gives a log with one line for each output, which starts with the bench time in microseconds.
A `frame` line holds the digest of the frame, a `motor` line the drive, and a `report` line the report identifier and the payload bytes.
A `radio` line names the number of the radio host before the same words for a report that the radio link took.
A `pair` line names the number of the radio host whose bond the radio forgot.
A `brightness` line holds the parameter byte of each brightness command that the panel took, the one of its start included.
A `pixels` line states that the panel turned its pixels off, or on again after they were off.
A `store` line holds the bytes of each record that the store took.
A `credentials` line holds the octets of the network name and the characters of the passphrase, or `open`, of each record that the credentials store kept, and it marks each forget.
A `broker` line holds the lengths of the host, the user, and the password with the port of each record that the broker store kept.
It names `none` for a missing field, and it marks each forget.
An `mqtt` line names each step of the client: `started`, `connected`, `disconnected`, `stopped`, or `published`.
A start names the lengths of the broker fields with the port, the identifier of the client, the availability topic, and the status topic.
A publish names the topic, `at-most-once` or `at-least-once`, `retained` or `plain`, and the payload.
A `wifi` line holds the same two lengths, or `open`, of each join of the radio, and it marks each leave.
A `time` line holds the seconds since the Unix epoch that the time server gave, or `none`.
A `console` line holds the reply of the console as the device writes it.
An `update` line names the length that an update opened, the bytes of each write, or the end of the update as `finished` or `abandoned`.
Its word `boots` marks the ask to start a finished image, and the simulator starts nothing.
A `dial` line names each message of the dial that the device sent to the program: `shown`, `refused`, `turned` with `cw` or `ccw` and the value, `tapped` with the value, or `closed`.
A `gauges` line names the gauges that the device holds after each change as `live` or `left` with each label and percentage, or `refused` for gauges that the core refused.
Only the commands `host`, `dial`, and `gauges` reach the serial channel, and none of them writes credentials or an update.
The `console` command and the `--serial` option with a program such as `knobctl` drive the credentials store and the broker store.
The same option and program drive the update slots.
An `amplifier` line states each switch of the amplifier.
A `sound` line marks the first sample that enters the empty stream of the speaker, and the end of that row of samples.
An `input` line marks each start and stop of the input path, as the end and the return of the silence of the inputs of the fake codec show them.
The line of the end holds the count of the samples and their largest size, and it adds the samples that reached no ear.
A replay reads no wall clock and takes every time from the bench clock, so one script gives one log.
A script reaches no fault hook of the bench, so it can break no peripheral and move no clock back.
`crates/native-preview` is the program behind `mise x -- just sim`, and it reads all its arguments into one plan before it acts.
With `--png`, `--raw`, or `--log` it replays the script of `--replay` and writes the files without a window.
An image or a frame file needs a frame, so a script that ends before the panel started writes no file.
Without a file to write, the program opens a window that shows one panel pixel in each window pixel.
The mouse wheel and the left and right arrow keys turn the knob, and a held left mouse button is a finger.
`B` and `P` press the `BOOT` and the `PWR` key, `L` drops or raises the host link, `T` tilts the motion sensor, and `Esc` closes the window.
The window starts with the link raised and prints each log line when its output occurs.
The bench clock follows the wall clock in the window by at most 100 ms in one update.
One wheel unit of the window library turns one detent, and one update turns at most four detents.
The wheel units of a mouse and of a trackpad are a guess, because nobody has turned either at the simulator.
The simulator shows every screen of the core, and its store holds the kept settings until the program ends.

## Commands

Install the tools before running a command.

```sh
mise install
mise x -- just check
```

`mise x -- just check` runs formatting, strict Clippy, the tests, the documentation gate, and the table and trace comparisons.
It also runs the pin binding check, the peripheral registry gate, the simulator argument check, and the workflow linters.
`mise x -- just sim` opens the simulator window, and `mise x -- just sim --help` lists its options.
The desktop simulator uses `winit` to receive window events and `softbuffer` to present frames.
`mise x -- just sim --browser 127.0.0.1:8466` runs the same loop behind a server on that loopback address.
Open `http://127.0.0.1:8466/` to use the browser simulator.
The server builds `preview-page` for `wasm32-unknown-unknown` and uses the pinned `wasm-bindgen` command to generate the JavaScript bindings.
The generator runs with `--target deno` because the pinned version starts the module on import.
The generated code uses browser APIs and runs without Deno.
The Rust module sends input in order and updates the frame, controls, and output log.
The page draws the device as a ring around the round panel with the side keys beside it, and lists each output line, as the [browser decision record](../../../../docs/adr/show-the-simulator-in-a-browser-through-a-loopback-server.md) states.
A drag around the ring turns the knob by one detent for each 18 degrees, and the wheel over the device turns it too.
The 18 degrees stay a judgment until a device session counts the detents.
A press, a hold, or a drag on the panel reaches it as a contact, and a ring under the pointer shows the contact until the lift.
Buttons in the disclosure `More inputs` give each turn, `Tap`, and `Swipe` without a path gesture, as [success criterion 2.5.1](https://www.w3.org/TR/WCAG22/#pointer-gestures) asks of path-based gestures.
The character keys act only while the device has focus, as [success criterion 2.1.4](https://www.w3.org/TR/WCAG22/#character-key-shortcuts) permits, and the output list takes the [`log` role](https://www.w3.org/TR/wai-aria-1.2/#log).
The server takes `--replay`, `--serial`, and `--card` as the window does, refuses another host name, and takes an input only with the header `X-Knob-Input`.
The fast gate checks the black and white palette and rejects handwritten scripts and inline event handlers.
It builds the WebAssembly module and tests the bindings and input rules without a browser.
A graphical check requires a separate browser session.
`mise x -- just sim-arguments` runs the simulator argument check alone.
`mise x -- just traces` writes the driver traces again after a driver record, a stub, or a harness changes.
`mise x -- just peripherals` runs the peripheral registry gate alone.
`mise x -- just docs` checks the references, the source inventory, the preserved files, the private copy manifest, and the decision records.
`mise x -- just dependencies` checks advisories, licenses, bans, package sources, and secrets.
`mise x -- just sources` retrieves preserved files that are absent or altered and refuses bytes whose digest differs from the inventory.
It retrieves the unsaved files of the inventory into `target/unsaved-sources` under the same rule.
Each recipe runs `xtask` from its own build directory so that the checks can rebuild the workspace.

## Firmware workspace

The firmware lives in `firmware/`, a separate Cargo workspace on the Espressif framework.
It targets `riscv32imafc-esp-espidf` with the dated nightly in `firmware/rust-toolchain.toml` and rebuilds the standard library.
The first build downloads the framework and its C toolchain into `firmware/.embuild`.
`mise x -- just firmware` builds the bring-up image and the image of the `knob` program for three variants.
It writes merged 32 MB images under `target/firmware`, and the image of the `knob` program carries that name before its variant.
Beside each merged image of the `knob` program, it writes the app image that `knobctl update` sends, such as `knob-radio-a-update.bin`.
The release profile takes `opt-level = 3`, and the board defaults set `CONFIG_COMPILER_OPTIMIZATION_PERF` for the C code, which the gate requires.
The Rust bindings derive the C level from the profile, and a profile with debug information gives `-Og`, so the defaults override that level.
A change of the profile gives the build script of the bindings a new output directory and leaves the earlier one in place.
The gate reads the bootloader and the generated settings from the directory that Cargo names in its `build-script-executed` message for `esp-idf-sys`, so a stale directory changes no outcome.
The speed guide of the framework release `v5.5.6`, `docs/en/api-guides/performance/speed.rst`, names `-O2` among the settings that speed up most code.
The `radio-a` and `radio-b` variants use framework release `v5.5.6`.
The `idf61` variant uses release `v6.1` with the newlib C library.
The build script extracts the radio image of `esp-extconn` 0.3.3 for `radio-a`, `idf61`, and the emulator.
It extracts the image of release 0.4.0 for `radio-b`.
The firmware gate checks the SHA-256 digest of the radio image in each device program.
`xtask` passes the toolchain name to Cargo and sets `RUSTUP_TOOLCHAIN`, because a child process otherwise inherits the host toolchain.
Each variant builds in its own directory under `firmware/target`.
`xtask` writes the component manifest of each variant with absolute paths, because the framework build resolves relative paths from its own crate.
The `radio_host` component configures the framework for a separate radio.
The component manifest name includes a digest of the inputs to force a rebuild after a change.
The fast gate checks the transitive dependency graph for each product and identifies each build script and native link.
The firmware gate checks the [compiler commands](https://cmake.org/cmake/help/latest/variable/CMAKE_EXPORT_COMPILE_COMMANDS.html) for the bootloader and the program.
Each command must name the source file in its entry.
The gate sorts paths relative to `components` and `out`, with the root label and a line ending for each entry.
It compares the SHA-256 digest of the list with the one for the target.
Review the source changes before updating a digest in `xtask/src/native.rs`.
It compares file symbols in each executable with the compiler inputs and the registered runtime and wireless files.
`mise x -- just firmware-clippy` runs strict Clippy on the firmware for every variant.
`mise x -- just flash <port>` writes the merged image of the `knob` program of `radio-a` to the device on a serial port, and a second argument names another variant.
The firmware keeps `unsafe` inside `firmware/src/ffi`, where each module states why it needs a foreign call.
The registry in `verification/unsafe.toml` names each module, its reason, its foreign functions, and its callbacks.
The fast gate checks unsafe operations, foreign calls, callbacks, and interrupt registration.
Use `sys::` paths for calls and function pointers so the gate can identify the binding.
The gate rejects imports that hide a foreign function or rename the module.
Each unsafe block and implementation requires one safety argument on the preceding line.
The image gate verifies the location of the clock repair handler and rejects calls from the handler.

## Emulator probe

`mise x -- just firmware-probe` builds the probe program for the `emulator` variant and runs it on an emulated ESP32-P4.
The variant adds `firmware/sdkconfig.defaults.emulator` to the `radio-a` settings, because the emulator models no external RAM part.
The command merges an 8 MB image, because the emulator's 16 MB flash part needs a vendor driver that the ESP32-P4 build leaves out.
It writes a fuse image with block version 1, because startup otherwise calibrates the analog converter, which the emulator doesn't model.
The command needs `qemu-system-riscv32` from Espressif release `esp-develop-9.2.2-20261109` or a later one, which adds the `esp32p4` machine.
`mise x -- just emulator` downloads the archive of that release for the host from the release of the publisher and checks its SHA-256.
The task runner pins the digest of each platform archive, which equals both the checksum file of the release and the digest that GitHub lists for the asset.
A file with another digest leaves the target directory, and a matching archive unpacks under `target/emulator` in a directory of its release.
The probe takes the emulator that `P4KNOB_EMULATOR` names, then the installed copy, then the name on the search path.
A copy under a temporary directory lost its chip image to the cleanup of that directory once, so the probe found an emulator that printed nothing.
The command writes the serial transcript to `target/firmware/probe.log` and stops the emulator after the probe finishes, crashes, or runs for 120 seconds.
It then runs the `knob` program on the emulated chip and writes its transcript to `target/firmware/knob-probe.log`.
The probe program starts the coprocessor on a thread of its own and prints whether the start succeeded, failed, or still waits after 40 seconds.
A firmware radio start runs on a task of its own away from the device tasks.
A start without an answer takes about 26 seconds on the emulated chip.
The [emulator checks](verification.md#emulator-probe) reject allocation failures and watchdog reports even when the other tasks progress.
The program prints its start with both raw side key levels and the outcome of each start: the USB port, the timer guard, the store, and the stream.
The program reports the sizes of the future of `run` and its shared state in bytes.
It then prints three status statements 1.5 seconds apart.
A status statement counts the reads of the sampler, the waits of the tasks, the drives of the panel reset line, and the lost samples.
It also names `idle_permille`, the thousandths of the time since the statement before that each core spent in its idle task.
The board defaults keep run time statistics with the 64-bit counter of the timer, and the rule of `p4knob_bsp::load` turns two readings into the share.
The kernel adds a run of the idle task to its counter when the core switches away from it.
A run that spans a reading moves into the next interval.
After the line `knob later`, the program prints `knob load` with the shares of each 30 s, which show the load at rest and while the screen stays dark.
After the third status statement, the program confirms its image when the rule of the update module holds.
It prints `knob image` with the slot state before the confirmation and `confirmed=yes`, `no`, or `failed`.
It also confirms its image before a restart after a profile write, because the host link carried that write.
The boot settings turn app rollback on, so the bootloader returns to the image before an update that resets before its confirmation.
The [rollback decision record](../../../../docs/adr/confirm-an-updated-image-once-its-tasks-run.md) states why the program confirms at those points.
The `Program` adapter takes the outcomes that the start line prints, and it reads the counters of the sampler and the guard on each call.
It reads the stack of the task that calls it, the main task that runs the device tasks, so it looks no task up by name.
The console counts each drive of the reset line, three for a start that passes the reset steps, and a failed drive ends a start.
The sheet `Program` counts the starts.

## Assistant session

`mise x -- just assistant-session` runs the production tasks on the bench beside a broker and Home Assistant in local containers.
The containers take Eclipse Mosquitto 2.1.4 and Home Assistant 2026.11.2 by their digests and publish their ports on the loopback address alone.
The broker takes the synthetic users of the knob and of Home Assistant, and no anonymous client.
The relay and firmware share the Rust client and packet codec of `device-sockets`.
The relay connects to the broker with the fields from the runtime.
It requests a retained `offline` message at quality of service 1 on connection loss.
It forwards publications and reports connection and Home Assistant status changes to the bench.
The session makes the first user of a fresh Home Assistant through its onboarding interface.
It adds the broker integration through the configuration flow, whose broker step in release 2026.11.2 refuses a form without the section `other_settings`.
The section holds `set_client_cert`, `set_ca_cert`, and `transport`.
The session then adds an automation through the configuration interface and waits for each state that it checks.
At its end, the session removes both containers and their network, and a failed session keeps their logs under `target/assistant-session`.

## Vendored sources

`vendor/esp-idf-hal` and `vendor/esp-idf-svc` hold the crates.io archives of both crates with the changes that `UPSTREAM.toml` names.
The preserved `vendor/esp-extconn` tree supplies the firmware and calibration headers.
The build uses Rust for the host driver and compiles no C source from that tree.
The documentation gate compares every vendored tree with its archive or its recorded digests.
It rejects a changed file that `modified_files` omits, a listed file that equals upstream, a missing file, and an extra file.
The project prohibits optional comments in authored files, including tests, configuration, and simulator fixtures.
The gate recognizes legal notices, required directives, and safety arguments for the registered foreign functions.
`.ocomment.toml` excludes vendored and preserved trees from comment rewriting.
The documentation gate compares comments in local Rust patches with the source archives in order.
It rejects local explanations, duplicate comments, and new documentation attributes.
The project rule covers each `UPSTREAM.toml` record.
The radio tree must match the original files by digest.

## Bounded verification

`verification/Dockerfile` pins the Debian 13 Rust image by its index digest and installs Kani, cargo-mutants, cargo-fuzz, and a dated nightly toolchain with Miri.
`verification/inventory.toml` names the nightly toolchain and the version of each tool, and the image build takes them as build arguments.
A build without those arguments fails, so the inventory holds the one copy of each version.
The Kani bundle for 64-bit Arm Linux needs version 2.39 of the C library, which the Debian 12 image lacks, so the image follows Debian 13.
The image build starts each tool once, so an image with a tool that can't run on its base fails to build.
Each interpreter run prepares its own sysroot, because a sysroot prepared during the build carries other settings than the runs in the project.
`mise x -- just verification-image` builds it for the processor of the host and writes its identity to `target/verification-image.id`.
`mise x -- just proofs`, `mutations`, `fuzz`, `miri`, and `campaign` refuse to start without that identity.
Each suite reads the identity once, so each of its containers runs the same image.
On a machine with `~/.config/dotfiles/bounded-tools.toml`, they run through `dotfiles bounded run`, and elsewhere through `docker run` with 2,048 MiB of memory, two processors, and 256 processes.
Each tool command of a suite runs in a container of its own, because the policy stops a container after 900 seconds.
Inside the image, the task runner reads `verification/inventory.toml` and runs the command of its index, and the first failing command stops the suite.
After the last command passes, `xtask` writes the receipt of the suite to `verification/receipts/<suite>.toml`.
A receipt holds its layout, the suite, the result, the image, and the count of containers.
It also holds the SHA-256 of the inventory, the digest of the covered files, and the tool versions of the inventory.
Both digests come from before the first container, and a run whose inventory or covered files change on the way writes no receipt.
The runner hands each container the digest of the covered files in `P4KNOB_COVERED_SHA256`, and the container computes the digest of the files that it reads before its tool runs.
A container refuses its command when the two digests differ, because a mount can show an older or cut copy of a file for a short time after an edit.
A container started without that variable compares nothing and says so.
A failed command writes the receipt of a failure, so an earlier pass over the same digests stops holding, and a run that stops early writes nothing.
A suite covers each package that its commands build, with the path dependencies in every dependency table of each package.
A package brings its manifest, its build script `build.rs`, and the Rust files under its `src` directory.
The proof and interpreter commands select packages by name, with `device-core` as the default.
The mutation suite and the campaign cover the source and test trees of all five packages.
The interpreter adds each selected test and its nested modules.
The fuzz suite builds the fuzz package and adds the file of each target.
Each suite covers workspace build settings, files embedded with literal paths, and the workspace lockfile for external dependencies.
The fuzz workspace uses `fuzz/Cargo.lock`.
The digest takes the paths in byte order.
For each path it takes the length of the path, the path, the length of the file, and the bytes of the file.
Each length takes eight little-endian bytes.
The [receipt decision record](../../../../docs/adr/hash-the-packages-that-a-bounded-suite-builds-into-its-receipt.md) states why the covered files end there.
`mise x -- just check-assurance` computes both digests again from the files of the checkout, without the container engine.
It refuses a missing receipt, a receipt without a pass, and a receipt whose inventory or covered files differ, and each refusal names the suite and the cause.
It also refuses a receipt of another suite, other tool versions, and another count of containers than the inventory gives the suite.
The fast gate doesn't run it, so an edit of a covered file leaves `mise x -- just check` green and the receipt stale.
The hosted check workflow runs it after the fast gate, so a pull request with a stale receipt fails there.
The mutation suite tests changed lines since `mutation_base` in the core, board, runtime, socket, and host packages.
It also tests each complete source file in `transition_files` for input, connection, and update transitions.
The runner rejects untracked mutation sources.
It writes the changed lines and the full transition files to `target/mutants/base.diff`.
The 16 shards use `--in-diff`, so a change to a test still exercises the transitions.
A timeout leaves the result open.
`mise x -- just campaign` tests every mutant of the mutation files in the shards that the inventory names, and each shard keeps its outcomes under `target/mutants`.
The campaign checks that the inventory and covered files match `HEAD` and records the commit.
`mise x -- just check-assurance` accepts a campaign receipt whose commit equals `mutation_base` and lies in the history of the checkout.
It also compares the receipt with the SHA-256 of the inventory at that commit and with the tool versions of the present inventory.
After a campaign passes, `mutation_base` takes its commit, and the other four suites run again over the new inventory.
A campaign runs on `main` after a merge, because a squash merge leaves the commits of a branch outside the history of `main`.
The [hosted check decision record](../../../../docs/adr/run-the-fast-gate-on-hosted-runners-and-the-heavy-suites-on-local-machines.md) states which checks run on hosted runners.
The [mutation decision record](../../../../docs/adr/mutate-device-transitions-across-packages.md) explains the scope and the split by package.
Each mutation run copies the checkout without its ignored files, because a copy with the build trees took nine minutes of each shard.
An exact harness name takes the path of the proof module.
Each fuzz run starts from an empty corpus under `/tmp` in its container, so its run count and seed bound it.
A crash leaves its input under `fuzz/artifacts`.
The profile target also applies its input as edits to the body of the built-in desk profile.
Raw bytes reached no accepted profile within the run count, so its round trip check never ran without those edits.
Under the interpreter, the rotation walk of the settings tests visits every seventh coordinate and the last one.
The whole walk takes the interpreter more than twelve minutes, and the native test still visits every pixel.
The proof modules in `device-core` and `p4knob-bsp` compile under the `kani` configuration.
The harnesses exercise clock rollback, stale input, slot release, and image activation with explicit loop bounds.
The fuzz targets live in the `fuzz` workspace, whose lockfile the dependency check covers.
The fast gate compares the inventory with the proof harnesses, fuzz targets, mutation files, and selected interpreter tests.
Each mutation package includes every Rust source file under `src` except its proof module.
Git must track a source file before it enters the mutation diff.
A temporary mutation outside cargo-mutants restores its file afterward.
A comparison with the index or with a hash taken before the change confirms the restore.

## Source inventory

Each `[[source]]` record names its `url`, `retrieved`, `model`, `revision`, `license`, and `unverified` fields.
A record with `local_file` also names the `sha256` of the saved bytes.
Saved files live under `references/upstream` and keep the publisher's bytes.
Add a record before citing a new source, and save bytes only when the license permits redistribution.
A record with `unsaved_file` names the `sha256` of a file that a gate compiles and that the repository never keeps.
Such a file lives under `target/unsaved-sources`, and a record names one of the two places at most.
Use `unsaved_file` for a source whose license limits where its bytes may go, as the codec device component's license does.
State what the delivered unit still has to confirm in the `unverified` field.
A record may name in `snapshot` an existing Internet Archive capture of its address, and the gate requires the form `https://web.archive.org/web/<14 digits>/<address>`.

Keep a source whose terms keep its bytes out of the repository in `references/private-copies.toml` instead of the inventory.
Its `[archive]` table names the `root` below the home directory that holds one directory for each copy.
Each `[[copy]]` record names the inventory fields with `title` and `publisher`, and it adds the `private_path` and the `sha256` of the copy.
The documentation gate requires each field, an `https` address, a digest of 64 lowercase hexadecimal digits, and a path of one file in its own directory below the root.
It rejects two records with one directory or one address, a malformed snapshot, and a source that the inventory describes too.
The gate reads no copy, because a checkout on another machine holds none, so compare a copy with its digest on the machine that keeps it.
Save each download alone in a new directory, and look up a capture without submitting one.

## Decision records

A record in `docs/adr` takes the name of its decision and a `date` in its front matter.
It carries the sections Status, Context, Decision, Alternatives, Consequences, and Confirmation in that order.
The documentation gate rejects a record that lacks a date, a title, or a section.
