# Verification and acceptance

## Fast gate

Run `mise x -- just check` for formatting, strict Clippy, host tests, the documentation gate, and the coverage table comparison.
The formatting check covers the root workspace and the firmware workspace.
The command compares driver traces and checks the Rust transports, pin assignments, and peripheral registry.
It also checks simulator arguments, the flash recipe, and workflow syntax.
The fast gate has to pass on a fresh checkout, as the hosted check workflow runs it.
That workflow also runs the dependency gate and the receipt gate on each pull request, and it builds no firmware.
The gate runs the tests before its trace comparison retrieves the unsaved sources, so the test of a missing compiler retrieves them first.
That test once met the missing `curl` on a fresh checkout, and no check had run the gate outside a checkout with retrieved sources.
The document gate requires `AGENTS.md`, which the global ignore file of the development host ignores in every repository.
The project ignore file takes the root file back, so the repository tracks it and a fresh checkout holds it.
Before that, a fresh worktree failed the document gate with `AGENTS.md: No such file or directory`.
Run `mise x -- just fresh-check [revision]` to run the fast gate in a new detached worktree of a revision, `HEAD` by default.
The worktree holds the tracked files of the revision and no ignored file of this checkout, as the checkout of a hosted workflow does.
A pass removes the worktree, and a failure leaves it in the temporary directory with its path in the error.
The command builds every crate again, so run it before a release and after a change to a file that the gate reads outside the tracked tree.
At `0956031` the command failed on the missing `AGENTS.md`, and at `95d808c` it passed and removed its worktree.
Run `mise x -- just dependencies` to check the lockfile, the license and source policy, and secrets.
The dependency task clones an isolated RustSec snapshot and prints its commit.
Vulnerabilities, unsound dependencies, and rejected licenses fail the check, and maintenance advisories stay visible as warnings.

## Driver traces

`verification/vendor-trace` holds one harness for the preserved panel driver and one for the preserved controller driver.
Two more harnesses run the playback codec driver and the input codec driver, whose files the catalog names by digest and never saves.
`mise x -- just traces` compiles each driver on the host, runs it, and writes what it did under `verification/vendor-trace/traces`.
`mise x -- just traces check` compares the committed traces with a new run, and the fast gate runs that comparison.
A trace holds pin levels, waits in milliseconds, commands, and bus transfers in the order of the driver's calls.
The harness compiles the framework's own bus channel, channel dispatch, check macros, command numbers, and interface headers from the preserved files.
The controller harness stops unless the driver's channel settings equal the ones of the saved device definition.
A recording panel stands in for the framework's pixel stream panel, so the panel trace shows what the driver adds and nothing about that panel.
The controller trace holds the bytes of each bus transfer as the framework frames them.
The stub headers supply types, and the recorder writes one line for each pin change, wait, and transfer.
A script answers each read and makes chosen transfers fail, and a run stops when a script entry stays unused.
One tick is one millisecond in the stubs, so a trace holds the wait that a driver asks for.
The command checks the inventory digests before it compiles, and it fails without a C compiler.
It retrieves each absent or altered unsaved file into `target/unsaved-sources`, and it hashes every file of that directory on each run.
It fails while a recorded file is absent, a file differs from its digest, or the directory holds a file without a record.
A first run in a checkout needs the network, and `mise x -- just sources` retrieves the same files ahead of it.
It turns three warnings into errors: an implicit declaration, a pointer of another type, and an integer in a pointer's place.
A stub that no longer fits a driver then stops the run.
It runs each harness with the address and undefined behavior sanitizers.
On Linux the address sanitizer also reports leaks, which it can't do on the development host.
Each harness keeps the objects that it creates reachable until it ends, as the device keeps its panel.
The panel harness keeps both panels in a static table, because the release of the display link panel in the publisher's driver frees the stream twice.
It rejects a trace that lacks a section, holds a section out of place, or differs from the committed one.
The codec tests write each step in the format of the trace and compare both line by line.
A trace shows what the publisher's source does on a host compiler, and it shows nothing about the delivered chips.
The driver writes the controller's identity answers to its log alone, so the identity reading follows the source without a trace.
Each codec harness stands in for the component's bus control.
The playback codec harness also stands in for the pin interface of the component and its count of the codecs on one control.
The component's own bus control needs the newer bus driver of the framework, which the firmware gate forbids.
The harness frames a transfer as that control does, with the upper seven bits of the definition's address.
It calls the driver in the order of the component's device layer: create, format, start, and stop.
It runs that life over registers that all read as zeros and again over registers that all read as ones.
The two runs state the mask and the value of each register update, where one run would leave the mask open.
The harness scripts the count of reads in each part, so a driver that reads once more or once less stops the run.
The input codec harness gives the driver the labels of the saved device definition, and the component's own parser turns them into the selected inputs.
It gives both processing modules of the driver no operation, because no step of the life runs them.
Its open sequence ends with a read whose value the start sequence writes back, and the two runs show the written value follow the read one.

## Transport tests

The Rust tests replace 45 host cases for the former C components.
The board tests cover serial sessions, report delivery, partial writes, card mounts, slot release, and radio startup failures.
The runtime tests use the composite USB device to check both bus speeds and the shared report descriptor.
The serial queue test missed a packet that the USB driver had already received.
A program that opened the line again could read the previous program's command.
The [driver](https://docs.rs/embassy-usb-synopsys-otg/0.5.0/src/embassy_usb_synopsys_otg/lib.rs.html) arms one packet at a time for a read of the negotiated packet size.
The control handler discards a pending packet before it acknowledges an opening of the line.
A change to the other control signal leaves unread data intact.
Tests reopen the line after a close, a suspend, a configuration change, a bus reset, and a loss of power.
Another test leaves one chunk too little room in the queue and checks that the packet arrives intact after space becomes available.
The firmware gate checks the location and instructions of the timer interrupt.
Device tests still have to measure the bus, the clock, and the motor.

### Earlier component cases

The following observations describe the test programs before the Rust migration.
At that point, `verification/component-cases` held a case program for each C component of the firmware that a host could run.
The fast gate compiles each program with its stubs and the source of its component, runs it under the address and undefined behavior sanitizers, and counts its passed cases.
A program without cases, with a case twice, or with any other line fails the gate.
The program of the USB component includes the source of the component, so its cases reach the queue, the counters, and one round of the device task.
A scripted bus runs the callbacks of TinyUSB inside that round, as the device task runs them.
The cases show what the source does under the scripted bus, and they show nothing about TinyUSB or the bus of the device.
The serial cases reject bytes of an earlier program that reach the reader and a chunk of an earlier program that reaches the bus.
They also reject a write that the bus takes in part.
A one-shot hook inside a queue send lets a departure happen between the check of a write and its send, as the device task can.
Four temporary changes failed them, starting with a departure that keeps the incoming chunks and a bus without the check of the count.
The others were a write without the check of its room and a write for any program.
The program of the card component includes its source and scripts the supply, the slot, and the file system of the framework.
Its cases cover the mount with the board wiring on slot 0 at high speed without formatting, a card without a file system, and a slot without an answer.
They also cover a card that stays, a card that stopped answering, a refused supply, and a volume without its information.
Six temporary changes failed them, starting with a kept card that stopped answering and a failure of the file system taken as no card.
The others were slot 1, a claim at every mount, a kept volume without its information, and a mount that formats.
The cases show nothing about the card host of the device or how long a card takes to answer.
A bus down without its own departure failed no case, because the line state check of the same round already counts it, so that call left the component.
The timer guard has no case program, because its repair reads and writes the counters of the chip.
The program of the vendored coprocessor component includes its link adapter and scripts the card transfers and the allocator.
The allocator hands out exactly the requested bytes and counts the live buffers, and each transfer reads or writes every byte of its buffer.
Its cases cover a start that the card answers, each failed transfer of the slave link start, and each failed allocation of that start.
The unchanged component failed them, with a write past a buffer of 4 bytes in the register window and a buffer that a failed step kept.
The allocator of the chip rounds a request of 4 bytes up, and the build leaves heap poisoning off, so the write past the buffer met no check on the chip.
The registry release 0.4.0 of the second radio variant carries the same code and stays unrepaired, because the build fetches it unchanged.
The cases show nothing about the coprocessor or the card host of the device.

## Runtime bench

The tests of `crates/device-runtime` run the production `run` on a board of fakes.
The board and its bench live in `crates/preview`, so the simulator runs on the same fakes.
A rig holds a clock in microseconds, a model of the capacitive controller, a model of the panel, and the stored settings record.
The bench polls the one future of `run` until no task asks for another poll, and it fails when the tasks never go quiet.
The bench advances the clock in steps of one knob sample period and plays the knob, the keys, the finger, and the host.
It takes the settle samples of the board after each knob or key level change, as an adapter has to.
One case moves the clock back by seconds and still expects each detent at the host.
A fake takes its input from a queue and registers no waker, so the bench polls after each change that it makes.
The fake panel can block the thread for a time with a detent inside, as a slow display link does.
The fake panel can also refuse a frame or a command, and the fake store counts its records and can refuse a write.
The fake codec keeps a register file, notes each transfer, and can fall silent or refuse each transfer after a count.
The fake speaker holds as many samples as the stream lag of the board crate plays, and it plays one of them at each tick of the sample rate.
It counts a sample as lost that leaves while the amplifier is off, the output is silent, or the last start ran without stream clocks.
The fake stream starts its clocks with the board, as each adapter has to, and one case stops them to show what a start without clocks loses.
The controller model writes the reports of the publisher trace, and a test holds it to them.
Each case compares what the host, the panel, and the motor took with the whole expected sequence.
One case refuses the report in flight of the radio link four times, each time with a down and an up, as the radio adapter does under a lasting congestion.
Each return of that link starts with the first release alone, and the USB link takes the reports once it comes up.
That case failed at its first return under a planted send step that marked no report in flight.
A frame comparison uses the interface crate with the icon that the case names.
The fakes model no electrical timing, so a case shows the order and the timing that the runtime asks for and nothing about the chips.

## Random sequences

`crates/device-core/tests/sequences.rs` drives 64 seeds of random input sequences through the app under the built-in profile and under a profile that binds each action kind.
Each sequence holds 400 inputs that expand to the samples of the knob, the contacts, and the keys.
Links come and go, the link answers at random, host events arrive, and a disturbed clock steps back.
Each transition has to keep the report contract: no report without a link and no second report before the answer of the first.
A new link sends releases alone until its releases of every identifier end, and a selection can repeat a release in that span.
No transition may tell a host about a dial that it doesn't show.
After the inputs lift, the link answers, and 30 s pass, the last report of each identifier has to release, and no temporary layer may show.
The test failed under four planted defects: a consumer press without its release and a close that kept the dial.
The other two were a report while another waited and a temporary layer that never gave way.
A run of 6,000 seeds with 800 inputs each passed in a release build.
The fuzz target `app_events` checks the same contracts with inputs that its bytes describe.
It found the dropped release within 20,000 runs and passed 100,000 runs without it.

`crates/device-runtime/tests/suite/random.rs` drives four seeds of 120 random inputs through the production tasks on the bench.
It runs them under the built-in profile and under a profile with holds, a temporary layer, and the dial of Home Assistant.
The inputs cover detents, keys, resting and moving contacts, the cable link, the radio hosts, the network, the broker, and the status of Home Assistant.
They also cover console lines, host messages, an update that the host leaves after its first chunk, and steps of a disturbed clock.
Each seed runs twice, and the two runs have to give equal logs of outputs.
After the inputs lift with the cable link up and 6 s pass, the last report of each identifier on the cable link has to release.
The test failed under the planted consumer press without its release, and a run of 150 seeds passed in a release build.
A first version left a report unanswered across a drop of its link, and the report task waited for that answer for the rest of the run.
The port contract asks the adapter to fail such a report as a lost link, so the test answers a report in flight that way before it drops the link.
After the repairs of the third review, both tests ran again in release builds at commit 6d0f7c0.
The core test passed 6,000 seeds of 400 inputs and 6,000 seeds of 800 inputs, and the bench test passed 150 seeds.
A check of the pixels past the round edge stayed green under a copy and a blend that ignored the edge.
No run reached the minute that moves the frame, and no screen draws past the edge, so the tests of the interface crate keep that rule.

## Peripheral registry

`verification/peripherals.toml` names each peripheral of the board with its port, its fake, and its end-to-end cases.
A record also names the wires and the bus device of the board crate that belong to the peripheral.
`mise x -- just peripherals` runs the gate alone, and the fast gate runs it too.
The gate rejects a record that names a port, a fake, a case, a wire, or a bus device that doesn't exist.
It rejects a fake without the named port.
It also rejects a port, a type that fills a port, a case, a wire, or a bus device without a record.
A record can defer its peripheral or one of its three later facets to work that the registry lists with a reason.
The gate rejects a deferral that no record uses, so a finished piece of work has to leave the list.
A record can leave wires to the firmware adapters with a reason under `portless`, as the shared bus does.
A simulator facet names the script commands, the log outputs, and the options of its peripheral.
The gate rejects a name that the simulator lacks, and a command or an output that no record names.
The host serial, the profile store, and the clock name the `--serial` option, whose socket takes a host program.
They deferred that facet to a host tool issue after the socket arrived, because only prose could name a socket then.
The host serial also names the commands `host`, `dial`, and `gauges` and the outputs `dial` and `gauges`, through which a script plays a program on the host.
A settings facet names the settings of the core that change its peripheral.
The gate rejects a setting that the core lacks, and a setting that no record names.
A firmware facet names the firmware adapter that fills the port of its record.
A placeholder can stand for that adapter with the deferral of the work that adds it.
The gate rejects a named type that fills no port of its record in its place, where a placeholder lives in the module `absent.rs` and an adapter outside it.
It rejects a placeholder without a deferral and a firmware type that fills a port without a record.
A finished adapter leaves its deferral unused, so the gate rejects the list until that deferral leaves.

## Simulator fixtures

`verification/fixtures` holds event scripts, each with the log that its replay gave.
A test replays every script of the directory and compares the whole log, so no script can lack its log.
A log names each frame by its digest, so a changed frame fails the test of its script.
Whoever changes a frame exports it with `mise x -- just sim --replay SCRIPT --png IMAGE --log LOG`.
The log stays only after a person has viewed the image.
One script ends on each layer of the built-in profile and sends the reports of that layer.
The scripts reach their layers through the ring menu, by the boot key and knob steps or by a tap on a ring entry.
`ring-menu` ends with the menu open and the third layer highlighted.
`volume-layer` turns the volume and mutes with a tap, and `media-layer` skips a track after a finger path and a tap on its ring entry.
`scroll-layer` takes three quick steps, so its log shows one line and then four lines for each step.
`zoom-layer`, `history-layer`, `brightness-layer`, `jog-layer`, and `switch-layer` send their chords and usages in both directions.
`brightness-layer` and `jog-layer` also turn one step under a resting finger.
`switch-layer` holds Command under a resting finger through an opening step, a step back, and the lift.
Its log shows Command alone, both strokes under Command, and one release at the lift.
`system-list` ends on the system list with the tools row highlighted.
`brightness-values` previews and keeps a brightness, so its log shows the command of the preview and the stored record.
`vibration-values` highlights the strong vibration, so its log shows the longer pulse of that strength.
Its way passes the settings list, whose frame shows the row `Sound` under the highlighted row `Vibration`.
`rotation` keeps a quarter turn, so its last frame shows the turned display list.
The four settings scripts pass the key row on their way to their rows.
`brightness-values` and `rotation` open the display row and then the display list.
`edit-keys` opens the page `Edit` of the built-in profile and taps its copy key.
Its log shows that chord, and its last frame shows the key highlighted.
`function-keys` changes to the page `Function` by a tap on the key `More`, highlights the key F16 with the knob, and sends it with the `BOOT` key.
`space-keys` changes to the page `Spaces` and taps its key `Right`, so its log shows Control with the Right arrow key.
`timer-end` sets the timer to one minute, starts it, and returns to the volume layer.
Its last frame shows the end over that layer, and its log shows the three pulses of the signal.
The log shows the row of the three tones between the two switches of the amplifier, because the sound setting is off.
`panel-sleep` waits two minutes, so its log shows the dim brightness and the pixels off.
Its step then wakes the panel, and its log shows the full brightness, the pixels on, and no report.
`host-dial` lets a program show a dial in place of the volume layer, turns the dial twice, and taps it.
Its log shows each message of the dial that the program heard.
`host-gauges` opens the sheet `Gauges` through the tool list, takes two gauges from a program, and lets the program leave, so its last frame shows `Host left` over both gauges.
The fixture test passed in a Linux container with the pinned toolchain, so each of the sixteen scripts gave the log of the development host there.
Seven scripts took new logs after that run, and `timer-end`, `panel-sleep`, `host-dial`, and `host-gauges` came after it, so eleven logs haven't run in the container.
The container ran on the processor architecture of the development host.
The simulator argument check runs `just sim` with paths that hold spaces and compares the written files with a replay in its own process.
It fails when the recipe splits an argument, when the program accepts an unknown option, and when a faulty script writes a file.
The window ran for five updates on the development host without a fault, and nobody has viewed it.
No host test opens the window.

## Firmware gate

Run `mise x -- just firmware` to build the bring-up image and the image of the `knob` program for every variant.
The gate checks both images and the two linked programs.
The command checks each merged image for the flash size, the chip, the lowest accepted revision, and the framework release.
It also requires the bootloader to end before the partition table.
It checks the configuration of the radio, both Bluetooth input transports, and the main stack of the bring-up program.
It compares the compiler inputs with the registered framework components and the linked file symbols with the approved sources.
Both programs must link the low-level transport functions and carry the expected radio image by SHA-256.
The symbol check finds a missing display copier function but can't detect a driver that ignores a failed call.
The host test compiles the panel driver and the display probe with substitutes for the framework calls.
It injects failures during setup, frame buffer lookup, and cleanup.
The first test checked the order of calls and the log but missed a probe that returned success after cleanup failed.
The probe now reports the frame buffer address after the driver releases the bus.
The test checks the return value and the console output, including a second request in the same boot.
If the framework refuses to delete a panel, the driver keeps the semaphore and bus alive because the panel can still use them.
The driver reports the need to restart and keeps the resources until a reset.
The fault tests run on the host and leave the physical response to a failed deletion unverified.
The gate rejects retired transport symbols, the local Bluetooth controller, and the second generation of the I2C driver.
The `knob` program must place the motor guard in internal instruction memory and make no external calls from its handler.
The image check reads the app of each merged image through the update check of the core.
The update check also requires 1 to 16 segments, a set highest revision of 300 or more, the descriptor magic, and texts of printable ASCII.
The firmware gate passed with that check over the bring-up and `knob` images of the three variants on 2026-11-20.
The gate also writes the app image of the `knob` program that an update sends, and the update check of the core reads it.
That image has to match the bytes of the app in the merged image and fit the smallest app slot of the partition table.
A merged image starts with the padding before the bootloader and fills 32 MB, so the update check refuses it at its first bytes.
Before that image, the gate wrote merged images alone, so no command gave the file that `knobctl update` takes.
The violated contract was the update over the host link, which takes an app image of the program that the gate builds.
The client tests and the bench send synthetic app images, and no gate read a built image as an update, so no check noticed the absent file.
Three image tests failed on their assertions with a stub of the check before the check existed.
The gate also requires the `knob` program to link `esp_lcd_panel_init`, the init that starts the pixel stream of the display link.
An independent review of the firmware found that the stream step created the pixel panel and never started it, so a device would have shown no frame.
The violated contract was the start of the pixel stream that the panel port names, which the publisher driver runs after its commands.
The trace gate compares the commands of the portable crate alone, and the emulated chip never reaches the display link, so no check read the stream step.
The program check failed on the program before the start existed.
The gate also requires the app rollback setting of the bootloader in the generated configuration.
A build without that setting failed the gate with `generated sdkconfig lacks CONFIG_BOOTLOADER_APP_ROLLBACK_ENABLE=y`.
Run `mise x -- just firmware-clippy` for strict Clippy on the firmware of every variant.
A cross-compile and a link don't verify electrical behavior or radio connectivity.
The [toolchain record](../../../../docs/verification/toolchain-spike.md) states what the spike observed.

## Flash recipe

`mise x -- just flash <port>` checks the header and the size of the image of the `knob` program as the firmware gate does, and then starts the flasher.
The task runner refuses an empty port, a port that reads as an option, a variant in the place of the port, and a variant without a device image.
The fast gate hands the recipe an empty port and requires the refusal of an empty port, so a recipe that drops the empty argument fails the gate.
An unquoted recipe failed that check, because it handed the default variant over as the port.
The flasher arguments follow the help of the pinned espflash 4.7.0, which names the address before the file.
The flasher writes all 32 MB at `0x0` and replaces the stored settings, as the saved flashing instructions of the publisher do.
No device has taken an image from the recipe.

## Emulator probe

Run `mise x -- just firmware-probe` to execute the probe program on an emulated ESP32-P4.
The command fails unless the transcript shows a chip of revision 3.0 or newer and the finish statement.
It also fails unless the 100 ms timer fires within 100 ms of its deadline.
The probe measures eight one-millisecond waits through the radio adapter and reports the shortest wait in microseconds.
A missing reading, a second reading, or a wait under 1,000 microseconds fails the run.
The previous adapter returned after 22 microseconds in the emulator, where a scheduler yield can return at once.
The emulator has no radio to receive a packet, so startup rates come from the [device record](../../../../docs/acceptance/device-measurements.toml).
It also requires the framework's report map parser to find the keyboard input and output, consumer control, and pointer reports of the shared report descriptor.
It requires the display link to take the board's reference clock source, because the framework stops the program on a source that the chip revision lacks.
It requires an outcome of the start of the coprocessor and records it on its result line, and a start that stops the program fails the run.
The emulated chip has no coprocessor, so each start reaches `ESP_ERR_TIMEOUT` after about 26 seconds.
The [toolchain record](../../../../docs/verification/toolchain-spike.md#coprocessor-start-without-a-coprocessor) describes the first measurement.
The probe starts the coprocessor twice, and a retry after a failed start has to meet the outcome of the first.
That rule refused the publisher's component, whose failed start kept regulator channel 4, so its retry failed at once with `ESP_FAIL`.
The Rust worker releases its slot and transfer buffers on failure.
The caller waits for the failed worker to exit before a new attempt.
The host tests cover failures after the bus opens because the emulated chip never reaches the transfer stage.
The probe checks the card slot between the two starts and once more after the second, and each check has to report its answer.
A check after a failed second start has to meet the answer of the check before it.
The card check between the starts kept channel 4 for the card, so the second start failed at its claim with `ESP_ERR_INVALID_ARG` and the run failed.
Sharing the supply let the second start reach `ESP_ERR_TIMEOUT` again, and both checks answered `silent`.
A crash, a bootloader error, a task watchdog report, or a radio allocation failure fails the run.
The probe rejects a pin conflict even when both card checks give the same answer.
Framework 6.1 reserves the fourth data pin while it drives the pin high during card setup.
The slot driver disables the output on close but can leave the reservation in place.
The adapter releases the reservation for GPIO42 under the host lock after the card slot closes.
It leaves the radio slot and its pins alone.

The probe binds a datagram socket and a stream socket to the loopback address before it starts the Wi-Fi driver.
It requires one successful socket check followed by one successful driver start.
Between the two messages the driver must log `wifi:config NVS flash: disabled` once.
The probe rejects a missing, repeated, misplaced, or conflicting storage report.
The earlier probe stopped at the radio bus without trying the sockets or the Wi-Fi driver.
It missed a zero task stack size and two workers that used sockets before the network stack had a mailbox.
The time worker now starts the network stack before its first request, and the broker checks the stack before each connection attempt.
The network library serializes initialization and keeps the stack after the first success.
The Wi-Fi driver takes the station and access point addresses from the radio.
The probe rejects attempts to read either address from the host chip.

On the board, run `wifi scan` and `bt scan` in both orders on separate boots of each diagnostic build.
Compare the checksums of the full settings partition and both boot records with the backup after each order.
Check that `bt scan` reports at most 32 distinct peers, counts overflow, and leaves the console responsive without a watchdog report.

The [display clock initialization](https://github.com/espressif/esp-idf/blob/v5.5.6/components/esp_lcd/dsi/esp_lcd_mipi_dsi_bus.c) waits for clock lock in steps of 1 ms.
At 100 Hz, [the conversion to ticks](https://github.com/espressif/esp-idf/blob/v5.5.6/components/freertos/FreeRTOS-Kernel/include/freertos/projdefs.h) rounded each wait down to zero.
The missing clock kept the second core busy and triggered the watchdog while the other core kept reporting progress.
The emulator uses 1,000 Hz so the idle task can run during each wait.
A failed verdict also names how the emulator ended, by its status or by a stop of the probe, and the last five lines of its error stream.
A stand-in emulator that named the machine and then reported a missing chip image failed the probe with that ending.
Its fault read `probe never started; the emulator ended with exit status: 1`, followed by the line about the missing image.
The test of the ending failed on its assertions with a stub before the ending existed.
The emulated chip models no radio, USB port, display link, or external RAM.
The probe covers startup, timers, and code that runs before a peripheral has to answer.
Read the framework source for every driver default on a new peripheral path, because a rejected value can stop the program before any hardware answers.
The command then runs the `knob` program on the emulated chip.
Each start must report the size of the future of `run` and the size of the shared `System` once.
Their sum must fit the board limit of 8,192 bytes.
The compiler checks the same sum for each firmware target.
An earlier probe accepted 4,097 bytes under a test limit of 4,096 because it counted the future alone.
Its test had no case with an excess in the sum or a missing measurement after a restart.
It fails unless the start line states that both channels of the stream started, because the stream driver checks its format and its wires at that start.
It fails unless three status statements show a read count of the sampler that grows from each one to the following one.
Each status statement also gives the fewest free bytes of the main stack, and the probe reports the last one.
It also fails unless the wait count of the tasks grows from the first statement to the third one.
The read count shows that the timer callback runs, and the wait count shows that the thread polls the tasks.
The emulator carries the serial port of the `knob` program over its standard streams and sends six console lines.
The last three require an answer to a 224-byte `info` line, a refusal at 225 bytes, and an answer to `broker status` in order.
The earlier tests gave bytes to the parser without passing through the hardware buffer.
A single write of 160 bytes at 115200 baud lost input on both programs.
The link checks require the driver, its buffered read, and the wait for output to finish.
The [device measurements](../../../../docs/acceptance/device-measurements.toml) cover the actual serial port and check the boot messages after setup.
It also requires the outcome of the first start of the radio and a statement after it whose wait count grew.
The radio worker waits for the slot to respond before it allocates the transfer buffers.
An earlier allocation exhausted memory before the slot could answer.
The previous check accepted a repeated failure even when the program never reached the bus.
It types a join after the first status statement, `wifi status` after the kept reply, and `wifi forget` after the status reply.
It fails unless the transcript holds the kept reply with the lengths of the typed credentials, a status reply, and the forgotten reply.
It also fails when a line of the transcript shows the typed passphrase.
It requires the statement `knob image` with a slot state and an outcome of the confirmation after the status statements.
The test of the confirmation rule and two probe tests failed on their assertions with stubs before the rule and the check of the statement existed.
The emulated flash holds a factory app and no update slot, so the statement read `state=factory confirmed=no` there.
Stubs of the plan, the settle rule, and the checks failed their tests on an assertion before the run took them.
The emulated pins hold one level, so the run shows no sample of a turning knob and no key press.
The emulated chip gave 3,096 bytes for the future with the serial adapter and the host volume.
It gave about two thousand reads a second, about a hundred waits a second, and no lost sample.
The first program with profile slots loaded them in the frame that also holds the future of the tasks.
It stopped right after its start line with an instruction access fault, and the load in a frame of its own removed the fault.
The violated contract was the rule of the program that the main stack holds the future alone, beside the heap that holds the frame.
No host check runs the start of the program, and the size test covers the future alone, so the emulator probe was the first check to run it.
The storage partition opened on the emulated chip.
The emulator models no USB controller, so the stack failed to start there, and the program kept its tasks running with the link down.
Both channels of the stream started on the emulated chip, and the framework logged that the output channel follows.
That chip sends no buffer, and each write of a trial build found no room there.

## Assistant session

Run `mise x -- just assistant-session` to check the dial of Home Assistant with the production tasks, a real broker, and a real Home Assistant.
The command needs Docker, and its first run pulls both images by their digests.
It fails unless the knob connects to the broker before Home Assistant takes the broker.
It fails unless Home Assistant lists an event entity with the event types `clockwise`, `counterclockwise`, and `tap` after the broker integration starts.
The broker keeps no discovery payload, so a listed entity shows that the status `online` of Home Assistant asked the knob for the announcement again.
It fails unless Home Assistant turns on the automation of the session, which counts each clockwise event of the entity.
After three clockwise detents and one counterclockwise detent, the entity has to hold the counterclockwise event and the count has to read three.
It fails unless the entity turns `unavailable` after the relay ends its connection without a word.
That state comes from the retained `offline` that the connect of the knob asks the broker to publish.
The session passed its last two runs.
With the start of Home Assistant ignored in the broker task, the session failed because Home Assistant never showed the dial.
The first run failed at the broker step of the configuration flow, because the session sent no section `other_settings`.
That failure lay in the session alone, and the runtime and its payloads needed no change.
The relay stands for the client of the framework, so the session checks neither the client of the framework nor a radio.
No device has connected to a broker yet.

## Contracts

The source inventory tests reject each missing required field while the other fields hold.
They reject a preserved file without a digest, a malformed digest, a path outside the preserved directory, and a repeated path.
The preservation tests reject a missing file, a digest mismatch, and a file without a record.
The inventory tests reject an unsaved file without a digest, a record that names both places for its bytes, an unsaved path with traversal, and a repeated unsaved path.
The unsaved file tests reject an absent file, a digest mismatch, and a file without a record, and they plan a retrieval for each absent or altered file.
They check each place without the files of the other one, so a component file under the preserved directory stays a file without a record.
They reject an unsaved file in the asset inventory, whose unsaved files no command retrieves.
They reject a snapshot that names no Internet Archive capture.
The private copy manifest tests reject a record without a digest and each other missing required field while the other fields hold.
They reject a malformed digest, an address without `https`, a path outside its own directory below the archive root, and a root outside the home directory.
They reject two records with one directory or one address, a malformed snapshot, a manifest without records, and a source that the inventory also describes.
The decision record tests reject a missing date, a malformed date, a missing title, a missing or misplaced section, and an empty section.
The command tests reject an unknown command, a missing command, a surplus argument, and a probe run without an emulator.
The image tests reject a wrong size for the expected flash part, a wrong chip, a wrong revision, a wrong framework release, a missing partition table, and an overlapping bootloader.
They also reject an app with 0 or 17 segments, an app whose highest revision lies below 300, and a version with a control character.
The firmware gate tests reject an unmet setting, a forbidden symbol, and each missing required symbol, and they require a new manifest name after any component input changes.
The probe tests reject a crash, each missing statement, an old chip revision, a timer outside its window, a rejected report map, and each missing report.
They also fix the fuse image that marks the emulated chip as revision 3.1 with a calibrated converter.
The vendor tests reject an unlisted change, a listed file without a change, a missing file, and an extra file.

The knob tests reject a detent without a step, a detent with two steps, and a pulse shorter than the hold.
They reject an early step after a backward timestamp inside the spacing and a lost detent after one across a pause.
The board tests reject a settle sample count that leaves the spacing or a key hold unproven on a clock that steps back.
A knob adapter that paused before its samples covered the spacing lost the next detent to a backward timestamp.
No statement gave the adapters a stop rule, and each bench paused after 3 ms of open samples on a forward clock.
An end-to-end case that sets the bench clock back found the loss.
They reject a step inside the spacing and a step from a clock fault.
The side key tests reject a second press from a held key, a press from a bounce, and an early press from a clock fault.
The gesture tests reject a contact outside the round panel, a tap after the finger moved away, and a gesture from a consumed contact.
The pump tests reject a press without its release and a queue beyond its slots.
The app tests reject a second report in flight, a report without a link, and a stale report after a lost link.
They reject a second name for the layer of one transition and a stroke ahead of the releases of a new link.
The record tests reject every truncated prefix, each envelope fault, each invalid field while the other fields hold, and arbitrary bytes.
The built-in profile tests reject an invalid profile, a record that doesn't decode back, and a path gesture without a second route.

The asset tests reject digits with unequal advances, a character without an outline, and bytes that are no font.
They reject another view box, a file without a path, and unreadable path data.
They reject a committed table that differs from a new generation, faces with different characters, and an icon without the coverage of a size.
The canvas tests reject a pixel off the round panel from any drawing call.
The shape tests compare every pixel of each shape with a floating point reference, and they reject ink from a shape without a size.
The text tests reject digits of unequal width, a text beyond its width, and a text off the panel.
The layout tests reject a target shorter than 96 pixels, a target that leaves the panel, and two targets closer than 14 pixels.
The screen tests reject a pixel more than half lit outside every target.
The frame test rejects a frame that differs from its recorded digest.
A digest shows that a frame stayed the same, so whoever changes a frame views its exported image before recording the new digest.

The trace tests reject a line before the first section, a repeated section, an empty section, and a missing section.
They reject a section out of place, an absent trace, and a trace that differs at any line.
The command tests reject a trace check without a compiler.
The panel codec tests reject a reset, a start, a brightness, or a display command that differs from the trace.
They reject a start that changes more than the brightness, and a percentage past 100.
The controller codec tests reject a start or a report exchange that differs from the trace.
They compare 468 report rows with the driver, across positions, status bytes, contact counts, and acknowledge bytes.
They reject a release from a wrong acknowledge byte, and they hold the retry numbers to the trace.
The sound tests of the core reject a tone of another length, a tone that starts or ends off zero, and a sample past the peak.
They reject a wave more than 6 percent of the peak from a sine, a ramp of uneven steps, and a rest with sound.
They reject a tone that starts inside the wave of the tone before it.
They reject samples that change with the size of the chunks, and they run the longest tone at the highest pitch and the largest peak.
The settings tests hold the sound to its byte of the record, and they reject a record of an earlier format and a sound tag past its four values.
The app tests reject a tick of the speaker that follows the vibration setting and a tick ahead of the signal of one transition.
They reject a signal that the sound setting silences.
The playback codec tests reject a register, a value, a mask, or an amplifier switch that differs from the trace over either register state.
They reject an update whose value leaves its mask and an amplifier that turns on before the start sequence.
They reject a start that ends the silence of the output before the amplifier turns on and a stop that turns the amplifier off first.
The input codec tests reject a register, a value, a mask, or a kept value that differs from the trace over either register state.
They reject a keep outside the open sequence, a restore outside the start sequence, and a restore of another register than the kept one.
They reject a start that ends the silence of the inputs before its last two steps and a stop that silences them after its first two.
The board tests reject an input codec address or a bus rate that differs from the input trace.
The board tests reject two wires on one pin, two devices at one bus address, and a wire or level that differs from the hardware reference.
They reject a reset pin, a reset level, an interrupt edge, a bus address, or a bus rate that differs from the traces.
They reject a playback codec address, an amplifier pin, or an amplifier level that differs from the playback trace.
They reject a stream format or a stream wire that differs from the saved peripheral definition, and a louder value with a lower peak.
They reject a ring of the stream that plays longer than the stream lag and a frame that holds its sample on one channel or with the high byte first.
They reject a packing that passes the last whole frame of its bytes or counts another number of samples.
They reject a tick that outlasts the spacing of two detents and a signal tone that leaves the pulses of the motor signal.
They reject a mirrored point off the panel and a point from a position past the panel.
They hold the publisher's generic layer to one pixel past each mirrored point, which records the difference between both publisher sources.
They reject a knob detent without one step and a key press without one press at the board's sample periods.
The console tests reject a line that exceeds the buffer, a line that isn't text, and a line with a control character.
They reject a changed network name or password, a name or a password of a wrong length, and an unknown command.
They reject a debug form that shows a password, a broker address, or a typed byte.
The console tests of the `knob` program take a broker with an address alone, with a user, and with a user and a password that keep their spaces.
They refuse a host, a port, a user, and a password that the core refuses, and the longest broker line fits a console line.
They reject a debug form or a reply that shows the host, the user, or the password of a broker.
A stub without the broker commands failed five of them, four on an assertion and one at the destructuring of the kept broker.
They also name each phase of the client after `broker status`.
Those cases first ran after the command, and a reply that named a parked client `parked` failed them under a temporary change.
The broker tests of the core accept a host of names and IPv4 addresses up to 64 bytes and labels up to 63 bytes.
They refuse an empty host, a longer one, a character outside the rule, and an empty label, a long label, or a label with a hyphen at an end.
They read an address with and without a port and refuse a port of other characters, port zero, and one past 65,535.
They accept a user and a password of 1 and 64 characters from 32 to 126 and refuse an empty one, a longer one, and each character outside that range.
A broker record keeps each field through its encoder and decoder, and the longest fields fill its capacity of 209 bytes.
The decoder refuses an empty record, a damaged checksum, a credentials record, each field outside its rule, an unknown kind, a leftover byte, and a cut record.
Stubs failed all seven tests, five on an assertion and two in the helper that builds a host.
The Wi-Fi tests accept a network name of 1 and of 32 octets with every octet value but zero, and they reject one of 0 and of 33 octets.
They reject a zero octet at the start, inside, and at the end of a name, and a record whose name holds one.
They accept a passphrase of 8 and of 63 characters with each character from 32 to 126.
They reject 7 and 65 characters and the characters 0, 31, 127, 128, and 255 at both ends.
They accept 64 digits of either case and take 63 digits as a passphrase.
They reject 64 characters with a neighbor of a digit range, such as `/`, `:`, `@`, `G`, `` ` ``, or `g`.
They reject a debug form that shows more than the lengths, and debug forms that differ between two credentials of equal lengths.
The length tests count the octets of the name and the characters of the passphrase or the digits of a key.
A first accessor that gave zero lengths failed them, and so did a passphrase length taken from the name and every name length taken as the capacity.
The record tests of the credentials reject every truncated prefix, each envelope fault, each field outside its rule, an unknown kind, and bytes left over.
They reject a settings record as another magic, and every accepted record encodes back to the same bytes.
A first module with derived debug forms and constructors that accepted every value failed all 14 tests on an assertion.
Three temporary changes failed five of them: a key of letters and digits, a decoder without the check of bytes left over, and a debug form with the octets.
A character range up to 127 failed three of them.
The first module accepted a zero octet in a name, so both assertions on a zero octet failed until the constructor refused one.
The update tests read the first bytes of the built `knob` images of releases `v5.5.6` and `v6.1`, and fixtures laid out by literal offsets from the headers.
They reject each wrong magic, chip, segment count, first segment length, and descriptor magic, and a chip revision on either side of the revisions of an image.
They reject a text without a zero byte in its field and a byte outside printable ASCII at both ends of a text.
They cut the prefix at each of its 288 lengths, change each byte that the check doesn't read, and pin the order of the faults.
A run over arbitrary bytes rejects a cut prefix whose verdict differs from the whole one other than by a truncation, and it has to reach each class of verdict.
A first module that accepted every image failed 13 of the 14 tests on an assertion, and the random test passed until it required each class.
Five temporary changes failed them: a highest revision of 0xFFFF taken as set, a first segment of 255 bytes, and the character 127.
The other two were a segment count read after the segment header and a segment count without a check.
Two temporary changes of `xtask` failed its image tests: a lowest revision compared as a bound and a wrong segment count taken as a missing descriptor.
The transfer tests refuse an opened length below the checked bytes, each chunk away from the end of the bytes so far, and a chunk past the opened length.
They refuse a first chunk that fails the check for the chip revision and a finish before the opened length, and they find no check of a later chunk.
A first type that accepted every chunk failed all four tests on an assertion.
Two temporary changes failed them: a first chunk without the check and a finish that accepts a short image.
The binding tests reject a pin field outside the wire macro, and the fast gate applies them to the firmware source.
The runtime cases reject a detent that sends no stroke or two, also when its samples wait out a stalled frame.
They reject a report that leaves before the host took the one before, and a report without a link.
They reject a press from before a link loss on the next link, and a new link that starts with anything but the releases.
The link tests reject a choice that puts the radio link ahead of a USB link that holds a host.
The cross-link cases reject a report on the radio while the USB link holds a host and a radio link that takes the reports back without the releases.
They reject a press that was in flight on the USB link or that predates a change of the carrying link on the radio link.
The handover cases reject a radio host that keeps a held modifier or an owed release once the USB link takes over.
They reject a second round of releases or a lost hold on the USB link when the radio comes up or drops under it.
The first two-link runtime handed the reports to the USB link without releasing the keys on the radio link, whose host stays connected.
The violated contract was the rule of the plan that a release follows every press.
The cross-link cases came from the single-link cases, whose old link had lost its host, so no case held a key on a link that kept its host.
The settings tests reject a record without the radio host, a radio host outside the three, and a record of format 3.
The system tests reject a wireless row on a board without a radio.
They reject a system list that drops a row when the key row and the wireless row fill all five places.
They take the system list and the wireless list for a board with each set of radio parts.
They reject a wireless row on a board with neither part and a missing one on a board with one part.
They also reject a wireless list that shows the row of a part that the board lacks.
The core tests open the row `Wi-Fi` from a wireless list of one row and reject a step or a tap that leaves it.
They reject a row `Wi-Fi` on a board with the Bluetooth part alone.
A stub that read the Bluetooth part alone for the wireless row and listed both rows for every board failed both system tests and both core tests on an assertion.
The core test of Wi-Fi alone then failed until the list opened at its first row.
The screen test draws a wireless list of one row for each part, and the scene test draws the list from the parts that the status names.
A list that drew both rows whatever its rows failed both on an assertion.
The end-to-end cases show the row `Wireless` and a wireless list of one row on a board with Wi-Fi alone.
They hide the row on a board with neither part.
A runtime that read the Bluetooth part for both parts failed the case of Wi-Fi alone on an assertion.
A runtime that took the Wi-Fi part as held failed the case of neither part.
No case covered a board with one part before, because the bench held both parts and no case removed the radio of the bench.
The hidden row of the firmware passed every check for that reason.
The core tests reject a highlight that switches the radio host and a kept host that returns elsewhere than its row.
The radio host cases reject a stored host that reaches the radio after a change of a link and a move that skips the releases of the host that carries.
They reject a radio that counts as held after a move and a change from the previous host that raises the link of the next one.
They reject a second move for the chosen host and a move under the USB link that reaches a host.
The pairing cases reject a pairing that skips the releases of the host that carries and a pairing under the USB link that reaches a host.
The development reference named format 2 of the settings record after the sound took format 3.
The violated contract was the rule that a reference states the layout of each record.
No check compares the format that a reference names with the format of the code, so the record of the radio host found the stale sentence.
They reject a contact that an unreadable report lifts, and a contact that outlives a silent controller.
They reject a held knob binding or a gesture from a cancelled contact and from a position past the panel.
They reject a panel start that differs from the codec, a frame that differs from the layer of that time, and a second frame for an unchanged layer.
They reject a knob that stops without a controller or without a panel.
They reject a motor pulse of another length, a spin without its brake, and a pulse when the settings turn the motor off.
They reject a codec transfer under the default sound and a codec sequence that differs from the codec crate over the registers that the codec holds.
They reject a tick of another loudness or length, a tick that moves a register on a running path, and a second open of a stopped path.
They reject an amplifier that stays on after a refused step, and a path that stops before the last sample of a signal and the stream lag passed.
They reject a second ask for one sound of a codec that refuses, and a restored sound that waits for its first tick to start the path.
They reject a tick that joins or follows a signal and a tick that plays after the stream dropped it.
The audio page cases reject a signal that counts as anything but one sound and a path other than the last answer of the bus task.
They reject a refused sound that counts twice, an ask of a stored sound that counts, and a signal that lost samples and counts as a sound.
They reject a count of sounds that differs from what the speaker played, which a tick that a signal discarded would add to.
They reject a frame for changed audio counters under the layer view.
The screen tests reject an audio sheet with another word for a path or a counter on another line.
The core tests reject an audio row that leaves the end of the device list and a `PWR` key on the audio page that returns elsewhere.
They reject a diagnostics list of more than five pages and a page that neither that list nor the device list opens.
They reject a tool list, a timers list, or a display list of more than five rows, and a tool that the two lists reach other than once.
The microphone tests compare the level of every sample size with the formula of the decibel.
The levels run from 0 dB below full scale for full scale to 90 dB for a size of one.
They reject a merge of two readings that keeps the smaller peak and a loudest sample that takes one channel for the other.
The core tests reject a microphones row that leaves the end of the device list and a page that listens on a dark panel.
They reject a page that stays deaf after the wake of its panel.
The screen tests reject a microphones sheet with another word for a path, without dashes for a second without frames, or without `silent` for silent frames.
The board tests reject a drain period that lets the queue of the input channel fill and an unpacking that swaps the bytes or the channels of a frame.
The microphone cases reject an open of the input codec that differs from its steps over the registers of the fake.
They reject a restore of another value than the gates that the selection left.
They reject a second open after a stop and a refused step that keeps the gates.
They reject a dark panel or an end over the page that leaves the input path running.
They reject a level that differs from a voice of the simulator, a burst of 20 ms that the page misses, and a frame for readings under another view.
They reject frames from before the input path ran in a reading and a second without frames that shows anything but dashes.
The program tests divide the growth of the reads by the time between two readings.
They keep that rate for a late reading and for a counter that wraps.
They reject a rate that rounds away from the nearest count and a rate from readings at one instant or out of order.
The core tests reject a program row that leaves the end of the device list and a `PWR` key on the program page that returns elsewhere.
The screen tests reject a program sheet that names the failed parts out of the order of their start.
The scene tests reject a start whose line the program sheet cuts.
The program cases reject a page without the start and the counters of the port and a rate that a late reading changes.
They reject a start of the panel that goes uncounted and a frame for readings of the program under another view.
The script tests reject a `fail` line without a known part and a `lose` line past its bounds.
The first program page stated three drives of the reset line for each start of the panel.
The probe transcript counted 2, 3, and 5 drives over its status lines, because each start on the emulated chip ended at its first drive.
The violated contract was the rule that a reference states what each console counter counts.
No check relates a sentence of a reference to a counter of the transcript, so a reading of the transcript found the difference.
Both documents now state the drives of a start that passes the reset steps, and the program page gives the starts beside them.
The audio page first went on the diagnostics list as its sixth row, past the five rows that the interaction reference gives each list.
The tests named that bound for the system list, the settings list, the device list, and the values of each setting.
No test named it for the diagnostics list, the tools list, or the display list, so no test failed.
Tests name the bound for those three lists since then, and the page took a row of the device list.
They reject a sound that waits for the restart pause of a silent controller.
They reject a first tone later than two controller periods after the first pulse of the motor signal.
They reject a damaged or missing settings record that changes the defaults.
The size test rejects a future of `run` and a shared state that together pass an eighth of the main stack of the board crate.
The registry tests reject each missing field, each name that doesn't exist, and each item without a record.
The built-in profile tests reject a preset that sends other bytes than its cited usage or chord.
The app tests reject more strokes in one step than the longest run of the pump and a stroke that the pump drops.
They reject a faster step after a turn back, after a backward timestamp, and in a layer without acceleration.
They reject a macro that acceleration multiplies and a backlog past one run when the host takes no report.
The icon tests reject a changed icon code, and the profile tests reject a record that loses an icon or holds a code without one.
The menu tests reject a report or a layer change from a knob step in the menu, and a choice from a tap between the entries.
They reject a choice from the lift of the finger that opened the menu, and a menu that closes on a link change or after a quiet time.
They reject a tap from before the menu that chooses in the menu, and a finger from one view that completes a gesture on the next.
They reject a waiting tap that runs on another layer after a knob step or another profile changed the layer.
They reject a waiting tap that a layer action without a change completes early, and a resting finger that stops holding the knob after a change of view.
They reject a temporary layer that returns under the menu, under a finger, or inside the wait for a second tap.
They reject a temporary layer that a contact off the panel keeps.
They reject a finger that rests in the menu and chooses nothing at its lift.
They reject a layer change that overwrites the layer of a settled tap.
A gesture has to run on the view where it began.
The first menu tests reached no gesture that spans a change of view, so a waiting tap chose a layer and a resting finger ran a binding.
The first repair settled the recognizer where the menu opens and closes, and a review found the same fault where a binding changes the layer.
The recognizer settles at each change of view since then, and its tests reject a gesture that outlives a settle.
A temporary layer has to stay while a person uses it.
The quiet period counted completed gestures and steps alone, so the layer returned under a finger and between the taps of a double tap.
The earlier tests put no finger on the panel near the end of the period.
The period starts after the last finger and the last waiting tap since then.
The menu cases reject a frame that differs from the ring with its highlight at each of its entries.
Temporary changes showed these tests fail for their reason.
Four of them failed the menu tests.
Two were a menu step that also turns the layer and a tap anywhere that chooses.
The other two were a link loss that closes the menu and a menu that closes after a quiet time.
A lift after `LongPress` that counts as a tap failed three recognizer tests, and it failed a menu test once the menu also opened without a settle.
A settle that changes no resting contact failed two recognizer tests and two menu tests.
A settle that ends a resting contact failed one recognizer test and both tests of the held knob.
A layer entry that settles without a change of layer failed the test of that layer action.
A ring with a fixed highlight failed both menu cases, and so did a menu step that also turns the layer.
A period that each contact sample restarts failed the test of a contact off the panel and the test of a short period.
A query without the finger and a query without the waiting tap each failed the tests of the quiet period.
A menu that waits for a second tap failed the tests of each tap in the menu.
The system list tests reject a report or a layer change from a knob step on a system screen, and a highlight past an end.
They reject a highlight of the system list that changes a setting, and values that open on another value than the kept one.
They reject a preview as the values open, a previewed value that outlives the `PWR` key, and a kept value that the `PWR` key drops.
They reject a rotation that shows before a key keeps it, and a keep that names no settings for the store.
They reject a tap off the rows that chooses, and a finger that rests on a row and chooses nothing.
They reject a system screen that closes on a link change or after a quiet time, and a temporary layer that returns under one.
The setting tests reject more than five values, a value that changes a second field, and a brightness that names a farther value.
The rotation tests pin one content pixel to its panel pixel under a quarter turn.
They reject a rotation that returns another pixel, and a point off the square that moves onto the panel.
The list tests reject a row place that the list leaves empty.
The screen tests reject a system row and a value row with other words than their setting gives.
The runtime cases reject a brightness command without a change and a highlighted brightness that misses the panel.
They reject a panel start with another brightness than the present one, and a refused brightness without a restart.
They reject a tick with another strength than the highlighted one.
They reject a write without a keep, a write of the record that the store holds, and a keep that a failed write stops.
They reject a frame, a tap, and a finger path that a kept rotation leaves upright.
The page tests reject a page without a key, a page with a sixth key, and a profile with a fifth page.
They reject a key whose action fits no layer, no macro, or no report of the profile.
The record tests reject a page record with an unknown icon, a faulty action, no key, or more keys than a page holds.
The layout tests reject a key outside the cell of its order and a change of page elsewhere than the sixth cell.
The row tests reject a key row for a profile without a page and a list without that row for a profile with one.
The grid tests reject a report or a layer change from a knob step on the grid, and a highlight on an empty cell or past an end.
They reject a press of a key that sends other reports than its action, and a press that closes the grid.
They reject a press or a move of the highlight without a tick, and a tick from a step at an end.
They reject a tap between the keys or on an empty cell that sends a report or moves the highlight.
They reject a view that changes under a finger on a key, and a finger path that runs a key.
They reject the key `More` on a profile with one page, and a change of page that opens another page than the next one.
They reject a grid that closes on a link change or after a quiet time, and a temporary layer that returns under it.
They reject a screen that stays on a page, a cell, a row, or a menu entry that the profile no longer holds.
They reject a repair that names no view for the panel.
The random input test runs under a profile with pages, taps three cells of the grid among its inputs, and rejects a run that seldom shows the grid.
The built-in profile tests reject a soft key with other bytes than its cited chord or key, and a page with other names or icons.
The screen tests reject a key row with another icon or with a value.
The runtime case rejects a grid frame that differs from the page with its highlighted cell, and a press that misses the host.
The pump tests reject a hold whose first stroke leaves without its modifiers alone, and a further stroke that sends them again.
They reject modifiers that go up before a stroke of their hold that waits, and two holds without a release between them.
They reject a press of another stroke that leaves while the modifiers of a hold are down.
They reject a hold that outlives a reset or the releases of a new link.
A random test feeds the reports of the pump to a model of the host and fails when a modifier stays down after the end of a hold.
The hold tests reject a hold without a modifier, a hold on a trigger without a modifier contact, and a hold on a soft key.
The record tests reject a hold record without a modifier or with an unknown key.
The contact tests reject a contact that a knob step used and that stops holding the knob when it moves.
They reject a moving contact that holds the knob without such a step.
The app tests reject a second step that opens again, and a moving key after a lift, another binding, or a returned link.
They reject a hold that outlives its contact, a change of screen, a profile that drops its layer, or its link.
They reject a moving key that follows an opening stroke without room.
A random input test under a profile with holds fails when the host model keeps a modifier down without a finger.
The runtime case of the hold rejects other reports than the modifiers, the strokes under them, and one release at the lift.
The built-in profile tests reject a hold of the `Switch` layer with other usages than Command, Tab, and the Left arrow key.
A built-in label has to show in full.
The key grid cut the label `Space right` of a first page, and no check compared a built-in name with the width of its place.
The canvas records a text that lost its end since then.
A test draws every view of the built-in profile with each value of each setting and rejects a cut.
A second test rejects a canvas that reports no cut for a name too wide for the grid.
A canvas that records no cut failed that test and the cut test of the text module.
The sampling tests reject a settle rule that drops the first sample, a changed sample, or a settle sample.
They reject a rule that passes an unchanged sample after the settle samples, and a sample without room that counts as taken.
They reject an offer that reaches the queue without a due sample.
They reject a clock rule that gives an earlier instant than it gave, and one that stands still after a step back of the timer.
They reject a wait that ends at another reading of the timer than its instant has after a step back.
A trace test reads a knob that turns in bursts through the clock rule and the settle rule into the knob decoder of the core.
It rejects another count than one step for each detent, with a steady timer and with a timer that steps back by seconds three times.
A decoder behind the clock has to count each detent after the timer steps back.
The first clock rule repeated its furthest instant until the timer caught up, and no test fed its instants to the knob decoder.
The trace test gave 5 of 20 steps under that rule, because a level holds for no time while the clock stands still.
The clock repeats one instant at a step back and runs on with the timer since then.
A clock reading may fall into the window before the timer guard repairs a step.
The second clock rule kept the lead of every step, so such a reading left the instants seconds ahead of the timer for good.
The clock tests read only timers that stay back, and a review found the defect.
A forward jump of more than 100 ms takes back the lead since then.
The clock tests read a timer that returns at the next reading, and the trace test ends within one sample of the timer after three repaired steps.
Without the repair, the trace test ended 9 s ahead of the timer.
A rule that repairs at every forward move failed the trace test of a timer that stays back.
The device probe tests reject a transcript without the start of the program or with a future over its bound.
They reject fewer than three status statements, a read count that stands still, and a wait count that stands still.
A status statement without the free bytes of the main stack doesn't count among the three.
The registry tests reject a port without a firmware facet and a firmware type that fills no port of its record in its place.
They reject a placeholder without its deferral, a deferral that outlives its placeholder, and a firmware type that fills a port without a record.
A credentials record that named a missing placeholder failed the registry gate.
The record that named the storage adapter failed the gate while the board still used the placeholder.
The stuffing tests compare the published examples of the Wikipedia article on consistent overhead byte stuffing and decode 92 generated payloads.
The frame tests compare the check with its published value and decode frames byte by byte, back to back, after a damaged frame, and after an overlong one.
They also decode a frame after a reset inside a partial frame and inside an overlong one, and a reset that keeps either state failed them.
The message tests decode every kind to what it encoded and refuse each layout fault and each field outside its range.
Five temporary changes failed those tests: an eager block after a full block, a skipped check, an overlong frame that keeps its bytes, and two unbounded fields.
The message tests also carry a credentials record of 0 to 128 bytes as given and refuse a longer one.
They reject a debug form of a credentials message that shows the passphrase as text, in hexadecimal, or as a list of numbers.
The derived debug form of the first record type showed the passphrase as a list of numbers and failed that test.
Four temporary changes failed them: a record at the limit refused, a debug form with the bytes, the code of `Kept` on `Forgotten`, and an encoder that drops the record.
The message tests pin the codes `0x10` and `0x11` of a broker and its forget.
They carry a broker record of 0 to 256 bytes as given and refuse a longer one.
They reject a debug form of a broker message that shows the host or the password as text, in hexadecimal, or as a list of numbers.
Stubs with other codes and without a decoder failed five tests, among them two earlier tests that took code `0x7E` as unknown.
An earlier refusal case named kind `0x10` as unknown, so it names kind `0x12` since the broker kinds joined.
The message tests pin the codes `0x09` to `0x0B` and `0x88` to `0x8A`, the four little-endian bytes of each length, offset, and count, and reasons 6 to 9.
They carry a chunk of 1 to 2,045 bytes, whose longest message fills the longest payload, and they refuse an empty and a longer chunk.
A stub without the new layouts failed five of them on an assertion, and a chunk type that took an empty chunk failed two.
The message tests pin the codes `0x0C` to `0x0F` and `0x8B` to `0x8E`, the place of each field, and reasons 10 and 11.
They carry a dial label of 1 to 12 bytes and one to four gauges with labels of 1 to 8 bytes.
They refuse an empty label, a longer one, an empty list of gauges, and a fifth gauge.
A generated test encodes 500 dial and gauge messages from a seeded generator, decodes each to what it encoded, and refuses each one cut short or with a surplus byte.
A stub without the new kinds failed eight of them on an assertion.
The link tests reject a rule that merges a down and an up into no change or reports a change twice.
They reject a lost report that leaves the link up, and one that shows a change on a link that stays down.
They reject a delivery that completes without a taken report, or that ends as lost after the host took the report.
The foreign call tests reject `unsafe` outside `firmware/src/ffi` with its line, and a word in a comment or a string that counts as the keyword.
They reject a foreign module without its expectation or its reason, a module without a record, and a record of a module without `unsafe`.
They reject a call without a record, a recorded function that no module calls, and a record without its path, its reason, or its functions.
The device probe tests reject a start statement that states nothing about the USB port, the timer guard, the settings store, or the stream.
They reject a stream that never started, ahead of a future over its bound.
The haptics tests reject a drive with other input levels than the hardware reference states.
The pin tests reject an output wire without a first level, a first level other than the inactive or reset level, and a first level for an input.
The binding gate rejects an output pin that the firmware builds outside the output helper.
A pin check once missed the direct call to `gpio_config` because it matched driver constructors by line.
The gate now checks Rust tokens for direct pin setup and split calls to the output builders.
It also rejects a bus driver whose first pin argument binds no data wire or whose second one binds no clock wire.
It rejects an output builder of the stream driver with another order than the bit clock, the data out, the master clock, and the word select.
It rejects a pair builder with another order than the bit clock, the data in, the data out, the master clock, and the word select.
It rejects every other builder of that driver too, so a new builder needs an order of its own in the gate.
The rule found the stream driver of the bring-up program, which took its wires from named fields of a later call.
That program now binds each wire at the builder inside a closure that its audio probe runs.
Seven temporary changes failed the system list tests for their reason.
Three were a highlight that sets a value, a knob step that also turns the layer, and a rotation that previews.
Four were values that preview as they open, a `PWR` key that keeps, a tap off the rows that confirms, and a keep that names nothing.
Three more changes failed the tests of a system screen that stays.
They were a link loss that closes one, a quiet time that closes one, and a temporary layer that returns under one.
Three more failed the runtime cases.
They were a start with an older scene, a brightness command for every scene, and a failed write that counts as written.
A row place at the first row failed the list test of the interface crate, and two looser facet checks failed the gate tests.
The end stop of a list and its empty row place both stop a tap past an end, and a change of both failed the test of that tap.
A first store that writes at each keep failed the test of an unchanged value.
A first mapping without its guard failed the test of a point off the square.
Sixteen temporary changes failed the grid tests for their reason.
Two changed a knob step, which also turned the layer or ticked at an end.
A link loss closed the grid in one change, and a quiet time closed it in another.
Three changed a press, which ticked no motor, closed the grid, or came from a tap off the cells.
Three changed a finger, whose path pressed a key, whose first contact moved the highlight, or whose long rest counted as `LongPress`.
Three changed the key `More`, which opened a page past the last one, showed for a single page, or sat after the last key.
Three more were a lost page that stays, a temporary layer that returns under the grid, and a key row for a profile without a page.
A starting view taken after the repair and a lost menu entry that stays each failed the test of the lost screens.
A page that takes no key, a key record that takes any icon code, and a key whose action skips its check each failed the page tests.
A sixth key in the cell of the change of page failed the layout test, and a key row with another icon failed the screen test.
A display task without the grid failed the runtime case at its first grid frame, and a press that runs no action failed its reports.
Eight temporary changes failed the pump tests of the hold for their reason.
Two were another stroke that ends no hold and a stroke that joins an ended run.
Two were an end after the first of equal strokes and a first stroke without its modifiers alone.
Two were a reset that keeps the modifiers down and a link release that keeps them.
Two were an end that owes nothing once the strokes left and other modifiers that join the open hold.
A first random test checked the model at its end alone, and the change that owes nothing passed it.
The test checks the model after each end since then.
Three changes failed the tests of the hold action.
They were a record that takes any key usage, a soft key that counts as a held place, and a hold on any trigger.
Six changes failed the tests of the hold in the core and of the modifier contact.
Three were a hold that no contact end ends, a change of layer that keeps the hold, and a hold that opens at every step.
Three were a hold that strokes without a link, a hold that ends when its finger moves, and a settled contact that holds the knob after it moved.
A hold that stays on another screen failed no test, because every change of screen already ends the hold, so that condition left the code.
A hold that the core never strokes and a lift that ends no hold each failed the runtime case of the hold.
The selection tests reject a selection that keeps a key down, keeps the layer or the screen, or fires a tap of the earlier profile.
A greeting that followed a selection in one read named the slot from before it, because only the core task named the active slot.
A review found that order, and the serial task names the selected slot as active since then, which a case of both frames in one read shows.
They cover a report in flight, a lost link, a preview of a setting, the key grid, and a layer that the new profile lacks.
Three temporary changes failed them: a selection without the release, one that keeps the layer, and one that keeps the screen.
A selection that only cancels the contact failed the tap test, because a cancel keeps a tap that waits for a second tap.
The host action tests reject a host action that leaves twice, sends a report, or loses its number in a record.
The assistant tests of the core publish each detent and tap of a layer once without a report and tick the motor at each detent.
An accelerating layer turned fast publishes one event for each detent.
The profile test keeps each event type through a record as tag 9 with its code and refuses an unknown code with its value.
A stub that ran no assistant action and a record that wrote no tag failed those three tests on an assertion.
The unknown tag cases of the profile tests moved from tag 9 to tags 10 and 11 since the tag joined.
The dial tests of the core show a dial in place of the layer view and send each step and press to the host and no report.
They keep the value at a bound without a tick, close the dial with the `PWR` key, and let a dial wait under the screens over the layer view.
They let a dark panel and an end take the first input, and they run a tap that waited for a second tap.
They keep a temporary layer until a quiet period after the close.
A random walk of 10,000 inputs opens, changes, and closes a dial among its inputs.
It fails when a modifier stays down at the host under the dial or a dial event leaves without a dial.
It first ran after the dial worked, and a dial that lets no hold go failed it under a temporary change.
A first core restarted the quiet period of a temporary layer at each departure and each close, also without a dial.
The violated contract was the quiet period without input, and the dial tests had closed a showing dial alone, so no test gave a departure without one.
A core case gives a departure and a close without a dial since then.
The runtime cases show a dial for a program, send its steps, its tap, and the close of the `PWR` key, and close it at a departure.
They return a refused dial and a refused gauge label with their reasons, change no view, and keep no gauge.
They show gauges on the sheet `Gauges`, mark them at a departure, and draw no frame for changed gauges under the layer view.
A departure that kept the dial and the gauges failed the departure cases, and gauges that drew under every view failed the case of the layer view.
The screen tests pin the words of the dial and of the sheet `Gauges`.
A scene test draws a dial label of twelve of each printable character at the widest bounds and four gauges of eight such characters, and it finds no cut text.
The tool tests run each tool across a pause, a resumption, the end of a phase, and a backward instant.
They give the wall clock a positive and a negative offset.
Three temporary changes failed them: a backward instant that moves the start, a cycle without a long rest, and a signal that repeats.
The tool screen tests reach each tool through the system list, run each key and knob step on each tool, and end a timer and a phase on another screen.
Thirteen temporary changes failed them, among them a running tool that takes a step, a phase end without a signal, and a tool list that moves past an end.
Two more failed the end cases: a key and a knob step that keep the end showing.
The drawing tests pin the words of each state and the digits of each time, and a change of one digit keeps the other columns.
The runtime cases end a timer under the setting that turns the ticks off, so the motor plays the three pulses of the signal alone.
A host time sets the clock that the panel shows, and the device sends no reply to it.
The light tests dim and darken the panel at the kept times, keep it lit under a zero time, and wake it with each input.
The display tests open the display list, move it to both ends, keep each quiet time, and return each list to the one before it.
Seven temporary changes failed them, among them a tie that takes the shorter time, a display list that wraps, and a quiet time that previews.
The clock codec tests compare four anchor days with their literal registers and weekdays and read back every day from 2000 through 2099.
They refuse a stopped clock, hours of twelve, a lost time, a foreign free byte, each field out of range, and the twenty-ninth of February of a common year.
Seven temporary changes failed them, among them a calendar without leap years, a Saturday taken for a Friday, and a free byte without its bias.
The clock runtime cases keep a time before the start, take a host time into the registers, and keep the clock unset after a lost time.
A dead clock costs one read in each run and one write for each host time, and four temporary changes failed those cases.
The power codec tests read each charge mode, a finished charge outside both modes, and a missing battery whatever its percentage.
They refuse another identity and a percentage past 100, and seven temporary changes failed them, among them a finished charge that wins over a charge mode.
The battery runtime cases show a charging battery on the battery view, a power manager that falls silent, and each reading that the codec names.
They count the transfers of a reading every two seconds with a working controller and with a silent one.
Eleven temporary changes failed them, among them a reading outside the restarts, a refused transfer that reads as a missing battery, and a period of one second.
A replay case sets each state of the `battery` command and finds it on the battery view.
The battery screen tests open the view from its row by key and by tap, return to the row, and show the percentage on the chosen row.
Five temporary changes failed them, among them a step that ticks on the view and a rim for a battery without a reading.
The motion codec tests compare the setup with the example and read samples at both ends of the range.
The motion detector tests run the still period, both sides of the threshold, a device that keeps moving, and a slow tilt.
Eight temporary changes failed them, among them a reference that follows each reading and a difference of one axis alone.
The core motion cases light a dark panel without another effect, take the next input as the wake, and end no end.
Eight temporary changes failed them, among them a motion that dismisses an end and a wake flag that outlives the dim light.
The motion runtime cases wake a dark panel with a tilt, and they find no wake from a silent sensor, another chip, or a refused setup.
They count a reading every 100 ms after the start and the readings of a silent controller.
Eight temporary changes failed them, among them a setup without the identity read, a period that runs from each reading, and a motion event for each reading.
The motion fake gives its reading after the identity read and the three setup writes of the example alone, so a setup that skips a step wakes nothing.
A replay case lights a dark panel with the `tilt` command, and a replay without the turn of the sensor failed it.
A review found that an end after a motion wake needed two inputs, because the wake took the first one.
The violated contract was the rule that the next knob step, key, or tap ends the showing.
The motion cases gave a motion while an end showed, and no case gave the motion before the end, so the flag of the wake shadowed the end unseen.
An end now clears that flag where it lights the panel, and a core case ends the showing with one input of each kind.
The shift tests walk the closed path of offsets and step it once a minute of forward time, also after a clock that steps back.
A core case shows that a step resets no quiet time and ends no end.
The canvas tests move a pixel by an offset after a quarter turn and find no lit pixel past the round edge.
The runtime cases show a dim still view that takes its frame at the next offset without a light command and a dark panel that takes nothing.
Ten temporary changes failed them, among them a path with a jump, a half minute, the raw clock, a copy without the mask, and a dark scene that draws.
The offset changed the logs of the two scripts that wait past a minute, and the other logs stayed the same.
The grouping tests open the settings and the device lists, step them to both ends, and return each to its row of the system list.
Three temporary changes failed the list screens: another icon, a vibration without its value, and a battery row without its percentage.
The two random walks of the core grew to 12,000 and 13,000 inputs, because the deeper lists left fewer strokes and holds within the earlier lengths.
The row `Timers` put the timer, the stopwatch, and the focus cycle one key press deeper, and ten runtime cases took the new way to them.
The bus sheet cases show each answer of each chip and the clock answer after a written host time.
Readings that change every tenth of a second draw no frame under the layer view and five frames in ten seconds under the sheet.
Five temporary changes failed them, among them answers that draw under every view, a report for each reading, and a write without a reading after it.
The registry tests refuse an unknown page and a page that no record names, and three temporary changes of the gate failed them.
The scene cut test draws the sheet with three samples at the low end of the range, and the sample line takes the width of the middle of the panel.
The tool cases of `Alarm` fire at the set minute and on the next day, and fire after a host time that corrects the clock into the minute.
They fire nothing for a correction back after a firing, a first reading inside the minute, or a correction past it.
They also fire nothing for a disarmed tool, an unset clock, or an arming inside the minute.
The first guard held the local day of a firing, so a second set time on the same day stayed silent.
That broke the contract that an armed tool fires at its set minute.
The cases had tried one set time for each day, and the record had named the day as the scope of the guard.
No check had tried a second set time on one day for that reason.
The guard now holds the start of the fired minute, and a case fires at a second set time on the same day.
Seven temporary changes failed the tool cases, among them a firing without a reading before the minute, no guard, a guard of the day, and a minute without an end.
A case keeps an armed set time through every choice of every setting, and a brightness that resets it failed that case.
Four temporary changes failed the core cases of the keys and the steps, among them a held step that leaves the finger free and a departure that keeps nothing.
The runtime cases show a firing that plays the signal and takes the view, and an armed tool that reaches the store and returns after a restart.
The settings tests refuse a record of format 1, a set minute past 23:59, and an armed flag of 2.
The second settings format changed the store lines of two logs, and every other line of every log stayed the same.
The instrument tests read every count of every encoding back through a decoder written apart from the encoder.
They also check the clamp, the packet of each message, the channel of each layer, the record round trip, and its refusals.
Ten temporary changes failed them, among them a relative change on a tap, a channel written as the first, a flipped count, and a count without the factor of acceleration.
The rest exchanged the tags of two encodings, let a velocity of zero pass, and dropped the clamp.
The last two forgot the channel in the host text and put a note-off before its note-on.
The host text tests build the profile of a written text with all four instrument actions and carry it back through `export`.
They refuse each field outside its range, an unknown encoding, and a relative change on a double tap.
Five temporary changes failed them, among them a channel written or read as the first and two encodings in each other's place.
The runtime cases send the packet of a relative step and the pair of a note, and they drop a pair that finds room for one packet.
The board tests queue a pair whole, send the Note Off of a partial pair on the next write, and drop a set without room or without a host.
They also discard a set of an earlier link and refuse a set of no packet, of three packets, and past a full queue.
Five temporary changes of the component failed them, among them a dropped half-written pair and a held set across a down.
A replay of the built-in profile logs every output but `midi`, because that profile binds no instrument action, and a replay of a mixer profile logs one packet.
The Message Queuing Telemetry Transport (MQTT) tests compare whole topics and payloads, and they escape each control character, the quotation mark, and the reverse solidus of a caller text.
They refuse an empty or overlong node identifier and each status other than `online` and `offline`.
They refuse a slash, a plus, a hash, a space, a dot, a quotation mark, a line end, and a byte outside ASCII in an identifier.
They give each writer every output shorter than its text.
Four temporary changes failed them: a dot in an identifier, a status with a line end, a raw U+0000, and a writer that drops what finds no room.
The session tests of the core take each phase with each event by a table for an up link and a down link.
They start a client once a kept broker meets an up link, keep it through a lost link, restart it for a new broker, and stop it at a forget.
They announce at each connection and at each `online` under a connection, and a late report of a stopped client moves no session.
The node test names the node and the device from the last three bytes of a chip address and takes addresses of zeros and of ones.
The capacity test takes the topics of the longest node and the payload of each event type, and their longest lengths equal the two capacities.
Stubs failed all five session and node tests on an assertion, and capacities of one byte failed the capacity test.
The USB sheet cases show the counters of the port, draw no frame for changed counters under the layer view, and draw five frames in five seconds under the sheet.
Four temporary changes failed the sheet and the reading, among them counters without a clamp, a redraw under every view, and a reading on every tick.
A core case shows that a time counts from the instant that it names, which the previous instant of the core failed.
Ten temporary changes failed them, among them a dark input that acts, a waking finger that taps, and a host selection that wakes.
The runtime case of the light compares the brightness and pixel commands after two quiet minutes and one waking step.
The serial cases run the greeting, the selection of a filled and of an empty slot, the read, and the write.
They refuse a damaged record and a record that a failing store refuses.
They also run a host action before and after a departure, a burst of host actions without a program, and a frame that a departure cuts.
Six temporary changes failed them, starting with a decoder that keeps a cut frame and a selection without a new scene.
The others were a selection of an empty slot, a write without the profile decoder, a run that ends only after a confirmation, and a welcome at the first slot.
The burst case shows that the fake drains the queue, and no case shows a core that waits on a full queue, because the fake refuses each write at once.
The credentials cases keep a protected record and then an open one, and the open one takes the place of the first.
They refuse an empty, a damaged, a short-passphrase, and a settings record as records, and the record that the store kept stays.
They refuse a keep and a forget of a failing store as store faults, forget the kept record twice, and find no restart after any of them.
The fake of the credentials store reads each record through the decoder of the core for its lengths.
A serial task that skips the decoder hears a refusal of the store for that reason.
Three temporary changes failed them: a serial task without the decoder, a forget answered as a keep, and a store fault answered as a refused record.
The broker cases keep a broker with a user and then one without.
They refuse an empty, a damaged, a resealed record with an underscore, and a credentials record, and the earlier record stays.
They refuse a keep and a forget of a failing store as store faults, forget a kept broker twice, and leave the credentials store alone.
The console cases keep the typed broker as the same record, forget it, and reply with a refusal of a failing store.
Four temporary changes failed them: a serial task without the decoder, one that answers a keep without the store, a forget without the store, and a console that keeps nothing.
The broker client cases connect a kept broker once the link is up and announce the dial with the discovery payload ahead of the availability.
They start no client before the link and none without a broker, and a lost broker publishes nothing until the client connects again and announces.
They announce again at an `online` of Home Assistant and publish each detent and tap of an assistant layer once and never as a report.
A new broker says `offline`, stops the client, and starts one, and a forget says `offline` and stops it for good.
The sheet `Wi-Fi` and the console name the phase of the client.
Three temporary changes failed them: events at least once, a stop without `offline`, and a link that counts as up from the start.
A first broker task wrote each event into a buffer of 32 bytes, so the payload of a counterclockwise step of 33 bytes found no room and dropped.
The violated contract was the capacity of an event payload, which a test of the core already pinned at 33 bytes, and the runtime chose its own size beside it.
The runtime case of the detents and the tap failed on the missing counterclockwise event.
The core exports the capacities of a topic and of an event payload since then, and the broker task sizes its buffers by them.
A size test writes the announcement of each chip into the buffer that the caller of `run` lends.
The station tests of the core take each state with each event, ten failed joins in a row, and a lost link.
The radio tests of the core take the address of each slot, the record of the hosts, and a first pairing.
They take a refused pairing and a pairing in the place of a bond.
They also take an abandoned pairing, a choice under a link, a lost link, a peer that moves to a second slot, and a failed security.
Stubs failed all eleven tests on an assertion.
Three temporary changes failed them: a peer kept on two slots, an empty slot that refuses a new host, and an address without the guard of its random part.
They reject a wait that passes 300 s or skips a doubling, a late report that moves the station, and a forget that leaves no network.
A stub that kept every state failed six of the seven tests on an assertion, and a late join report that lifted a waiting station failed the seventh.
A cap four times too long failed the test of the waits, and a failure count that stays failed it and the test of a lost link.
A joined link without an ask for the clock failed the station test and the end-to-end case of the network time.
The station tests also take a synchronization that gave the time, ten failed synchronizations in a row, and each answer in each state that awaits none.
They reject a wait after a time other than 3,600 s and a late answer that moves the station.
They also reject a wait after a failed synchronization that skips a doubling or passes 300 s.
A stub that kept the state after each answer failed the tests of both waits on an assertion.
A time answer that lifted every state failed the two tests of the late answers.
The network time tests of the core reject a network time that drops the kept offset and a transition that names no time for the real-time clock.
The Wi-Fi cases join the network of kept credentials at the start and join again after 2 s and 4 s of failure.
They join again at once after a loss and leave at a forget.
They hand a network time to the real-time clock and the clock tool with the offset of the kept time, and they join nothing without credentials.
A stub task failed five of the six cases on an assertion, and a task that joins without reading the store failed the sixth.
Two more temporary changes failed them: a forget that wakes no task and a core task that drops the time for the real-time clock.
The synchronization cases ask for the clock again 2 s after a failed ask and 4 s after the next one.
A link that stays up asks again after 3,600 s and hands the second answer to the real-time clock.
A network task that dropped each answer failed both on an assertion.
A network task that kept the instant of an ended wait never yielded, so the case of the failed ask hung until a limit of 60 s ended it.
The `wifi` line test rejects a log that shows the synthetic name or passphrase as text, in hexadecimal, or as a list of numbers.
A log that names every join `open` failed it.
Its lines came before the test, and a parser that swaps `up` and `down` of `network` failed it and the script test.
The console tests of the core take each command, a join of a protected and an open network, and each fault of a name, a passphrase, and a line.
They reject a passphrase that loses its spaces, a reply that holds a byte of a passphrase, and a line buffer that keeps a byte after its line.
A stub parser and a stub reply failed five of the six tests on an assertion, and a stub feed failed the test of the handled line.
The console cases keep typed credentials and join their network, forget them and leave, report the link and the counters of the host link, and refuse each faulty line.
They also reply to a store that refuses a keep or a forget with its refusal.
A stub task failed all five cases on an assertion, and a keep that woke no task and an empty line with a reply each failed one case.
The replay test of the `console` line rejects a log that shows the typed name or passphrase as text, in hexadecimal, or as a list of numbers.
The update cases send an image of three chunks to the update slot and find the image, each confirmation, and one ask to start it.
They refuse a header for the revision that the port reports, a chunk out of order, a chunk past the opened length, and a short image at finish.
Each such refusal changes nothing, and a departure, a new opening, and a refused write or finish of the slot abandon the open update.
A serial task that refused every update message failed all eight cases on an assertion.
Two temporary changes failed them: a departure that keeps the update and a refused write that keeps it.
The text tests turn the built-in profile into text and back unchanged, build a written profile, and refuse an unknown usage, trigger, and home layer.
The client tests greet, select, read, and write through the production tasks on the host board, and they refuse an empty slot and a damaged record.
A scripted channel shows that a late answer of an earlier request falls on no later request.
The client tests also hand credentials to the tasks, ask the tasks to forget them, and refuse both requests on a failing store.
A scripted channel shows that a keep and a forget each take their own answer and drop the answer or the refusal of the other.
Two temporary changes failed them: a keep that takes the answer of a forget and a forget that sends a greeting.
The client tests also hand a broker to the tasks, ask the tasks to forget it, and refuse both requests on a failing store.
A scripted channel shows that a broker request takes its own refusal and drops a refusal of the credentials and the answer of the other request.
A client that takes a kept answer for the credentials alone failed the case through the tasks.
The socket test greets the tasks through a local socket and shows that a new program hears nothing of the earlier one.
A program can close the socket after it sends an update request and before it reads the reply.
The earlier test closed the socket after reading the reply.
A write to a closed socket then stopped the simulator with a broken pipe.
The socket now ends the session, discards the incomplete update, and accepts another program.
A second test fills the socket while the reader pauses.
The simulator resumes at the first unsent byte on a later pass, so the input loop can keep running.
Three temporary changes failed those tests: a shifted letter usage, a socket that passes the earlier bytes, and a client that takes any answer.
The `wifi` tests of `knobctl` read the passphrase from a first line that ends with a line feed, with a carriage return and a line feed, or with the input.
They keep the spaces at both ends of the passphrase and leave the input unread for an open network and a forget.
They refuse a name that the core refuses before they read the input.
They refuse each form of words outside the three.
They reject a fault or a request whose text or debug form shows the synthetic passphrase as text, in hexadecimal, or as a list of numbers.
A first fault that kept the line failed that test.
Three temporary changes failed the others: a kept carriage return, an option word taken as a network name, and a line that loses its trailing spaces.
A test runs the program with a network name of the byte `0xFF` and requires a usage fault with exit status 1.
It failed with the exit status 101 of a panic, because the program read its words through `env::args`.
The `broker` tests of `knobctl` read the password of a user from a first line as the `wifi` tests read a passphrase.
They leave the input unread for an address alone, a user with `--no-password`, and a forget, and refuse each form of words outside the four.
They refuse an address and a user that the core refuses before they read the input, and an input without a password or with one that the core refuses.
They reject a fault whose text or debug form shows the password or the host.
A stub that refused every request failed four of the six tests on an assertion.
The text tests of `knobctl` turn an `assistant` binding of each event type into the profile that code builds and back, and they refuse another event type.
A text module that dropped the action failed the round trip.
The parser tests took their words as text, so no test had crossed the process boundary with a word that isn't UTF-8.
The update tests of `knobctl` send an image to the tasks in five frames within the frame limit and find it in the update slot.
They name the step of each refusal with the offset of a refused chunk, and a confirmation of another end falls on no chunk.
A stub that sent nothing failed all four tests on an assertion, and a send that kept offset zero failed two.
The process tests of `knobctl dial` run the program on the socket of a bench and read its lines.
They end it by a close of the device, by a closed output, and by a signal that stops it.
A loop that ignored the close of the device and one that ignored a closed output each failed them.
A departure that kept the dial failed the case of the stopped program.
No test fails without the close that the command sends on a closed output, because the departure closes the dial as well.
The client tests show a dial through the tasks, keep the host actions that arrive before its events, and give gauges without an answer.
The daemon tests select once for each change of app, fall back to the default slot, send each change of volume once, and run only mapped commands.
They fall back to the default slot for a slot that the welcome names as empty or that the device refuses.
A reconnected daemon selects nothing that the welcome names as active.
The time tests read a positive, a negative, and ten unreadable offsets.
They send a time after a greeting, an hour, a change of the offset, a clock set back, and a restart.
Five temporary changes failed them, among them a restart that keeps the last time and an offset with sixty minutes.
The apply tests read the slot back after a write without a confirmation, refuse another record in the slot, and wait for no restart after a refused write.
The reader tests hold the outputs of `lsappinfo` and `osascript` that this Mac printed on macOS 27.2.
The load readers hold the outputs of `sysctl` that this Mac printed on macOS 27.2.1, and they refuse a printed form without its reading.
On 2026-11-21, `sysctl -n kern.memorystatus_level` and `memory_pressure -Q` both printed a free percentage of 47.
A first reader took the active, wired, and compressor pages of `vm_stat` as a share of the memory, which isn't the memory pressure that the gauges issue asked for.
The violated contract was that issue, and the reader tests pinned the formula of that reader to an output of `vm_stat`, so no test named the free percentage of the system.
Stubs of the free percentage reader and of the pressure failed both reader tests on an assertion.
The gauge tests read the load after a greeting and then once in each interval, and the configuration takes an interval from a second to an hour.
The first reader expected a `CFBundleIdentifier` line, and the tool printed `bundleID` instead, so the test holds the printed output.
The volume cases show the volume of the host on the volume layer, zero for a silenced output, and no level on another layer.
A scene that shows the volume on every layer and a silenced output that keeps its level each failed them.
Four temporary changes failed the link tests.
They were a watch that ignores the count of downs or a lost report, and a delivery that ignores a failed report or prefers a down.
A send read the counts of the port and then queued its report.
A host that left between both steps left a report of the earlier link in the queue.
That report waited for the next host, and its completion fell on the delivery after it, so every later send took the outcome of the report before it.
The violated contract was the delivery rule of the board crate, which takes the next report that the host takes for the one in flight.
The link tests drive that rule with counts alone, and no host check ran the component, so no check saw a report outlive its link.
Each report carries the count of downs that its sender read since then, and the device task discards a report with another count before the next host arrives.
A discard changes no counter, because its sender already reads the changed count of downs, and a count would fall on the delivery after it.
The board tests reject a report of an earlier link that waits in the queue, reaches a host, or changes a counter.
They cover a departure, a suspend, and a return within one round of the device task.
Four temporary changes failed the cases.
They were a component without the comparison, a discard that counts a failure, the comparison at the send alone, and the discard alone.
Three temporary changes failed the foreign call tests.
They were a scan that counts the keyword inside a string, a scan that reads comments, and a gate without the check of stale calls.
The first gate test held no comment that names the keyword outside the directory, so the change that reads comments passed it.
Four temporary changes failed the sampling tests.
They were a rule without settle samples, a change that keeps an earlier count, settle samples that never end, and a refused sample that counts as taken.
The firmware gate failed while the firmware held no `knob` program, and the registry gate failed while its records named no firmware type.
The firmware sources have to keep the format of the formatter.
The fast gate formatted the root workspace alone, so one file of the bring-up program kept another import order.
The gate formats the firmware workspace too since then, and it failed on that file before the repair.
The script tests reject an unknown command, a missing or surplus argument, a malformed number, a number outside its range, and a script past its line limit.
The receipt tests build a small checkout in a temporary directory and run each suite there with commands that pass or fail.
The cover tests compare the covered files of each suite with their list, and they reject a path dependency that leaves the checkout or takes its source from the workspace.
The digest tests compare the digest with one written apart from the code.
They reject a digest that stays the same after a rename, an added file, or a byte that moves into the next file.
The run tests reject a pass without its receipt, a failed command that leaves an earlier pass in place, and a receipt after a change during the run.
The gate tests reject a missing receipt and a receipt without a pass.
They reject a receipt of another suite, another inventory, other covered files, other tool versions, or another count of containers.
They also reject a refusal after a change outside the covered files.
Those cases change the Dockerfile, the workspace manifest, a build output, and a fuzz target that the inventory doesn't name.
A command test runs `check-assurance` in that checkout and finds each suite and its cause in the refusal.
Thirteen temporary changes failed those tests.
Among them were a run that writes its receipt after a change, a digest in the order of path components, and an interpreter that covers an unnamed test.
The replay tests reject a log line without its time, a report with other bytes, a motor drive at another time, and two replays that differ.
They reject a log without the brightness commands of the panel or without a stored record.
They reject a `credentials` line with other lengths than the kept records.
They reject a log that shows the synthetic name or passphrase as text, in hexadecimal, or as a list of numbers.
A first fake that logged the record in hexadecimal failed that test.
Three temporary changes failed it too: every kept record logged as open, a line without the name length, and a forget that the fake never notes.
A replay of console lines keeps two brokers and forgets one, and its `broker` and `console` lines name the lengths and the ports alone.
It rejects a log that shows a synthetic host, user, or password as text, in hexadecimal, or as a list of numbers.
A fake that notes no kept broker failed it.
The replay test that requires each output in a script log first failed on the `broker` output, because no script kept a broker.
The radio script keeps and forgets a broker through the console since then.
A replay of console lines joins a network, keeps a broker, drops and raises the broker, lets Home Assistant come online, and forgets the broker.
Its `mqtt` lines name each step in order and never the synthetic host, user, password, network name, or passphrase.
The replay test of the outputs of the built-in scripts leaves `mqtt` out, because no built-in script keeps a broker.
The update line test finds the opened length, each write, the finish, the ask to start, and an abandon at a departure.
Its log lines came before the test, so a stub of the lines showed its failure first.
A departure that keeps the update failed it too.
They reject an image from a replay that showed no frame.
The plan tests reject an unknown option, a missing value, a repeated option, a file to write without a script, and a frame count without a window.
The input tests reject a turn from a wheel movement that holds no number and a panel point from a position past the panel.
Three temporary changes showed the runtime cases fail for their reason.
A stray log, a help rule for the first argument alone, and a plan that skips unknown options each failed their check once.
The changes were a link task without the link change check, a fault that lifts the finger, and a core that waits for the display.
A recipe that splits its arguments failed the simulator argument check, and a registry without one command failed the registry gate.

Temporary changes showed each build gate fail once.
The changes were two wires on one pin, a pin field with another wire, and a coprocessor wire that the generated configuration lacks.
They were also a drifted trace and a harness without a required section.

## Bounded verification

The [development reference](development.md#bounded-verification) describes the image, the inventory, and the four suites.
The project now checks nine proof harnesses, six fuzz targets, and twelve interpreter targets.
The mutation suite covers changes and complete transition files across five packages.

Reversing the host comparison in `app_task` made the panel draw on each idle tick.
Long waits kept each frame until the 2 GiB container ran out of memory.
`cargo-mutants` counted the process exit as a detection, but the container rejected the run.
Each runtime test now limits pending frame data to 64 MiB.
The bench reports a full queue before adding a frame to the log and frees space when the test collects the frames.
A separate test checks idle ticks as hosts connect and disconnect.

A mutation replaced multiplication with addition in the audio frame size.
The two channels each carry two bytes, so both calculations gave four bytes.
The board now uses the size of the stereo sample array.
A test packs and unpacks a stream with room for zero through fifteen bytes and checks that an incomplete frame changes no sample.

### Proof bounds

The [board harnesses](../../../../crates/p4knob-bsp/src/proofs.rs) check reconnection and the shared supply.
The reconnection harness compares three arbitrary 32-bit generations.
It checks a queued or armed report across a reset or departure and a late completion while the serial line changes connections.
Its [unwinding bound](https://model-checking.github.io/kani/tutorial-loop-unwinding.html) is 3, with four reachability conditions.
The serial queue harness starts with one arbitrary byte.
It checks that a departure or line closure clears the byte and that the reopened line rejects incoming and outgoing bytes from the earlier connection.
It uses a bound of 3 with two conditions.
A combined run exceeded the 2 GiB memory limit, so the queue and report proofs run in separate containers.
The supply harness tries five claims or releases on either slot with independent driver failures.
Its bound is 6, with four conditions.

The [core harnesses](../../../../crates/device-core/src/proofs.rs) test routing and activation with a bound of 3.
Routing covers every 32-bit generation, both link states, and two changes with two reachability conditions.
Activation checks every 32-bit length, progress up to a valid length, verification, and connection status with four conditions.
The knob harness checks either contact and arbitrary timing thresholds over five closed samples.
Time moves back between the second and third samples.
Its bound is 6, with two conditions.

The encoding and minute harnesses use a bound of 2.
The encoder takes every signed 16-bit count in each encoding with two conditions.
The minute harness takes every valid start minute and every signed 16-bit change with one condition.
The settings harness covers every valid combination of settings with a bound of 25 and one condition.

The migration run reached all 22 conditions.
Kani reported 31 unreachable checks.
Of the 31 checks, 30 covered arithmetic in `core` and `heapless`.
The remaining check concerns the endpoint mask for a pending report in `Usb::abandon`.
The serial queue harness has no pending report.
The reconnection harness exercises the mask with an armed report.
The power proof models driver outcomes and leaves voltage measurements to the board.
The reconnection proofs cover the stated transitions and leave longer sequences to the runtime tests.

### Earlier verification runs
The recorded pass ran on 2026-11-17 in the image `sha256:f6956a73834e81b0561186d11a1bfaf937aa9a3bce610cd5f646d640f99db66d`.
That image holds Kani 0.68.0, cargo-mutants 27.1.0, cargo-fuzz 0.13.2, and Miri on `nightly-2026-08-21`.
The pass ran on the 64-bit Arm architecture of the development host, and no other architecture has run the suites.

Kani verified each harness: 17 checks for the encodings, 12 for the minute of the day, and 919 with four unreachable for the settings record.
The encodings harness covers every `i16` count in each encoding, and the minute harness covers every valid minute with every `i16` move.
The settings harness covers every valid settings value under an unwinding bound of 24.
cargo-mutants tested 42 mutants of `crates/device-core/src/midi.rs` in four shards and caught 37 of them.
The build rejected the other five, because `Data` and `Packets` have no default value and the core has no allocator, so cargo-mutants counts them as unviable.
That mutation pass covered that one file, because a campaign over every crate would occupy the development host for hours.
Each fuzz target ran 100,000 times with seed 104 from an empty corpus, and none crashed.
The settings target reached 190 coverage points, the profile target 872, and the frame target 294.
An earlier pass with the same seed gave 853 and 295, so a coverage count describes one pass and not the seed.
Miri passed 46 tests in the `midi`, `record`, `settings`, and `tools` targets.
Under the interpreter, the rotation walk visits every seventh coordinate and the last one, and the native test visits every pixel.

The third format of the settings record ran the proofs, the fuzz targets, and the interpreter again on 2026-11-20.
That pass ran in the image `sha256:259eba47e888047bbe2e7d822fb5d6e1ce32b9a5b0158d50f865b4c0a15a5fb1`.
The same build file gave that image after the first one had left the container engine.
Kani verified the settings harness with 948 checks and four unreachable under an unwinding bound of 25.
It verified the two other harnesses with their earlier counts.
The settings target reached 196 coverage points, the profile target 880, and the frame target 295, and none crashed.
Miri passed 48 tests in the four targets.
The mutation pass didn't run again, because its file kept its bytes.

The fourth format of the settings record ran the proofs, the fuzz targets, and the interpreter again on 2026-11-20.
That pass ran in the image `sha256:cb51a4d4cba84842e9955dae90fe5e1d9874eb790cb5b852178b703ec219a80d`.
The same build file gave that image after the image of the third format had left the container engine.
Kani verified the settings harness with 979 checks and four unreachable under an unwinding bound of 25.
It verified the two other harnesses with their earlier counts.
The settings target reached 204 coverage points, the profile target 883, and the frame target 294, and none crashed.
Miri passed 49 tests in the four targets.

After the last feature change, the four suites ran again on 2026-11-21 in the image of the fourth format.
Kani verified the settings harness with 979 checks and four unreachable, and the suite passed in three containers.
cargo-mutants tested the 42 mutants of `crates/device-core/src/midi.rs` in four shards, caught 37, and counted the other five as unviable.
Each of the five fuzz targets ran 100,000 times with seed 104 from an empty corpus, and none crashed.
Miri passed the tests of the `midi`, `record`, `settings`, and `tools` targets in four containers.
`mise x -- just check-assurance` then passed with the four receipts.

Before the pass, each harness and each fuzz target ran once under a deliberate defect and failed.
The defects shifted the binary offset, dropped the Euclidean wrap of a minute, and inverted the armed byte of the settings record.
They also flipped the home byte of a profile and the format byte of a host message.

The credentials target joined the fuzz suite on 2026-11-20, and the suite ran its four targets 100,000 times each with seed 104 in the same image.
The credentials target reached 181 coverage points, and no target crashed.
Before that pass, the credentials target ran once with a decoder that kept bytes left over, and its round trip failed.
The fuzz suite wrote the first receipt, and later changes of its covered files left the receipt stale until the pass of 2026-11-21.
The update target joined the suite later on 2026-11-20, and the suite ran its five targets 100,000 times each with seed 104 without a crash.
The update target reached 33 coverage points, so its runs from an empty corpus stay in the checks of the image header.
The random test of the core reaches each class of verdict, and a corpus with the first bytes of a built image would carry the target past the header.
Before that pass, the update target ran once with a check that read past the header, and it stopped on the read.
The suite ran again after the credentials kinds joined the host link, and the frame target reached 288 coverage points without a crash.
After the update kinds joined, the frame target reached 321 coverage points without a crash.
The frame target also builds dial, value, step, press, gauge, and broker messages from its input, and the pass of 2026-11-21 ran it with those kinds.
The update target then also placed each input after a header, a segment header, and a descriptor magic that pass the checks.
The texts of the descriptor met fuzzed bytes, and the target reached 164 coverage points in place of 33.
It stopped on a descriptor read past the end of the descriptor, which a passing header alone reaches.
A check that took the character 127 as printable survived 100,000 runs of that target, because a sealed input reached the accepting path only with three ended texts.
The target now fills each sealed image with zero bytes up to 288 bytes, so a short input ends each text.
It then stopped on that check on its printable assertion, and its pass in the suite reached 170 coverage points.
Two runs under a temporary change failed in the container on an unclosed delimiter, while the same source compiled on the host.
Each container had started within seconds of an edit that changed the length of the file, and the same run compiled the edit after 90 seconds.
A stale view of the mounted file is the inferred cause, and two later probes that read the file right after such an edit saw the new bytes.
Each container of a suite now compares the covered files that it reads with the digest of the host before its tool runs.
The container builds `xtask` before that comparison, so a stale view that this build meets fails the build instead.
The receipt tests reject a run whose containers receive no digest or another digest than the receipt, and a comparison that accepts a changed covered file.
A command test runs the container step with a wrong digest and finds the refusal before any tool runs.
The fuzz suite ran with the comparison on 2026-11-20, and each of its five containers read the covered files that the host hashed.
The profile target first stayed green under the flipped home byte for 100,000 runs, because no input reached an accepted record.
Its coverage count still grew, and no target had run under a defect before.
It now also edits the body of the built-in desk profile, and it then caught a channel write that changes only channels from 3 upward.

Runs of the suites found seven more faults in the suites themselves.
The Debian 12 image built but couldn't start the Kani bundle, which needs version 2.39 of the C library, because the build never started the tool.
The build now starts each tool once, and the same start fails on the Debian 12 image.
Kani resolves an exact harness name with the path of its module, and the command test had checked the words alone.
A fuzz run kept its corpus in the checkout, so a later run started from untracked inputs, and the command test named no corpus.
Each mutation shard wrote its outcomes into the root of the checkout, where the next shard replaced them, and nothing checked the checkout after a run.
Each shard also copied 21.9 GB of build trees in nine minutes, and the shards stayed within the time limit, so only the shard log showed the size.
A sysroot that the image build prepared outside the project failed the interpreter runs, because no interpreter run followed that image change.
On 2026-11-21 the first mutation shard failed with `create output parent directory "target/mutants/shard-0"`.
cargo-mutants 27.1.0 makes the last component of its output path alone, and the checkout held no `target/mutants`.
The violated contract was the outcome directory of each shard, which the runner names and never made.
The command test checked the words of each command and not the directories that the commands write into.
The pass of 2026-11-17 found the directory in place, as the code of the tool implies, and no command of the project made it.
The runner now makes the parent of each output path before the first container, and a command test refuses an output path whose parent no suite directory names.
That test failed on its assertion with a stub before the directories existed.
The earlier passes over the encoder left mutants that kept the behavior: `>=` for `>` at the clamp and the sign, and `^` for `|` in a status byte and the sign bit.
The encoder now takes a range match and the packets take addition, and the encodings proof covers the rewrite.
`mise x -- just check-assurance` refuses a missing, failed, or stale receipt of each suite, and the plan's host image doesn't exist yet.
The passes of 2026-11-21 wrote the four receipts, and the gate refuses a suite again once one of its covered files changes.
After the repairs of the two reviews, the four suites ran again on 2026-11-21 in the image of the fourth format.
The run took a detached worktree at the commit of the congestion repair, so its receipts stayed out of the repair commits.
The later repairs left the covered files of the core, the fuzz package, and both lockfiles as they were, and the gate accepted the receipts in the checkout.
The proofs passed in three containers, and the six fuzz targets, `app_events` among them, ran 100,000 times each without a crash.
Miri passed the tests of its four targets, and cargo-mutants caught 37 of the 42 mutants of the instrument encoder and counted the other five as unviable.
The repair of the core radio after the fourth review changed covered files, so the four suites ran a third time from a detached worktree at that repair.
The later repairs left the covered files as they were, and every suite passed with the same counts as before.
A sample of cargo-mutants over the radio module of the core tested its 92 mutants in two bounded containers on 2026-11-21, and 24 survived.
Twenty-three survivors changed the derived address, and the tests had checked each address as static, distinct, and valid, without its bytes.
One of those mutants couldn't change any output, because the derivation cleared the bits that it set next.
The violated contract was the address of each slot, which a host keeps with its bond, so each later build has to derive the same bytes.
The tests now pin the address of each slot and count for chips that exercise each moved byte and both adjustments of the random part.
The derivation now sets the static bits in one operation.
The last survivor dropped the link on an unsecured event without a link, which would have marked the next link as dropping until its loss.
A test now shows that such an event asks nothing and that the next link secures.
A rerun over the new tests caught 82 of the 89 mutants and counted the other seven as unviable, with no timeout.
A mutant took about 8 s to build and test in a container of two processors.
A container of the suite also spends about 95 s on the build of the xtask and the unmutated baseline.
The new tests changed covered files, so the four suites ran a fourth time from a detached worktree at that commit.
Every suite passed with the same counts as before, and the run took 48 minutes in 17 containers.
A survey of every mutant of the core then found mutants whose tests fail after 20 to 30 s while other projects load the host.
The default lower bound of 20 s on the test timeout reported them as timeouts.
A rerun with 120 s stopped at the limit of its container, so its partial outcomes count as no evidence.
A rerun at 60 s in four completed containers caught each of the three, along with every mutant of the wait after failed joins.
The mutation suite now takes round-robin sharding, so the slow mutants of one function spread across the shards.
It also sets the lower bound of the test timeout to 60 s, and its command test failed on the earlier words.
The survey ran each of the 2,118 mutants of the core at `91528cc` in 72 round-robin shards, two containers at a time, and every shard completed.
It caught 1,621 mutants, counted 389 as unviable, and left 83 missed and 25 timed out.
The survivors fell into four families: comparisons whose equal case changes nothing, counted loops that a mutant stops forever, compile-time loops, and boundaries that no test reached.
Local issues 156 to 165 repaired the families with tests or rewrites.
A bounded rerun of each changed function caught every mutant or counted it as unviable.
The rewrites removed two compile-time assertions whose properties tests check, the guard of the press, and the bit form of the owed releases.
In `angle.rs`, `Angle::after` and `sines` left one survivor each.
In `app.rs`, `App::pass` and `App::repair` left one each, `App::press` left three, and `App::complete` left seven.
In `binding.rs`, `Profile::changed` left one, and `diagnostics.rs` left one in `per_second`.
The debug forms of `Host`, `Secret`, `Broker`, and `LineBuffer` in `broker.rs` and `console.rs` left one each.
In `hid.rs`, `Axis::clamped` left two, and `Buttons::with` and `Payload::of` left one each.
In `host.rs`, `Dial::share` left five and `Dial::with_value` left two.
In `input/contact.rs`, `Contact::swipe` left three and `Panel::contains` left one.
In `input/knob.rs`, a guard of `KnobDecoder::sample` left one.
In `input/target.rs`, `Target::shortest_side` left one and `Target::lies_on` left seven.
In `layout.rs`, the clamps of `ring`, `grid`, and `page` left one each, `list` left three, and `pixel_at` left four.
In `profile.rs`, `write_layer` left one and the constant of the flags left three.
In `pump.rs`, the getter of the longest run left two, `Owed::with` left one, and `ReportPump::queue` left two.
In `settings.rs`, `Setting::with` left one and the compile-time loop of the quiet times left six.
In `sound.rs`, `Voice::sample` left one and `samples_of` left two.
In `tools.rs`, `passed` and `Tools::advance` left one each, and `Countdown::start` and `Tools::step` left two each.
In `update.rs`, `Revision::full` left two, and in `wifi.rs`, `wait_after` left two.
The timeouts came from `Profile::assemble`, `PeakLevel::of`, `KeyboardReport::chord`, `Gestures::follow`, `Target::contains`, `Target::lies_on`, and two mutants of `Panel::contains`.
More timeouts came from `ring`, `grid`, `page`, `hit`, `NodeName::of`, `Owed::every`, `Owed::take`, `Setting::nearest`, and two mutants of `crc32`.
The last ones came from `Voice::next`, `Voice::length`, `Voice::fill`, two mutants of `samples_of`, the minutes of a day, and `Tools::fire`.
The profile action of local issue 175 changed covered files, so the four suites ran a fifth time in the checkout on 2026-11-30.
Every suite passed in 17 containers.
The later commits left the covered files as they were, and `mise x -- just check-assurance` accepted the four receipts.
The survey over every mutant of the core ran on 2026-12-01 at `81b557f`, after a permission to occupy the development host.
It ran cargo-mutants 27.1.0 directly on the development host with six jobs, outside a bounded container.
It kept the lower bound of 60 s on the test timeout and left out `proofs.rs`, which no test builds.
It listed 1,989 mutants and took three hours.
It caught 1,616, counted 369 as unviable, and left four missed and none timed out.
`App::repair` kept the highlight on the gauges row of the tool list after a holdings event without gauges.
A mutant that returns `Some(1)` from `ToolRows::position` hid the same move.
The violated contract was the tool list, whose highlight leaves a row that the list stops showing.
The tests checked that move on the wireless list alone.
`App::complete` opened the system list at a pull from the top while a host dial showed.
The violated contract was the host dial, on which a path does nothing, and no test pulled from the top over a dial.
`App::hold` queued a held stroke without a link when `&&` replaced `||` in its guard.
The rerun showed that stroke going out after the releases of the returned link.
The violated contract was the hold, which leaves no report without a link.
The case of the lost link stopped reaching the guard once the clock took the place of a layer without a host.
Its step then reached the clock, so the case kept passing.
The case now takes a layer that a tap for Home Assistant keeps in view without a host, and it checks that view before its step.
A new test moves the highlight off the gauges row, another pulls from the top over a dial, and the system tests pin the place of each tool row.
A bounded rerun of the 32 mutants of the four functions caught each one within 2 minutes.
The inventory now names every source file of the core except `proofs.rs` in 60 shards.
The fast gate refuses a source file of the core that the inventory leaves out, and its test failed before the refusal existed.
The four suites then ran over the new inventory at `176c6a3` on 2026-12-01, in the image `sha256:cb51a4d4cba84842e9955dae90fe5e1d9874eb790cb5b852178b703ec219a80d`.
The mutation suite tested the 1,989 mutants in 60 containers within 2 hours and 13 minutes.
It caught 1,620, counted 369 as unviable, and left none missed or timed out.
The proofs passed in 3 containers, the fuzz targets in 6, and the interpreter in 4.
`mise x -- just check-assurance` accepted the four receipts.
A suite over every mutant would have refused the receipt at each core edit until a run of more than two hours ended.
Local issue 212 turned the mutation suite into a run over the core lines that changed since the commit of the last campaign.
The campaign receipt names `176c6a3` and carries the fields of the pass above.
A bounded run of a diff that touches one comment selected no mutant and ended within 1 s.
A diff that touches one guard of `handover` selected its four mutants in a listing.
The diff of the core sources across the three feature commits before `81b557f` selected 71 mutants.
One bounded container tested them in 3 minutes and 57 seconds, caught 58, and counted 13 as unviable.
The four suites then ran over the inventory with the base in 5 minutes.
The mutation suite found an empty diff, because no core source changed after `176c6a3`.
`mise x -- just check-assurance` accepted the four receipts and the campaign receipt.
A review of the profile action found that the core task handed its slot to the selection signal, which it reads only once no event waits.
An event that waited behind the action would then have run under the earlier profile and counted its slot from the earlier one.
The violated contract was the profile action, which selects from the slot in use and lets go of every key before a later event.
The core task now takes the slot before it reads the next event.
The bench input task yields between two events, so the runtime case of two queued steps passed before the change as well, and the repair rests on the poll order of the selection.
The same review found that the profile constructor accepted a profile action that names a slot past 3, which the encoder wrote and the decoder refused.
The violated contract was the record, whose decoder takes every record that the encoder writes.
The host text refused such a slot and the fuzz generator names no profile action, so no check built one.
The constructor now refuses that slot for a binding and for a soft key, and the test of both refusals failed first.
That refusal changed covered files again, so the four suites ran a sixth time in the checkout on 2026-11-30 and passed in 17 containers within 9 minutes.
The same review left three points undecided.
A host that enables confirmations for an input report makes the profile ask for one at each send, and a congested stack may then confirm one send twice.
The repair of the confirmation status pairs each send with one confirmation, so a second one would fall on the next send, and no source shows when the stack sends it.
The USB component checks that a report still counts before it sends the report, so a report that its sender abandons between the two still reaches the host.
The binding of the USB port states that window, and the next down and up lead with the releases.
The present looks at the end of a copy every 250 µs, and the executor and the time driver of the chip decide the real interval.
The issue of the owed selection names a case that fails before the change, while its case passed before the change, as its commit states.

## Completion before device delivery

Separate published requirements, executed software checks, and measurements from the delivered unit.
Keep unrun, failed, inconclusive, and physically unverified checks distinct.

### Rust transport migration

The [device measurements](../../../../docs/acceptance/device-measurements.toml) cover startup, repeated writes, USB, and the console.
With a full millisecond between radio packets, all 44 starts on `5a71762` reached the radio on the first attempt.
The earlier watchdog reset still has no confirmed cause.
Host tests and the emulator can't measure the physical bus.

The [startup proposal](../../../../docs/adr/pace-the-second-core-during-scheduler-startup.md) covers the faults before the main task on framework 6.1.
A check of the last boot can miss an earlier fault followed by an automatic reset.
Count all resets and faults and check the executable digest and source line on each attempt.
With a pause between scheduler checks, one diagnostic build started 32 times and the other started 12 times without a fault.
A change in the layout of the executable could also affect the fault rate.

The Mac negotiated a USB link at 480 megabits per second with both normal programs.
The descriptor checks cover all five interfaces and the 171 bytes of the report descriptor.
The trial sent release reports for three input types and one `Note Off` message.
A physical USB connection at 12 megabits per second remains untested.

The board rejected an image without its digest and returned to the previous program after both an explicit rejection and a reset before confirmation.
The Mac then sent the complete app through `knobctl update` and read the same profile.
The [device session](../../../../docs/usage/first-flash.md#update-over-the-cable) describes how to check the running image after a reset.

The three builds read the card before and after radio startup without a pin conflict.
The time server and broker for the socket checks ran on the board.
The checks cover scanning for networks and Bluetooth devices.
Joining a network, using external servers, pairing a Bluetooth host, and judging sound and vibration quality remain open.

### Earlier device checks

The earlier checks below describe the firmware and the remaining questions at the time of each run.
Use the [device record](../../../../docs/acceptance/device-measurements.toml) for later results and the firmware that produced them.

Before publication, the steps of the hosted check workflow ran in `ubuntu:24.04` containers from a fresh clone.
Under amd64 emulation, two command tests saw a missing program as exit status 127, and both passed in a native arm64 container.
The trace gate then failed on a leak of the panel harness, and it passed once the harness kept its panels.
The receipt gate passed in a full clone without the container engine.
The first hosted run of the check workflow passed on `main` at `16f5c82` in 4 minutes 39 seconds.
A second run at the same commit passed in 3 minutes 42 seconds, after the repository limited its actions to the two that the workflow takes.
The simulator program built and linked in a Linux container without window system packages.
Its window found no display there, so the window stays untried on Linux.
No device has shown a brightness, a tick strength, or a turned frame, and none has stored a record.
No device has signaled a firing of `Alarm`, and no session has measured how far the set minute lies from the minute of a host clock.
No device has sent an instrument message, and no host has matched the three encodings with its relative modes.
The assistant session gave the topics and the payloads of the dial from the bench to a broker and a Home Assistant in local containers.
An automation there ran at each clockwise detent, and no device has published the dial yet.
No radio has joined a network with the stored credentials.
The coprocessor started under the `knob` program in the first device session, while no session has seen a join, a lost link, or an answer of the time protocol client.
No session has seen the ask an hour after an answer or the ask 2 s after a failed one.
No session has seen which lines of the closed Wi-Fi library name the network, or whether the stack of 16 KiB holds the radio thread.
No session has joined a network whose name isn't UTF-8 text, or seen how long the driver takes to report a left network.
No device has kept credentials from `knobctl` in its storage partition.
No device has taken an image from `knobctl update`, and no session has measured the stack of the update thread while the framework checks a finished image.
The emulator variant holds no update slot, so an update there fails at its opening.
The refusal of a zero octet in a network name rests on the layout of the station configuration.
No session has shown how the closed Wi-Fi library reads a name with a zero octet.
No device has written an image over the air.
No device has confirmed an updated image, and no device has returned to the image before an update.
The blob write of the vendored service crate erased the key of a record before it wrote the new blob, which an independent review found.
A failed write or a reset between the two steps would have lost the record while the adapter reported a refusal of the new one.
The violated contract was the refusal of a store port, which leaves the record before it in place.
No host test runs a store adapter, and the emulated runs never fail a write, so no check met the erase.
The same review found that both report adapters broke the promise of the report port that a send completes once the host took the report.
The radio adapter answered a send once its thread queue took the report, so a report that the stack refused counted as sent.
A full queue answered a lost link while the link stayed up, so no down followed the loss.
The cable adapter missed a bus reset, which drops the report in the endpoint without a callback, so its send would never have ended.
The bench tests drive the runtime through fake ports that keep the promise, and no host test runs an adapter, so no check met either break.
The link rules of the board crate now decide the readiness, the falls of a reported level, and the loss, and the component cases run a bus reset.
The same review found that the broker, radio, and Wi-Fi adapters dropped a control order that a full queue refused, with a log line alone.
A dropped stop would have left the earlier broker client connected, and a dropped leave would have kept the device on a network after a forget.
A dropped choice or pairing would have left the radio thread on the earlier generation, so the port would have dropped every later change of the link.
The violated contracts were the start, stop, choice, pairing, and leave of the ports, which each promise the effect that they name.
No host test runs an adapter, and the bench fakes take every order at once, so no check met a full queue.
The held order rule of the board crate now keeps the last refused control order, and its tests run a full queue, a later order, and an ended thread.
A review of that repair found that the Wi-Fi port cleared the held leave at each join, before it knew whether the join entered the queue.
A refused join would then have left neither a leave nor a join on the way, so the device would have stayed on the network that the core left.
The port now clears the held leave once a join enters the queue.
A review of the report link repair found that the USB stack marks the device configured before the callback that counts the down of the configuration.
A read of the cable port between the two would have found it ready with the count of the earlier configuration.
The link would then have shown an up, a down, and an up again.
The violated contract was the change rule of the link, which reports each departure and each return once.
The earlier component cases ran the configuration and its callback in one step, so no case read the port between them.
The component now holds the readiness back until the callback ran.
A case reads the port in that window, after a bus reset, across a suspend, and after a reset at the end of a suspend.
The first review found that the clock adapter read the timer before it entered the critical section of the clock rule.
A reading that a newer reading of another context overtook would have entered the rule late, and the rule would have taken it as a step back.
The violated contract was the timebase, whose instants follow the timer and never move backward.
No host test runs the adapter from two contexts, and the clock rule takes each reading as given, so no check met the order.
The first review found that the radio thread advertised the first slot at its start, before it read the stored choice that the runtime queued.
A host bonded to the first slot could have reconnected then, and the radio would have judged it by the stored slot.
The violated contract was the choice of the radio port, which carries the reports to the chosen host alone.
The core tests began each case from a radio that the thread had already advertised, and no host test runs the thread, so no check met the window.
A second review found that a pairing replaced a held choice of the radio port and would have paired the earlier host.
The violated contract was the pairing of the radio port, which forgets the bond of the chosen host alone.
Each pairing order now carries the host that the port chose last.
A third review found that the thread took that choice before each pairing, and the core radio ends a waiting pairing at a choice.
A second press of the pairing row would then have advertised the earlier count of the slot for a few milliseconds.
Its bonded host could have reconnected and bonded again once the pairing resumed, and a replaced choice of another host opened the same gap.
The violated contract was the pairing of the radio port, whose advertising keeps the earlier host out of the slot.
The core tests take one event at a time, and no host test runs the thread, so no check met the two advertisings of one order.
The tests of the pairing steps of the board crate came first, and the steps keep the advertising of the pairing alone.
The same review found that a congested Bluetooth stack would have started a loop of downs, ups, and refused releases without a pause.
The adapter counted each refusal as a lost report at once, while a congested stack refuses a notification for a moment.
The violated contract was the report port, which counts a report as lost only when the link can't deliver it.
The thread now offers a refused report again for up to 250 ms, and no host test runs the adapter or the stack, so no check met a congestion.
A later read of the input profile found that it ends the wait of a send at the confirmation of the stack and ignores its status.
The stack drops a notification on a channel that was already congested and names the drop as busy, so a dropped release counted as taken.
The violated contract was the report port, which counts a report as sent only once the link carries it.
No host test runs the profile or the stack, and the thread trusted the return of the profile, so no check met the status.
The callback of the stack now keeps each status, and the tests of the confirmation rule of the board crate failed first.
The first device session saw a running slot of state `valid`, and no session has seen a device confirm an unverified image.
The first review found that the radio thread addressed a disconnect to the peer of the last security event.
A central that connected and never secured the link would have kept it, and the moved slot would have stayed silent until that central left.
The violated contract was the choice and the pairing of the radio port, which drop the link of the earlier host before the radio moves.
The finding first counted as a limit of the framework, because the events of the input profile name no address, but the connection event of the stack names one.
No host test runs the thread, and the bench radio moves without an address, so no check met the stale peer.
The tests of the central rule of the board crate came first, and the thread now takes the address of the connection event.
No check executes the callback that keeps the address, because the emulated runs start no coprocessor.
A later read found that the thread asked the stack once to drop that central and logged a refused ask.
The core then waited for a loss that never came, so the moved slot stayed silent until the central left on its own.
The violated contract was the choice and the pairing of the radio port, as in the record before.
No host test runs the thread, and the bench radio takes every disconnect at once, so no check met a refused ask.
The thread now asks again each second while that central stays, and the tests of the drop rule of the board crate failed first.
A read of that repair found that the thread carried out an order before it read the events that arrived meanwhile.
A choice or a pairing that met a waiting connection found the core radio without a link, so the core would have advertised the moved slot.
The connected central would have stayed, and an empty moved slot would have bonded a host that never asked to pair.
The violated contract was the choice and the pairing of the radio port, as in the record before.
The thread now reads the events before each order, and no host test runs the thread, so no test shows the order of its steps.
A fourth review found three paths by which the earlier host of a slot could still bond in a moved slot or at a new count.
The core judged every security event by its present state.
A stored key that completed after a choice or a pairing asked to drop its link then met the moved state.
A central that connected to the earlier advertising before its stop reached the core only after the move.
A loss read in the pass of a pairing order advertised the earlier count for a few milliseconds before the pairing advertised the next count.
The violated contract was the choice and the pairing of the radio port, as in the records before.
The core tests took each security event on a link that the core still served, and no host test runs the thread, so no check met the paths.
A link that the core asked to drop now secures nothing until its loss, and the thread drops a central that it finds after the stop of an advertising.
The core tests of both rules failed first, and a fourth path, a second central under the first one, needs a controller state that no source names.
A last read of the repairs found that the stack reports a connection to the profile only after the stop of the advertising and the version and feature exchange.
The look for a central right after the stop could then miss a central that connected to the earlier advertising.
The thread now waits 500 ms between the stop and the look before a moved state.
No source bounds the exchange, so the wait narrows the window without a proof.
No host test runs the thread, and the emulated runs start no coprocessor, so no check runs the wait.
A read of the wait found that the look read the central that held the link at that moment.
A central that connected, secured, and left during the wait left its events in the queues, and the look found no central.
The core would then have taken that security in the moved state, and a host of another slot would have moved its bond to the chosen slot.
The violated contract was the choice and the pairing of the radio port, as in the records before.
No host test runs the thread, so no check met the sequence.
The look now also counts a connection that the profile reported and the thread hasn't handed to the core.
The rule of the look sits in the board crate, and its test failed on the earlier rule.
The read also found that the profile learns of a connection at the first of three exchanges of the link.
Those are the first data, the change of encryption, and the end of the version and feature exchange, and the references had named the last.
Each exchange takes a round trip of the link layer, and the specification permits connection intervals up to 4 s.
A central at a long interval can still reach the profile after the look, so that window stays open.
One read of the pairing code of the stack in the framework release `v5.5.6` found that the input profile starts the security of each connection.
The stack then completes a pairing that the central answers, and it raises no security request for the radio to refuse.
A slot with a bond refuses a pairing when the central starts it before the profile.
In the other order, the core drops the link at its security event, and the stack keeps the keys of the peer.
The built configuration keeps 15 bonds, and the stack evicts the oldest disconnected bond beyond that, so strangers could evict the bond of a slot host.
The stack keeps one bond for each peer, so a host of another slot that pairs at a bonded slot loses the keys of its own slot.
The core still lists that host in its own slot.
The violated contract was the refusal of a pairing at a slot with a bond, which the references and the host address record stated.
No read had covered the pairing code of the stack, and no test runs the thread, so no check met the order.
The defect stays open, because a repair that forgets a dropped peer needs the stack to report the same address at a pairing and at a reconnection.
No source shows that for a central with a resolvable private address, and a mismatch would delete the bond of a slot host.
The thread now marks the bond of each slot host as excepted from the eviction of the stack, so strangers evict strangers first.
The test of the protection rule of the board crate failed first, and the mark deletes no keys.
The mark fails for an address under which the stack keeps no bond, so a host that the stack keeps under another address stays open to eviction.
The framework release `v6.1` offers no such mark, so its variant keeps the eviction of the stack unchanged.
The overwrite of the keys of a host of another slot stays open.
The first device session records whether a Mac sends a security request and which address the stack reports at each event.
The variant on the framework release `v6.1` stays unread on this point.
Both reviews found that the broker thread dropped a connected client without the retained `offline` of the knob.
A stop that waited on a full queue followed an `offline` that the same queue had refused, and a profile write ended the run without that message.
The violated contract was the availability of the knob, whose retained status names `offline` whenever no client holds its connection.
No host test runs the broker adapter, and the bench broker takes every message at once, so no check met either path.
The second review found that a cable delivery had no bound, so a host that never polled the input endpoint would have held the report task for good.
The violated contract was the report port, which counts a report that the link can't deliver as lost.
The delivery rule of the board crate now counts a report that waits one second as lost, and its test came first.
A third review found that the repair measured that wait on the raw instant of `embassy-time`, whose `elapsed` panics when the timer falls below the start.
A detent spins the motor while its report waits, and the spinning motor can step the timer back by seconds, so the chip could have restarted.
The time synchronization measured its wait the same way, and the radio port and thread took their deadlines from the raw instant of the standard library.
The violated contract was the rule of the hardware reference that every decision on time bears a timestamp that moves backward.
The test of the rule passes the wait as a number, no host test runs an adapter, and no gate refused a raw instant, so no check met the panic.
The lint configuration of the firmware now refuses both raw instants outside the clock module.
Before the repair, the lint run of the firmware library failed on nine readings outside that module.
A fourth review found that a wait of the clock turned its instant into a timer reading once, when it armed.
A wait that armed inside a step would have ended at the repair of the step.
A motor pulse that armed at the start of a spin could then have ended at once.
The violated contract was the wait of the timebase, which ends once the clock reaches its instant.
The tests of the clock rule converted an instant under a step that stays and never under a repair after the wait armed.
The wait rule of the board crate came with a test that failed first, and each wait now arms again after each wake until the clock reaches its instant.
The fourth review also found that the network time port read the universal time from the system time of the framework.
The client computes the boot time from the same timer when it sets the time.
A reply that it handled inside a step would then have left the universal time ahead by the step until the next synchronization.
The lint configuration refused the raw instants and not the system time, so no gate met the reading.
The port now takes the time that the client set from its callback with the clock instant of the callback.
The lint configuration refuses the system time of the standard library, and its run failed on the port before the change.
The firmware configuration copied the root rules by hand, so a rule that the root configuration gained later would have missed the firmware.
The fast gate now refuses a firmware configuration that lacks a disallowed type or method of the root configuration, and its tests failed first.
The third review also found that the USB component never learned of a loss that the delivery limit decided.
The late completion of that report would have completed the next delivery, and a host that never polls would have filled the report queue.
Every later send would then have failed at once, and the report task would have traded downs, ups, and releases without a wait.
The violated contracts were the report port, which completes a send once the host took that report, and the bound of a host that never polls.
The stub of the endpoint was always ready, so no component case held a report behind a busy endpoint.
A slow host of the stub now holds the endpoint, and the cases of an abandonment failed before the adapter abandoned each lost report.
The third review also found that the stack closes every endpoint at the start of a bus reset and reports the reset at its end.
The cable port stayed ready for those 10 to 50 ms, so each report of the window would have shown a down and an up of its own.
The violated contract was the change rule of the link, which reports each departure and each return once.
The case of the bus reset ran the reset and its end in one step, so no case sent a report inside the window.
A refused report then ended the readiness until the next configuration, and its case failed before that change.
The fifth review reverted that repair, as the record below states, and a later hold of the refused report closed the window again.
The third review also found that a set refused by the full instrument queue counted nowhere, although the count of dropped sets promises it.
A host that stops reading the instrument stream fills that queue, so the USB sheet would have shown no drop while every set dropped.
The violated contract was that count, which the sheet shows.
The case of the full queue checked the refusal and not the count, and the case of the count failed before the component counted the refusal.
A fifth review found that the pinned stack also refuses a report after a host clears a halt of the input endpoint.
The clear leaves the claim of the endpoint set, and no reset or configuration follows.
The end of the readiness at a refusal then would have held the cable link down and refused every instrument set until the next plug-in.
An abandoned press that waited in the endpoint could then have reached the host with no release after it.
The same review found that the component stamped the endpoint before the stack accepted a report, so a late completion counted for a refused report.
The violated contracts were the change rule of the link and the report port, and the case of the refusal had modeled the reset window alone.
A refusal again counts as a failure and ends no readiness, and only an accepted report stamps the endpoint.
The cases of both failed before the change, and a bus reset again showed a down and an up for each report that its window refused.
A later repair let the device task hold a refused report and offer it again at each later round while the report still counts.
The end of the reset ends the readiness through the event hook, so the held report drops with the one down of the reset.
A refusal counts nowhere since then, and a report that the stack keeps refusing waits for the delivery limit of its sender.
The cases of a refusal in the window, a held report that its sender abandoned, and a report behind a held one failed before the hold.
No session has reset the bus of a device while a report waited.
The same review found that the device task discarded a queued instrument set of an earlier link without a count.
The violated contract was the count of dropped sets, which promises every set that found no host.
The cases of a set from before a down checked the stream and not the count, and the case of the count failed before the device task counted the set.
The second review found that a refused set of instrument packets counted nowhere, although the count of dropped sets promises to include it.
It also found that a report in the input endpoint survived a suspend, and its late completion would have counted as the completion of the next delivery.
The violated contracts were that count and the report port, and the component cases had taken the uncounted refusal for the expected outcome and modeled no completion.
The second review also found that the bench fake of the instrument port took packets without a USB host.
The instrument cases then proved a delivery that the firmware no longer makes.
The fake now refuses such a set, and the instrument cases bring the USB link up first.
The same review found that the serial adapter moved its count of departures back for a chunk that a departure had yet to empty from the queue.
The adapter would then have reported the loss up to three times and passed the bytes of the program that left.
The violated contract was the byte channel, which promises one loss for each departure and no byte of an earlier program for a later reader.
The same review found that the USB component queued a set of instrument packets while no host held the instrument interface.
The violated contract was the instrument port, which promises a refusal with nothing queued then.
No host test runs the serial adapter, and the component cases took the queued set for the expected outcome, so no check met either break.
The chunk rule of the board crate and a component case of the refusal now cover both.
The guide first named `state=unknown` for the first start after a console write, a reading of the update API alone.
The bootloader writes a valid entry for the first update slot when it starts that slot from blank update data, so the guide names `state=valid` since then.
No check reads the bootloader or a device, so the wrong line passed every gate until a reading of the bootloader source.
The descriptor of every built image names the project `libespidf`, so the check can't tell the `knob` program from the bring-up program.
No session has seen the instrument interface on a Mac or the stream of a host app that reads it.
No device has shown the USB sheet, so no session has compared its counters with the reports that a host took.
A last read of the cable repairs found a defect of the pinned stack.
A host that sets and then clears a halt of the input endpoint leaves the claim of that endpoint set.
The stall flushes the armed report without a completion, and the clear removes the busy and stalled bits alone.
The stack then refuses every later report while the port reads ready.
The cable link then shows a down and an up for each report until the next reset or configuration.
Ordinary hosts set no halt on an interrupt input endpoint, so compliance tools and raw requests trigger it.
The component first left it open, because a release of the claim reaches into the interface that the stack gives its class drivers.
The device task now releases the claim of the ready endpoint before each report, because it alone claims that endpoint, inside each send.
The stack releases only a claim without a busy endpoint, and the pinned release fixes that interface.
The component cases now model the claim, and the case of a cleared halt failed before the release.
No session has set a halt on a device.
No device has shown the card page or mounted a card through the card component, and no session has shared regulator channel 4 with the radio.
No device has shown the host link page or the profiles page, so no session has compared their lines with what `knobctl` sent and wrote.
No device has shown the dial of a host or the sheet `Gauges`, and no hand has turned the knob under a dial of a host.
No session has run `knobctl dial` with a device or the window of the simulator, and no session has run the daemon to send gauges.
A program that a signal ends sends no close, so the dial closes on the device through the departure alone, which no session has shown on a Mac.
No device has kept a broker in its storage partition, and no session has typed a broker on the console of a device or sent one with `knobctl broker`.
No device has connected to a broker, and the client of the framework has run in no build that reached a broker.
No device has shown the audio page, so no session has compared its path and its counters with what an ear heard.
No device has shown the microphones page, so no session knows which slot of the stream carries which microphone.
No device has shown the program page, so no session has compared its lines with the start line and the status statements of the console.
The coprocessor started under the `knob` program in the first device session, while no radio link has come up, so no host has taken a report over the radio.
No device has advertised a slot address, and no host has bonded to the device.
No session has seen a host reconnect after a change of slot, or the earlier host stay out of a pairing.
A move waits for the answers of the releases to the previous host as each send of the link task does, and the radio port ends that wait as a loss after 5 s.
A runtime case holds the answers, shows the radio staying, and shows it moving after a loss of the releases.
No device has taken a step of the input codec, so no session has seen the input path run.
No run has read a frame through the firmware stream adapter, and no session knows what a stopped input codec leaves on the data in wire.
No device has shown a page of soft keys, and no host has taken a report of a soft key from a device.
No Mac has shown what it does with the keys F16 to F19.
No Mac has shown the app switcher under a hold, and none has taken Command with the Left arrow key without a switcher.
No hand has turned the knob with a finger at rest on the panel.
No device has run the `knob` program, and no host test runs the sampler or the board module.
No device has shown the resting level of the `PWR` key, the period of the sampler callback, or a queue under a stalled thread.
The panel and bus adapters drive their reset lines, and no device has shown either chip leave its reset under the `knob` program.
The display link never arrives on the emulated chip, because the emulator reports no locked clock generator, so the panel task faults there and the other tasks run.
The emulated chip holds no external memory, and an early frame of 434,312 bytes stopped the program there with a failed allocation.
The frame takes its memory when the link arrives since then.
No device has shown a frame from that program.
No device has shown how long a copy of a frame takes, whether a present tears, or whether the panel takes a command while the stream runs.
The present waited for the copy with a semaphore take that had no time limit, so a copy that never completed would have stopped every device task.
The violated contract was the fault of the panel port, which ends the display task alone and lets the other tasks run.
No host test runs the adapter, and the emulated chip never reaches a present, so no check met the wait.
The present now looks for the end of the copy between waits of the clock and faults after 100 ms, and the tests of the copy rule of the board crate failed first.
No device has shown a copy that outlasted the limit.
No host has configured the device under that program, so no host has taken a report from the link adapter.
No session has shown the delay of a report, the suspend of a host, or a quick departure and return of a cable.
No hand has felt a tick from the motor adapter, and no device has shown the timer guard restore a counter.
No hand has felt the signal of an end, and no device has shown a clock with a time from a host.
No ear has heard a sound, and no device has played a buffer of the stream, because the emulated chip sends none.
No host test runs the stream adapter or the codec transfers of the bus adapter, so the compiler alone has checked both.
No device has shown that the codec plays the frames of the stream in the format of its format step.
No run has shown the bus adapter refuse the codec after a stream that failed to start.
The saved stream driver asks for an interrupt that runs during a flash write under an option that the build leaves off.
The interrupt that clears and queues a played buffer waits for each flash write for that reason.
No source read so far states what the driver does when a write outlasts one buffer time, and no device has shown a sound during a store write.
The option requires its callbacks in memory that stays readable during a flash write, and the vendored hardware layer places its callback elsewhere.
No device has taken a step of the playback codec, so no session has shown a start or a pop at the amplifier switch.
No session has shown a loudness or the lag of the stream.
The tones of a signal play while the motor spins, when the timer of the chip can step back.
The audio task holds the output path up to an instant of that timer, so a step back lengthens the hold, and no device has shown by how much.
No device has shown that the panel takes the display-off command over the display link, so no session has seen a quiet panel go dark.
No device has shown the oscillator flag clear after a write, and no session has shown which variant of the real-time clock the unit carries.
No device has shown a battery percentage or a charge mode through the power manager, and no session has shown the delivered battery.
No device has shown the address of the motion sensor, a lift that wakes the panel, or the readings of a desk under typing.
No device has shown a frame at an offset, and no session has seen whether the frame of a step shows on a dim panel.
No device has shown the bus sheet, so no session has compared its bytes with the data sheets of the chips.
The emulator models no motor, so its run shows the guard start and no repair.
The emulator holds no device at the address of the capacitive controller, so the bus task faults and starts again there.
No device has given a contact through the bus adapter, and no session has shown the timing of its bus transfers.
No hand has shown whether a finger comes to rest and turns the knob within the `LongPress` time, before the ring menu opens.
No session has shown what a host does while a contact that never ends keeps Command down.
No Mac has shown that it takes the modifiers of a hold in a report of their own before the first key.
No device has kept a setting across a restart, and no session has shown the wear of the storage partition.
No program has talked to a device over the serial interface, and no session has shown the line state that a program on a Mac sets.
No test opens a serial port in raw mode, and no session has run `knobctl` on a Mac with a device or the window of the simulator.
No session has run the daemon with a device, and no test spawns the macOS tools or a host action command.
No device has loaded a profile from a slot or restarted after a profile write.
No run has decoded a full profile record on the main stack, neither at the start nor under the future.
The emulated chip holds no stored record and no serial interface.
The main stack grew from 16 KiB to 32 KiB for that decode, and the bound of the future stayed at 4 KiB.
The host size of the future, which counts eight bytes for each pointer, reached 4,096 bytes with the clock and 4,192 bytes with the battery.
The main stack then grew to 40 KiB, so the bound of an eighth became 5 KiB, and the emulated chip gave 3,408 bytes with the battery.
The motion sensor brought the host size to 4,272 bytes and the emulated size to 3,464 bytes.
The bus sheet brought the host size to 4,376 bytes and the emulated size to 3,576 bytes.
The `Alarm` tool brought the host size to 4,448 bytes and the emulated size to 3,640 bytes.
The instrument effect brought the host size to 4,464 bytes and the emulated size to 3,656 bytes.
The instrument port brought the host size to 4,560 bytes and the emulated size to 3,664 bytes.
The USB sheet brought the host size to 4,696 bytes and the emulated size to 3,736 bytes, which leaves 424 bytes under the bound.
The main stack then grew to 64 KiB, so the bound of an eighth became 8 KiB, as the [stack record](../../../../docs/adr/give-the-main-stack-64-kib-and-keep-the-task-future-at-an-eighth.md) decides.
Two emulated runs kept 49,736 and 49,752 of the 65,536 bytes of the main stack free during the start and the first seconds of the tasks.
No console shows the stack after a profile write, because the host link takes the other plug orientation.
The card page brought the host size to 4,848 bytes and the emulated size to 3,872 bytes.
The card adapter, which holds the wires of the slot, brought the emulated size to 3,976 bytes.
The counters of the host link brought the host size to 4,952 bytes and the emulated size to 4,072 bytes.
The audio task, with its buffer of 160 samples, brought the host size to 5,848 bytes and the emulated size to 4,648 bytes.
The stream adapter and the amplifier line of the bus adapter brought the emulated size to 4,712 bytes.
The counters of the audio page brought the host size to 5,992 bytes and the emulated size to 4,832 bytes.
The microphones page and the drains of the input channel brought the host size to 6,208 bytes and the emulated size to 4,936 bytes.
The program page brought the host size to 6,448 bytes and the emulated size to 5,136 bytes.
The radio link brought the host size to 6,600 bytes and the emulated size to 5,144 bytes.
The releases of a handover brought the host size to 6,664 bytes and the emulated size to 5,192 bytes.
The radio host brought the host size to 6,840 bytes and the emulated size to 5,224 bytes.
The pairing brought the host size to 6,928 bytes and the emulated size to 5,240 bytes.
The credentials store brought the host size to 7,000 bytes, and the emulated size stayed at 5,240 bytes.
The storage adapter of the credentials brought the emulated size to 5,264 bytes.
The free main stack after the emulated run fell from 48,220 to 45,368 bytes with that adapter, and earlier runs varied by about 100 bytes.
The update slots brought the host size to 7,088 bytes and the emulated size to 5,344 bytes, and the free main stack read 47,852 bytes.
The shared state of the tasks, 1,208 bytes on the host, then left the run future, which the caller now lends it to.
The host size of the future fell to 5,888 bytes and the emulated size to 4,392 bytes.
The size test bounds the future and the shared state together at 8,192 bytes.
The test failed with 7,096 and 1,208 bytes while `run` still built its own shared state.
The `knob` program keeps the shared state in the frame beside the future, so the main stack holds both as before.
The network task and its ports brought the host size of the future to 6,296 bytes and the shared state to 1,248 bytes.
The two took 7,544 of the 8,192 bytes of the bound.
The emulated size rose to 4,712 bytes, and the free main stack read 48,236 bytes.
The radio parts brought the host size of the future to 6,320 bytes, and the shared state stayed at 1,248 bytes.
The two took 7,568 of the 8,192 bytes of the bound.
The emulated size rose to 4,744 bytes, and the free main stack read 48,172 bytes.
The console task and its port brought the host size of the future to 6,648 bytes, so the future and the shared state took 7,896 bytes.
The emulated size rose to 4,880 bytes, and the free main stack read 47,692 bytes.
The Bluetooth adapter brought the emulated size to 4,984 bytes, and the free main stack read 47,820 bytes.
The dial and the gauges of a host brought the host size of the future to 6,904 bytes and the shared state to 1,376 bytes.
The two passed the bound by 88 bytes, and the size test failed.
The display task had copied the scene of 232 bytes into the futures of two of its steps, which borrow it since then.
The host size of the future fell to 6,528 bytes, so the two take 7,904 of the 8,192 bytes of the bound.
The emulated size fell to 4,904 bytes, and the free main stack read 47,480 bytes.
The broker store brought the host size of the future to 6,608 bytes, so the future and the shared state take 7,984 bytes.
The broker task brought the host size of the future to 6,760 bytes and the shared state to 1,488 bytes, and the size test failed by 56 bytes.
The core task had kept the effects of a transition of 128 bytes across its wait on the outbox, and they end before that wait since then.
The host size of the future fell to 6,632 bytes, so the two take 8,120 of the 8,192 bytes of the bound.
The emulated size rose to 5,008 bytes, and the free main stack read 47,292 bytes.
The confirmation of the image kept the emulated size at 5,008 bytes, and the free main stack read 46,876 bytes.
Later work brought the emulated size to 5,608 bytes before the bounded copy of a frame.
The bounded copy brought the emulated size to 5,672 bytes, and the free main stack read 44,712 bytes.
The emulator reported 5,768 bytes for the task future and 1,160 for the shared state before and after a radio restart.
The sum of 6,928 bytes left 1,264 bytes under the limit.
The compiler rejected a test buffer of 8,192 bytes when it added the shared state.
The [device record](../../../../docs/acceptance/device-measurements.toml) holds observations from a device session and starts without any.
The [first device session](../../../../docs/usage/first-flash.md) page orders the open checks of this section into the steps of one session.
