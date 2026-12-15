# First device session

The session writes the `knob` program to the delivered device, reads its console, and then uses the device as a USB knob on a Mac.
The later steps update the device over the cable and walk through the radio, the broker dial, and the programs of the Mac.
The [verification reference](../../.agents/skills/waveshare-esp32-p4-knob/references/verification.md#completion-before-device-delivery) separates the Rust transport measurements from earlier checks.
Record each observation in the [device record](../acceptance/device-measurements.toml) with its command, the commit of the firmware, and its verdict.

## Build the images

Run the fast gate and the firmware gate on the commit that the session writes to the device.

```sh
mise x -- just check
mise x -- just firmware
```

The firmware gate writes the merged image of each variant under `target/firmware`, and `knob-radio-a.bin` holds the `knob` program of the main variant.

## Read the chip

Plug the cable in with the orientation that reaches the console.
One orientation connects the CH343P bridge to the console pins, and the other connects the USB port of the chip, as the [hardware reference](../../.agents/skills/waveshare-esp32-p4-knob/references/hardware.md#console-and-flashing) states.
Flipping the plug powers the board up again.
With a cable that has USB-C plugs at both ends, turn the plug at the board, because a turn at the Mac keeps the orientation at the board.
macOS keeps a new accessory off the bus until a setting admits it, and the first session found the switch `USB drive` under `Storage`, which macOS turned off again at the next plug.
The bridge shows as `USB Single Serial` and a port `/dev/cu.usbmodem` with a number, and `espflash list-ports` names no port for it.

```sh
mise x -- espflash board-info --chip esp32p4 --port PORT
```

Replace `PORT` with the port of the bridge.
The board information names the revision of the chip, and the images accept revision 3.0 and later.
The first delivered board reported revision `v3.2`, as the [device record](../acceptance/device-measurements.toml) states.

Read the whole flash twice before the first write, because the write replaces the factory firmware.

```sh
mise x -- espflash read-flash --chip esp32p4 --port PORT --baud 921600 0x0 0x2000000 factory-a.bin
```

Each read takes about 8 minutes, and two reads differ in the settings partition alone, which the factory program rewrites at each start.
Keep the files outside `target`, because `cargo clean` removes that directory.
`espflash write-bin --chip esp32p4 --port PORT --baud 921600 0x0 factory-a.bin` writes the factory state back.

## Write the image

```sh
mise x -- just flash PORT
```

The recipe checks the image as the firmware gate does, prints the commit of its source as `source=`, and writes all 32 MB at `0x0`.
The program prints the same commit as `knob source=` at its start, with `-dirty` when the build saw a changed or untracked file outside the ignore rules.
The write replaces the factory firmware and the stored settings.
A second argument such as `radio-b` or `idf61` writes another variant.
The flasher resets the chip into its serial bootloader through the bridge.
When it can't connect, hold the `BOOT` key while the plug goes in on the console side, and keep the key down until the flasher connects.
That step is an inference that no device has confirmed, because the page below describes a key held during a reset, and the plug resets the board.
The chip enters its serial bootloader when GPIO35 is low and GPIO36 is high on reset, as the [esptool page on boot modes](https://docs.espressif.com/projects/esptool/en/latest/esp32p4/advanced-topics/boot-mode-selection.html#manual-bootloader) states, and the `BOOT` key pulls GPIO35 low.
No board source shows the circuit of GPIO36, so a key that fails to enter the bootloader points at that pin first, as the [part reference](../../.agents/skills/waveshare-esp32-p4-knob/references/parts.md) records.
The [saved flashing instructions](../../.agents/skills/waveshare-esp32-p4-knob/references/upstream/knob/firmware/README.md) write the factory image back with esptool.
The same esptool command takes `target/firmware/knob-radio-a.bin` in place of the factory file when the pinned flasher fails with the delivered chip.

## Read the console

```sh
mise x -- espflash monitor --chip esp32p4 --port PORT
```

The program prints a start line with the levels of both keys and the start of the USB port, the timer guard, and the store.
The level of the `PWR` key at rest settles its open polarity, and the `BOOT` key reads high at rest.
Three status lines follow at intervals of 1.5 s with the counts of switch reads, clock waits, panel resets, and lost samples.
Each status line also gives the fewest free bytes of the main stack so far, and the device record keeps the last one.
The line `knob image state=valid confirmed=no` follows them.
The bootloader of release `v5.5.6` [writes a valid entry](https://github.com/espressif/esp-idf/blob/v5.5.6/components/bootloader_support/src/bootloader_utility.c#L486-L500) for the first update slot when it starts that slot from blank update data.
The [device record](../acceptance/device-measurements.toml) includes boots that printed the line with a valid slot.
The program confirms an image when its slot still awaits verification.
The growth of the read count between two status lines gives the period of the sampler callback, which the program sets to 500 µs.

Type `help` and a line end in the window of `espflash monitor`, and check that a line that starts with `console commands` follows.
Type `wifi join NAME`, a tab, the passphrase of the network, and a line end, and check that `console wifi kept` follows with the lengths of the name and the passphrase.
The window shows no typed character, so the passphrase stays off the screen.
Type `wifi status` a few seconds later, and write down the state that the reply gives.
`wifi forget` removes the credentials again, and `info` reports the version of the program, the slot of the profile, and the counters of the host link.

## Look at the panel

The panel shows a frame once the display link starts, and a turn of the knob changes the frame.
Look for the brightness of the frame, for a tear while it changes, and for a frame that stays after a turn.
The display task waits for each copy of a frame on the thread of the device tasks, so a device that stops answering after a frame points at that copy.
A change of brightness while the frame stays on shows that the panel takes a command during the pixel stream.

## Use the knob on a Mac

Flip the plug to the USB side, which restarts the device without its console.
The Mac configures the device as one composite device, and a turn of the knob changes the volume under the default profile.
The [interaction reference](../../.agents/skills/waveshare-esp32-p4-knob/references/interaction.md) states what each turn, contact, and key does on each page.
The checks of this step are the delay of a report and what the Mac does with the keys F16 to F19.
They also cover the app switcher under a hold, Command with the Left arrow key without a switcher, and the modifiers of a hold in a report of their own.
Put the Mac to sleep and wake it, and pull the cable and put it back within a second.
The link has to come back each time without a key that stays down.

## Contacts, motor, and store

Rest a finger on the panel and turn the knob, and note whether the turn starts before the ring menu opens at the `LongPress` time.
Hold a contact that keeps Command down and watch what the Mac does.
In the console orientation, set `Vibration` to a strength first, because a new device leaves the motor off.
A tick on each step of the knob then shows the motor adapter.
The timer guard then logs how often it restored a counter when its tail ends.
Change a setting, flip the plug twice, and check that the setting stays.

## Quiet panel and clock

Leave the device alone for two minutes, and check that the panel dims after 10 seconds and turns dark after one minute under the defaults.
The dark panel shows that it takes the display-off and sleep-in commands over the display link, which no driver of the publisher sends there.
A step of the knob then lights the panel and changes no volume.
Run `knobctl time`, so the device takes the time of the Mac, and write a profile, so the device restarts.
The clock tool shows the time after the restart, because the real-time clock kept it.
A clock that shows dashes after the restart points at the oscillator flag or at the free byte of the clock.
Open `Tools` and `Alarm`, turn the knob to the next whole five minutes, and arm the tool with the `BOOT` key.
Check that the motor plays the signal of a timer end at that minute and that `Ringing` shows until the next input.

## Battery

Open the row `Battery` of the device list on a unit with a battery, and note the percentage and the state under it.
Expect `Charging` or `Charged` while a plug supplies the board.
Pull the plug and expect `On battery` within two seconds, because the bus task reads the power manager at that interval.
A view that states `Not read` points at the identity or the transfers of the power manager, and `No battery` on a unit with a battery points at the status bit.
Write the percentage and each state into the device record, so a later session can compare the charge mode bits.

## Motion

Leave the device still until the panel turns dark, and lift it.
Expect the panel to light within a fifth of a second.
The next knob step changes no volume, because a panel that a motion woke takes the next input as its wake.
Type on the same desk while the panel is dark, and note whether the panel lights.
A lift that never lights the panel points at the address of the sensor, because the firmware reads `6Bh` alone and the publisher's example also probes `6Ah`.

## Bus answers

Open `Device`, `Diagnostics`, and `Bus`, and write its four lines into the device record.
The power line names the identity, both status registers, and the percentage register of the power manager.
The motion line names the identity of the sensor and whether its setup held, and the sample line follows a turn of the unit within two seconds.
The clock line names the oscillator flag and the free byte, which the preceding clock check reads after the daemon sends the time.
A line that states `no answer` or `chip` with another byte answers the questions of the preceding checks directly.

## Instrument interface

Write a profile with a layer that binds `midi` actions through `knobctl apply`, with a relative control change on the steps and a note on the tap.
Open an app on the Mac that lists incoming Musical Instrument Digital Interface (MIDI) messages, turn the knob both ways, and tap the panel.
Write which relative mode of the host reads one step as one step, and whether each note-off follows its note-on.
Quit that app, turn the knob a few steps, and open it again, then write whether the packets of the closed time arrive late.
Open `Device`, `Diagnostics`, and `USB`, and write its five lines, where `MIDI dropped` counts the sets that found no host or no room.

## Sound

The sound starts at off, so open `Settings` and `Sound` and turn the knob to `Soft`.
Listen for a pop at that first step, because the amplifier turns on with the first sound, and for a tick at each later step.
Turn through `Medium` and `Loud`, and write how loud each value is and whether a tick distorts.
Keep one value with the `BOOT` key, turn the knob on a layer, and check that each detent ticks once.
Write whether a hiss stays between two ticks while the sound is on.
Turn the sound back to `Off`, and listen for a pop when the amplifier turns off a tenth of a second after the last tick.
Start a timer of one minute with the sound off, and check that three tones play with the three pulses of the motor.
Write how long after the first pulse the first tone starts.
For a device without any sound, open `Device` and `Audio`, and write the four lines of the page.
A failed path with refused sounds points at the codec on the bus or at a stream that never started.
The first line of the `Program` page and the `stream` flag of the start line separate the two.
Dropped sounds point at the stream, and counted sounds without a tone point at the frame format, the amplifier, or the speaker.

## Microphones

Open `Device` and `Microphones`, and write the input path and both levels of a quiet room.
Speak at the device from a hand's length, and write how far each level rises.
Rub a finger near each microphone in turn, and write which line rises, so a later issue knows which slot carries which microphone.
A level that shows dashes points at the input channel of the stream, and a level that stays silent points at the codec or at the frame format.

## Program

Open `Device` and `Program` in the console orientation, and compare its first line with the outcomes of the start line.
Compare the reads in a second with the growth of the read count between two status lines, and expect 2,000 for the sampler period of 500 µs.
Compare the lost samples, and expect three panel resets of the console for each panel start, because a start that passes the reset steps drives the line three times.
A ratio below three points at a start that a failed drive of the reset line ended.
Write the fewest free bytes of the main stack from the page and from the last status line, and compare the guard repairs with the sum that the guard logs.
Flip the plug to the USB side, where the page shows the same lines without the console.
Lost samples that grow during use point at a core that falls behind the sampler, and guard repairs that grow point at the motor.

## Card

Insert a card with a File Allocation Table (FAT) file system, open `Device`, `Diagnostics`, and `Card`, and write the size and the free space that the page shows.
Compare both with what a Mac states for the same card, where the page drops the rest below its last digit.
Take the card out, press `BOOT` on the page, and check that the page shows `No card`.
Insert a card without a FAT file system, press `BOOT`, and check that the page shows `No file system`.

## Host link and profiles

Open `Device`, `Diagnostics`, and `Host link`, and run `knobctl status` three times on the Mac.
Each run sends one frame and leaves once, so write how far `Frames` and `Departures` grow.
Write a profile to the second slot with `knobctl apply`, open `Profiles` after the restart, and check that the page names that profile on its second slot line.
Bind a tap to `{ profile = "next" }`, tap twice, and write which slot each tap shows.

## Text macros

Open `Keyboard` in the settings of the Mac and write which layout macOS applies to the knob, because it may differ from the layout of the built-in keyboard.
Write a macro with `text` of every printable character under `layout = "us"` and type it into a text editor, then repeat it under `layout = "jis"` with an input source of the Japanese layout.
A macro holds 8 characters, so split a longer text over more than one macro.
Write each character that the editor shows differently, because no source confirms the table of the Japanese layout.

## Update over the cable

Commit a change and run the firmware gate again, so the new image names another source than the written one.
The gate writes `target/firmware/knob-radio-a-update.bin`, the app image that an update sends.
In the USB orientation, find the port of the device with `mise x -- espflash list-ports`, and run the update.

```sh
mise x -- just knobctl --port PORT update target/firmware/knob-radio-a-update.bin
```

The program prints `the device took the image and starts it`, and the device starts the new image 300 ms later.
Write how long the update took.
The new image confirms itself about 4.5 s after its tasks start, and a reset before that returns the device to the image before.
Wait ten seconds and flip the plug to the console side.
The boot log of the framework names the `App version` and the `ELF file SHA256` of the running image.
Write both, and the line `knob image` that follows the status statements, which reads `state=valid confirmed=no` after a confirmed update.
The [device record](../acceptance/device-measurements.toml) reports a valid image when the board started again after the USB update to `529c06ffe895`.
The program had no pending image to confirm on that boot.
Compare `knob source=` with the commit of the update.
A return to the previous source can mean the bootloader rolled back the update.

## Network credentials from the Mac

In the USB orientation, hand the device the credentials of a network.

```sh
mise x -- just knobctl --port PORT wifi NAME
```

Type the passphrase and a line end, and check that `the device keeps the credentials` follows.
The terminal echoes the passphrase, so keep the screen to yourself.
Open `Wireless` and `Wi-Fi` from the system list, and write the first two lines of the sheet after a minute.
A sheet that states `Joined` shows a join over the coprocessor, and a count of failed joins shows how often the radio tried before.
`mise x -- just knobctl --port PORT wifi --forget` removes the credentials again.

## Network time

The sheet `Wi-Fi` states `Time synced` on its third line once the time server answered after a join.
Write how long after `Joined` the line changed.
Open `Tools` and `Clock` without the daemon, and write how far its minute lies from the clock of the Mac.
The network time keeps the local offset that a host gave last, so a device that never met the daemon shows universal time.

## Broker dial

Pick a broker that Home Assistant uses on the same network, with a user for the knob.

```sh
mise x -- just knobctl --port PORT broker HOST:1883 --user USER
```

Type the password and a line end, and check that `the device keeps the broker` follows.
The fourth line of the sheet `Wi-Fi` turns to `Broker connected`, and Home Assistant lists the device `P4 knob` with six digits and its entity `Dial`.
Write the time from the keep to `Broker connected` and the name of the entity.
Write a profile with a layer that binds `{ assistant = "clockwise" }`, `{ assistant = "counterclockwise" }`, and `{ assistant = "tap" }` through `knobctl apply`.
Turn the knob on that layer, tap the panel, and write the events that the logbook of the entity shows.
Restart Home Assistant, and check that the entity comes back without a restart of the device.
Pull the plug, and write how long Home Assistant takes to mark the entity unavailable.
The client requests a keep-alive interval of 120 s and sends a ping every 60 s.
The broker can take up to 180 s to publish `offline`.

## Bluetooth hosts

Flip the plug to the console side, which leaves the USB link down, so the reports take the radio.
Open `Wireless`, `Bluetooth`, and `Host`, and check that `Host 1` is the kept host.
Pair `P4 knob` in the Bluetooth settings of the Mac, and turn the knob to check that the volume changes.
Write whether the pairing asked for a code and how long the first report took after the pairing.
Keep `Host 2`, pair a second host, and then keep `Host 1` again.
Write whether the first Mac reconnects and how long its first report takes.
Choose `Pair` on `Host 1`, and check that the first Mac stays out until it pairs again.
Write whether the console shows `radio security request` at each pairing, because the input profile starts the security of each connection.
For each `radio security` line, write the address and the address type at the pairing and at the next reconnection of the same Mac.
Flip the plug back to the USB side, and check that the reports return to the cable.

## Dial of a host

In the USB orientation, show a dial from the Mac.

```sh
mise x -- just knobctl --port PORT dial --label Volume --min 0 --max 10 --value 5
```

Turn the knob both ways and tap the panel, and check that a line such as `turn +1 6` or `tap 6` follows each input.
Write the delay between a detent and its line, and whether a step at a bound keeps the value.
Press `PWR`, and check that the dial closes and the program ends.

## Gauges

Run `knobctl daemon` with a configuration, and open `Tools` and `Gauges` on the device.
The sheet shows `Load` and `Memory` with their percentages after the first welcome, and every 2 s after it by default.
Write both values beside what `Activity Monitor` shows for the load and the memory pressure.
End the daemon, and check that the sheet states `Host left` over the last gauges.
