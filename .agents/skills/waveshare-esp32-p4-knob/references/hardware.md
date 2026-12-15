# Hardware and protocol

## Model boundary

The [saved overview](upstream/knob/README.md) identifies an ESP32-P4NRW32X with 32 MB of flash and 32 MB of pseudo-static RAM.
The board carries a 1.75-inch 466 × 466 AMOLED panel with a CO5300 controller and a CST9217 capacitive controller.
The panel uses the Display Serial Interface (DSI) of the Mobile Industry Processor Interface (MIPI) alliance.
The overview also lists an ESP32 coprocessor, an AXP2101 power management unit, a PCF85063 clock, and a QMI8658 motion sensor.
Audio uses an ES8389 codec, an ES7210 microphone converter, and an NS4150B amplifier on the adapter board.
The controls are rotary direction switches and a vibration motor behind a DRV8837 driver.
The [product documentation](https://docs.waveshare.com/ESP32-P4-Knob-Touch-AMOLED-1.75X) covers the `1.75S`, `1.75S-EN`, `1.75B`, and `1.75B-EN` variants.
The `1.75S` and `1.75B` variants include a 3.7 V 800 mAh battery on a PH1.25 header, and the EN variants include none.
The [saved board notes](upstream/boards/docs/BOARDS.md) say the publisher compared the pins with a product schematic that it doesn't publish.
Every pin, polarity, and timing in this reference comes from publisher source code or documentation.

## Chip revision and memory

In the saved overview, the publisher asks Arduino users to select a chip variant of revision 3.00 or newer.
The [saved wireless build record](upstream/knob/examples/arduino/libraries/KnobWireless/NOTICE) builds for revision 3.1 or newer through `CONFIG_ESP32P4_REV_MIN_FULL=301`.
No source states the exact revision of delivered units, so the firmware accepts revision 3.0 and newer.
The first delivered board reported revision `v3.2`, as the [device record](../../../../docs/acceptance/device-measurements.toml) states.
The [saved board defaults](upstream/boards/boards/esp32_p4_knob_touch_amoled_1_75/sdkconfig.defaults.board) select `QIO` flash at 32 MB and `HEX` mode memory at 200 MHz.
The same file lowers the bootloader log level because the `QIO` bootloader otherwise exceeds the space before the partition table at `0x8000`.

## Pin ownership

The [saved pin configuration](upstream/knob/examples/arduino/libraries/board_config/pin_config.h) and the [saved peripheral definition](upstream/boards/boards/esp32_p4_knob_touch_amoled_1_75/board_peripherals.yaml) agree on every assignment below except the `PWR` key level.
The shared I2C bus uses GPIO7 for `SDA` and GPIO8 for `SCL` with internal pull-ups.
The audio I2S port uses GPIO13 for `MCLK`, GPIO12 for `BCLK`, GPIO10 for `WS`, GPIO9 for `DOUT`, and GPIO11 for `DIN`.
GPIO53 enables the amplifier at a high level.
GPIO20 reads the clockwise knob switch, and GPIO21 reads the counterclockwise knob switch.
GPIO22 and GPIO23 drive `IN1` and `IN2` of the motor driver.
GPIO35 reads the `BOOT` key, which pulls its pin low.
GPIO2 reads the `PWR` key.
GPIO3 carries the clock interrupt, and GPIO4 and GPIO5 carry the two motion sensor interrupts.
GPIO29 resets the panel at a low level.
GPIO27 resets the capacitive controller at a low level, and GPIO26 carries its active-low interrupt.
The card slot uses GPIO43 for `CLK`, GPIO44 for `CMD`, and GPIO39 through GPIO42 for the four data lines.
The [saved transport configuration](upstream/knob/examples/esp-idf/common/knob_wireless/sdkconfig.defaults.wireless) assigns the coprocessor link to GPIO18 for `CLK`, GPIO19 for `CMD`, and GPIO14 through GPIO17 for the four data lines.
GPIO54 enables the coprocessor at a high level, and GPIO6 drives its boot strap.
The product documentation assigns GPIO37 to console output and GPIO38 to console input.
The board crate `p4knob-bsp` lists each of those wires, and it stops the build when two wires share a pin.
The firmware takes each pin through that crate's `wire!`, which stops the build when a pin field and its wire differ.

## The `PWR` key level

The saved pin configuration defines the active level as 1 and notes that the switch reaches the pin through a BSS138 inverter.
The product documentation states that GPIO2 reads high while a finger holds the key and low after release.
The saved peripheral definition instead declares the key as an active-low input with a pull-up.
The [saved side key example](upstream/knob/examples/esp-idf/02_buttons/main/main.c) also counts a press at the low level for both keys.
The firmware follows the pin configuration and the documentation, and the board crate keeps the level in `POWER_KEY_PRESSED`.
The product documentation also connects the key to the power-on input of the AXP2101.
A measurement on the delivered unit decides the constant.
The key decoder takes its first sample as the resting level, so a wrong constant moves the key's action from the press to the release.
The firmware gives the pin a pull-up, as the saved peripheral definition does.
The project judges that a pull-up also fits a pin behind the inverter, because an open drain lets go of the pin for its high level.
The `knob` program prints the raw level of both side key pins at its start, so one look at a device with the keys at rest settles the constant.

## Side key timing

The saved side key example reads both keys every 10 ms and accepts a level after it holds for 30 ms.
No saved source states how long the keys bounce.

## Bus devices

The product documentation lists 7-bit addresses on the shared bus.
The CST9217 answers at `0x5A`, the ES8389 at `0x10`, the ES7210 at `0x40`, the AXP2101 at `0x34`, the PCF85063 at `0x51`, and the QMI8658 at `0x6B`.
The [saved motion sensor example](upstream/knob/examples/esp-idf/10_qmi8658/main/main.c) also probes `0x6A` and expects the identity value `0x05`.
The [saved device definition](upstream/boards/boards/esp32_p4_knob_touch_amoled_1_75/board_devices.yaml) writes three of those addresses in 8-bit form as `0xB4`, `0x20`, and `0x80`.
The [saved power example](upstream/knob/examples/esp-idf/05_axp2101/main/main.c) runs the bus at 400 kHz and reads status, converter, and battery percentage registers without writing any register.
The [saved clock example](upstream/knob/examples/esp-idf/09_rtc/main/main.c) runs the bus at 100 kHz.
One bus owner task serializes every transaction.

## Real-time clock

The [PCF85063A data sheet](https://www.nxp.com/docs/en/data-sheet/PCF85063A.pdf) and the [PCF85063TP data sheet](https://www.nxp.com/docs/en/data-sheet/PCF85063TP.pdf) place a free RAM byte at `03h`.
Both place seconds, minutes, hours, days, weekdays, months, and years at `04h` to `0Ah` in binary-coded decimal.
The product documentation names the chip PCF85063 without its suffix, so the variant on the delivered unit stays unverified, and both variants share those registers.
Bit 7 of the seconds register flags a stopped oscillator, which a start of the chip sets and a write of the seconds clears.
Bit 5 of `Control_1` stops the clock and bit 1 counts the hours from 1 to 12, and a reset clears both.
The time registers block while a transfer reads or writes them, so a reading and a write each take one access that ends within one second.
The chip takes every year divisible by four as a leap year, so its years 0 to 99 run from 2000 through 2099.
The data sheet of the A variant gives the weekday 0 to Sunday and 6 to Saturday, and its reset sets 2000-01-01, a Saturday.
The saved clock example reads seven registers from `04h` and writes none.
The firmware reads `00h` through `0Ah` in one access and writes `03h` through `0Ah` in one access, so it never changes the load capacitance bit of `Control_1`.
The chip answers at 400 kHz, which the A variant states for supply voltages from 1.8 V to 5.5 V.

## Power manager

The saved power example reads each register in one transfer that writes the register and reads its value after a repeated start.
It takes `03h` as the chip identity and accepts `47h` and `4Ah`.
Bit 3 of status 1 at `00h` states a connected battery, and bit 5 states a good supply on the bus input.
Bits 7 to 5 of status 2 at `01h` hold the charge mode, in which 1 charges, 2 discharges, and 0 stands by.
Bits 2 to 0 of status 2 hold the charger status, in which 4 names a finished charge.
`A4h` holds the battery percentage, which the example takes as valid up to 100.
The firmware reads those four registers every two seconds with the same transfer and writes none.
The [device measurements](../../../../docs/acceptance/device-measurements.toml) record a full battery at 100 percent on December 15, 2026.

## Motion sensor

The saved motion sensor example reads the identity at `00h` and expects `05h` before it writes three control registers.
It writes `40h` to Control 1 at `02h`, so addresses advance on each byte and samples come low byte first.
It writes `23h` to Control 2 at `03h`, which it names ±8 g at 250 Hz and the [QMI8658C data sheet](https://files.waveshare.com/wiki/common/QMI8658C.pdf) maps to ±8 g at 1000 Hz.
The motion sensor crate writes the same value and names it by the rate of the data sheet.
The device runs the sensor at 1000 Hz, as the example does.
The crate had copied the name of the example, and no check compared a register value with the data sheet before the data sheet joined the private copies.
It writes `01h` to Control 7 at `08h`, which turns the accelerometer on.
It reads six bytes from `35h` every 25 ms, the X, Y, and Z axes in that order, and takes 4,096 counts as one standard gravity.
Each read writes the register and reads after a repeated start, and each write sends the register and its value in one transfer.
The example reads the levels of both interrupt lines and writes no other register.
The firmware writes the same setup once in each run at `6Bh` alone and reads the six bytes every 100 ms.
The motion sensor on the tested board answered at `6Bh`, and the raw values of all three axes changed during the tilt test.

## Display link

The saved device definition configures one data lane at 480 Mbit/s and a pixel clock of 16 MHz.
The horizontal timing has 466 active pixels, a back porch of 32, a pulse of 4, and a front porch of 32.
The vertical timing has 466 active lines, a back porch of 12, a pulse of 4, and a front porch of 18.
The pixel format is RGB565 in little-endian byte order, and the publisher allocates three frame buffers.
Regulator channel 3 supplies the interface at 2500 mV.
The saved peripheral definition and the saved display bring-up give zero as the reference clock source, which lets the framework choose the source for the chip revision.
The firmware does the same, because the framework stops the program when a source doesn't exist on revision 3.
The panel has no backlight pin.
The [saved board helper](upstream/knob/examples/esp-idf/common/knob_board/knob_board.c) sets brightness by sending command `0x51` with one byte through the panel command channel while the panel streams.
The [saved display bring-up](upstream/knob/examples/arduino/libraries/board_display/src/board_display.cpp) repeats the same lane rate and timing.

## Panel sequences

The [saved panel driver](upstream/esp_lcd_co5300/esp_lcd_co5300_mipi.c) is release 2.0.2 of the component that the saved panel setup calls.
It resets the panel by holding the reset line high for 5 ms, low for 10 ms, and high for 120 ms.
Its start reads three identity bytes with command `0x04` and writes them to its log alone.
It then writes `0x00` to the address mode `0x36` and `0x55` to the pixel format `0x3A`.
Its default table follows with 14 commands, and the saved panel setup supplies no other table.
The table sets the brightness `0x51` to `0xFF`, the column range `0x2A` to 6 through 471, and the row range `0x2B` to 0 through 465.
The table ends with sleep out `0x11`, a wait of 400 ms, and display on `0x29`.
The driver starts the pixel stream after the last command, and it stops at the first command that fails.
Its brightness call accepts 0 through 100 percent and writes the percentage times 255 divided by 100, rounded down, to command `0x51`.
The panel codec sends the stored brightness in the table's place for `0x51`, so the panel never starts at a level that the settings exclude.
The driver sends display on `0x29` and display off `0x28` on its [serial transport](upstream/esp_lcd_co5300/esp_lcd_co5300_spi.c) alone.
The trace shows that the driver adds no display switch on the display link.
The [saved pixel stream panel](upstream/esp-idf/components/esp_lcd/dsi/esp_lcd_panel_dpi.c) of framework release `v5.5.6` sets none either, so a build on that release can't turn this panel off.
The panel codec sends the same two commands over the display link, and a device session has to confirm that the panel accepts them there.
The light of the core turns the pixels off with `0x28` after the time to turn off, so that confirmation decides whether a quiet panel goes dark.
The display task then sends sleep-in `0x10`, which section 7.5.11 of the [CO5300 specification](https://files.waveshare.com/wiki/common/Co5300_Datasheet.pdf) describes as the state of least power.
A wake sends sleep-out `0x11` no sooner than 120 ms after sleep-in, as sections 7.5.11 and 7.5.12 ask.
It turns the pixels on 120 ms after sleep-out.
The publisher driver has no sleep sequence, so a device session has to confirm that the panel leaves the sleep over the display link.
The framework counts a wait in ticks and rounds down, so the 5 ms wait lasts no time at its default tick of 10 ms.
No saved file of the publisher's framework examples sets another tick, and the notice of its Arduino archive states a tick of 1 ms.
The codec states each wait in milliseconds, and the firmware waits at least that long.

## Capacitive controller

The saved display bring-up holds the reset line low for 10 ms and then high for 50 ms.
It then writes the bytes `D1 01 D1 01` to enter command mode.
Each read writes the bytes `D0 00` and then reads 10 bytes.
A report carries a contact when byte 6 equals `0xAB`, the low seven bits of byte 5 are nonzero, and the low four bits of byte 0 equal `0x06`.
The horizontal position is byte 1 shifted left by four bits plus the high four bits of byte 3.
The vertical position is byte 2 shifted left by four bits plus the low four bits of byte 3.
The bring-up subtracts each position from 465, and the saved device definition mirrors both axes.

The [saved controller driver](upstream/esp_lcd_touch_cst9217/esp_lcd_touch_cst9217.c) is release 2.0.0 of the component that the saved panel setup calls.
It selects a register by writing two bytes, waits 2 ms, and transfers the content in a second bus transaction.
Its start holds reset low for 10 ms and high for 50 ms, writes `D1 01` twice to enter command mode, and waits 10 ms.
It then reads four bytes each from `D1 FC`, `D1 F8`, and `D2 04`, and it writes them to its log alone.
The log reads them as a check code, a width and a height in little-endian order, and a project number before a chip number.
The saved driver stays in command mode while it reads reports.
The board diagnostic counted 27 contacts and 27 releases in the input session.
It tries an exchange five times with 3 ms after each failed transfer, and it then resets the controller and reports a failure.
A report with another acknowledge byte leaves the driver's stored contact in place, and so does a failed exchange.
The controller codec states neither a contact nor a release for such a report, so a fault never lifts a finger.
The runtime cancels a contact after five unreadable reports in a row and then starts the controller again.
The Arduino bring-up sets the interrupt pin as an input and attaches no interrupt to it.
It reads the controller from the polled input callback of its interface library, and a read that fails counts as a release there.
The runtime reads on a period too, and the interrupt line stays unused until a device session shows what it does.
The 2 ms and 3 ms waits last no time at the framework's default tick, as the panel sequences describe.

The [saved generic layer](upstream/esp_lcd_touch/esp_lcd_touch.c) mirrors a position by subtracting it from the configured side of 466.
That layer returns 466 for position 0, which lies off the panel, and it wraps around for a position past 466.
The Arduino bring-up subtracts from 465 instead, so the two publisher sources differ by one pixel.
The board crate subtracts from 465 and yields no point for a position past 465, which keeps every point on the panel.
A device session has to confirm both mirrored axes and the resolution that the controller states.

## Playback codec

The saved device definition runs the ES8389 as a follower of the stream clocks with the master clock of the chip.
It states the bus address as `0x20`, and the bus control of the codec device component shifts that value right by one bit to `0x10`.
The saved peripheral definition sets the stream to 16 kHz, 16-bit stereo samples, and a master clock at 256 times the sample rate.
The publisher's driver reads no identity, so a silent bus shows as a failed write and nothing else.
Its open sequence turns the amplifier off, makes 78 register writes and three register updates, and holds no wait.
That sequence writes 256 across the two registers `0x0C` and `0x0D`, the same number as that clock factor.
It writes 191 to both output level registers, `0x46` and `0x47`.
The driver's level range gives each step of that value 0.5 dB, which places 191 at 0 dB and 255 at 32 dB.
The firmware keeps that level and changes loudness in the samples.
The device layer of the component sets the format and then enables the output path each time an app opens the device.
The format sequence updates the sample width and the frame format, and it turns the analog supply on again.
The start sequence turns that supply on once more, then the amplifier, and it ends the silence of the output last.
The stop sequence silences the output, turns the amplifier off, and then stops the path.
The driver states that the codec may drop its analog supply while the stream clocks stand still.
The firmware opens the codec at the first sound of a run, so a device that keeps the sound off leaves the chip in its reset state.
The stream clocks have to run ahead of the open sequence and through every later step, so the stream adapter starts them with the board.
A tone takes a peak of 2,000, 5,000, or 12,000 of the full scale of 32,767 for the soft, the medium, and the loud value.
Every tone has a pitch of 2 kHz, and it rises and falls over 1 ms.
The stream adapter has to sound a taken sample within 100 ms, and the audio task holds the output path for that lag after the last sample.
A device session has to confirm each sequence, the level, and the order of the amplifier switch on the delivered unit.
It has to confirm each loudness, the pitch, the lag, and that the amplifier switch makes no sound of its own.

## Speaker stream

The saved peripheral definition gives the stream port 1, the default clock source, and both slots of a stereo frame.
It names the standard mode and no slot format.
The [saved format header](upstream/esp-idf/components/esp_driver_i2s/include/driver/i2s_std.h) of the framework gives the Philips format for this chip a left alignment.
The vendored hardware layer leaves that flag off in its Philips format, so the firmware sets it.
The [saved chip layer](upstream/esp-idf/components/hal/esp32p4/include/hal/i2s_ll.h) of framework release `v5.5.6` resolves the default source to the 160 MHz clock for a build whose lowest accepted chip revision is 3.0 or later.
For a lower one, it resolves the default to the 40 MHz crystal and stops the program on the 160 MHz clock.
The vendored hardware layer has no default source, so the firmware names the 160 MHz clock, and a constant assertion requires a lowest accepted revision of 3.0.
The firmware builds a pair of channels on that port, and the [pair decision record](../../../../docs/adr/lead-the-stream-clocks-with-the-input-channel-of-a-pair.md) states why.
The [saved stream driver](upstream/esp-idf/components/esp_driver_i2s/i2s_common.c) marks two channels that it creates together as a pair.
It turns the channel that it sets up second into a follower of the first one, and the vendored hardware layer sets up the input channel first.
The [saved standard mode](upstream/esp-idf/components/esp_driver_i2s/i2s_std.c) binds the master clock to the leader of a pair, so the input channel leads all three clocks.
The firmware starts the input channel and then the output channel, so the leader runs before its follower.
The standard mode warns when a following output channel gets fewer than six master clock cycles in a bit clock, and the format of the board gives eight.
The driver passes each filled input buffer to a queue, and it drops the oldest buffer of a full queue, so an unread input never stops the stream.
The driver plays a ring of buffers in turn, and it clears each buffer after its turn when the app asks for that, as the firmware does.
A write takes the buffers that already played from a queue that holds one fewer than the ring.
It keeps its place in a partly filled buffer, and it leaves that buffer for the oldest one in the queue once the queue is one short of full.
A buffer enters the queue at the end of each turn, so the queue reaches that count one buffer time before the partly filled buffer plays again.
No sound lands in a buffer that already played for that reason, and a ring of two buffers would lose that margin.
A write without a wait returns the bytes that fit, and the vendored hardware layer reports a timeout when none fit.
The ring holds eight buffers of 160 frames, which play in 80 ms, inside the lag of 100 ms.
The checkout of framework release `v6.1` states the same clock rule, write rule, follower rule, leader rule, and drop rule, and the catalog saves no file of that release.
The diagnostic ran the audio clocks for one second and played two soft ticks with both microphone channels active.
Both channels recorded higher peaks during playback than during the quiet interval.
The measurements leave the clock rates, frame format at the codec, and playback delay open.

## Input codec

The saved device definition runs the ES7210 as a follower of the stream clocks with the master clock of the chip.
It states the bus address as `0x80`, which the bus control shifts to `0x40`, and a bus rate of 400 kHz.
Its comment wires the two microphones to the first two inputs and says that only the first data output of the codec reaches the chip.
Its labels `FL` and `FR` select those two inputs, because the component's parser turns each label into the input at its place.
The publisher's driver reads no identity, so a silent bus shows as a failed write and nothing else.
Its open sequence makes 33 steps without a wait, and it gives each input the gain of 30 dB, which its table places at register value 10.
It turns the time division frame on with register `0x12`, and the saved peripheral definition runs a standard stereo stream.
It ends with a read of the clock gate register `0x01`, and the start sequence writes that value back first.
The format sequence sets the sample width of 16 bits and the standard frame format.
The driver computes clock dividers only as the clock leader, so the follower takes none.
The start sequence powers the input path, selects both microphones again, and ends the silence of every input last.
The stop sequence silences every input first and powers the input path down.
The device layer of the component applies its stored input gain after an open, and that gain starts at 0 dB until an app sets one.
The firmware keeps the 30 dB of the open sequence instead, so a device session has to judge whether that gain clips a voice at the desk.
A device session has to confirm each sequence, the gain, and which slots of the stream carry the two microphones.

## Knob

The saved peripheral definition describes two independent direction switches with internal pull-ups.
Turning clockwise pulls GPIO20 low, and turning counterclockwise pulls GPIO21 low, with one pulse per detent.
The product documentation states that the knob isn't a quadrature encoder and that it detects rotation alone.
The [saved knob service](upstream/knob/examples/factory/components/app_services/knob_service.c) records the publisher's measurements.
A detent holds its switch closed for 5 ms or more, and detents are at least 12 ms apart.
Contact bounce and the brief closure of the opposite switch at release last well under 1 ms.
The publisher accepts a level after it holds for 2 ms and counts a detent once, when its switch first holds low.
No source states the number of detents per revolution.

## Vibration motor

The [saved vibration service](upstream/knob/examples/factory/components/app_services/haptic_service.c) drives `IN1` high with `IN2` low to spin the motor.
Both lines low let the motor coast, and both lines high brake it through the low sides of the driver.
For each detent, the publisher spins the motor for 22, 35, or 50 ms and then brakes it for 12, 15, or 18 ms.
The motor needs about 30 ms to spin up, and the [saved limits](upstream/knob/examples/factory/components/app_services/include/haptic_service.h) cap one pulse at 500 ms.
The same service reports that a spinning motor disturbs the board enough to make both system timer counters jump back by seconds.
The operating system tick then waits for a time that's seconds away, and the interrupt watchdog resets the chip after 800 ms.
The publisher runs a 500 µs timer while the motor spins and for 200 ms afterward, and that timer restores any counter that moved backward.
The Rust guard in `firmware/src/ffi/guard.rs` must start before the firmware can spin the motor.
Framework release 6 names the count of counters in its hardware layer, and release 5.5 names it in the chip capabilities.
The firmware must apply an equivalent guard, and time-based decisions must tolerate a timestamp that moves backward.
The end of a timer or a focus phase plays three pulses that each spin for 200 ms, brake for 30 ms, and rest for 170 ms.
The publisher gives no signal for an end, so that pattern is a project choice within the cap of one pulse.

## Coprocessor link

The product documentation names the coprocessor as an ESP32-D0WD-V3 with 2 MB of flash.
It provides 2.4 GHz Wi-Fi in the b, g, and n modes, Classic Bluetooth, and Bluetooth Low Energy (BLE) 4.2.
The saved transport configuration selects the `esp-extconn` component with both radios over the Secure Digital Input Output (SDIO) bus on slot 1.
It sets `CONFIG_ESP_HOST_WIFI_ENABLED=y` and `CONFIG_ESP_WIFI_CONTROLLER_TARGET="esp32"`.
The [saved boot sequence](upstream/knob/examples/factory/components/esp-extconn/src/ext_boot.c) drives the boot strap low and toggles the enable line in 30 ms steps.
It claims regulator channel 4 as the bus supply, starts the 4-bit bus at high speed, writes the radio firmware into coprocessor memory, and starts that firmware.
The download repeats at every boot.
After one reset of a coprocessor that ran the radio firmware, the first block of the download stalled in about a third of the starts of the device record.
The earlier C driver reset the coprocessor twice with a pause of 1 s in download mode between the resets.
The device record for that driver showed one stall in 20 starts.
The Rust driver follows the same sequence.
The adapter waits one millisecond before each radio download packet and each retry of an empty read.
The earlier adapter yielded to the scheduler, which could resume the caller at once.
The host tests advanced their own clock by the requested time, so they missed the short wait.
The vendored source matches the publisher's files and supplies headers to the build.
The record leaves the cause of the stall open, because neither the start order, a slower bus, a longer reset, nor a powered link changed its share.
The saved wireless build record states that the publisher's archive enables scanning over BLE and audio streaming over Classic Bluetooth.
The saved device definition labels the coprocessor as an ESP32-C6, which contradicts the transport configuration and the documentation.

## Storage and power

The card slot uses slot 0 with a 4-bit bus at high speed.
Regulator channel 4 supplies the card signals and the coprocessor link together.
The saved device definition leaves the channel unclaimed for the card and requires the app to claim it first, for example by starting the wireless link.
The saved board helper claims channel 4 itself when the card runs without the wireless link.
The firmware lets the card slot and the coprocessor link hold one shared claim of the channel, and each side stops its own slot of the bus host.

## Console and flashing

The product documentation states that one plug orientation connects a CH343P bridge to the console pins.
The other orientation connects the high-speed USB 2.0 port of the ESP32-P4.
Flipping the plug powers the board up again, so the console and the USB device port never work at the same time.
The [saved flashing instructions](upstream/knob/firmware/README.md) write the factory image at `0x0` in `DIO` mode at 80 MHz for 32 MB of flash, with a 921600 baud link.

## Physical acceptance

Published pin assignments, register values, signal polarity, and control sequences are software requirements before device delivery.
Missing host tests for startup, cancellation, or power sequencing remain software verification work.
Model those interfaces and exercise the production control paths before the device arrives.
After device connection, limit agent work to operations and observations available through the connected interfaces.
Keep a physical claim open until the acceptance record supplies the measurement.
