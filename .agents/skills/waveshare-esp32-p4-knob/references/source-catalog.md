# Preserved source catalog

The [source inventory](sources.toml) lists every saved file with its publisher address, license, and digest.
Files from the publisher's example repository live under [upstream/knob](upstream/knob) at commit `7671170de4f5fe04ae9c9a9273f6b6119eb7fb0b`.
Files from the publisher's board definition repository live under [upstream/boards](upstream/boards) at commit `0740b975b0fa5c9706b2f898856673be9298c2a6`.
Both repositories use the Apache License 2.0, and each saved tree includes its license text.
Files of the panel driver live under [upstream/esp_lcd_co5300](upstream/esp_lcd_co5300) at release 2.0.2, commit `91aeb7fb41e8a3e76aeb21371f9f83711c74cf3f` of the Espressif solution repository.
Files of the capacitive controller driver live under [upstream/esp_lcd_touch_cst9217](upstream/esp_lcd_touch_cst9217) at release 2.0.0, commit `9daffb7168b3c093a330da700988a22092294eef` of the publisher's component repository.
Files of the generic controller layer live under [upstream/esp_lcd_touch](upstream/esp_lcd_touch) at release 1.2.1, commit `c927778a85eed239dd403c1719d4f543ad56e693` of the Espressif board support repository.
Files of the framework live under [upstream/esp-idf](upstream/esp-idf) at release `v5.5.6`, commit `880a203ae603d08a94d06aa01e0d6761958e5e9e`.
Those four trees use the Apache License 2.0, and each one includes its license text.
The component registry labels the controller driver's license as custom, and its license text is the Apache License 2.0.
The saved files of the three drivers equal the files of their registry archives.
The audio codec component uses a license that limits it to Espressif products, so the catalog saves none of its files.
The inventory names the files of release 2.0.0-beta5 that both codec traces compile, each under `unsaved_file` with its digest.
Those files come from commit `4462f991e28c0ed41db0dda735e1291db4252ff5` of the Espressif audio device repository, and they equal the files of the registry archive of that release.
The trace command retrieves them into `target/unsaved-sources`, which the repository ignores, and that tree includes the license text.

The framework tree also holds the sources of the framework pages of the drivers that the firmware uses, under `docs/en`.
Its copyrights page places the original sources of the repository under the Apache License 2.0, and the catalog takes the page sources as such sources.
The tree holds the interface of the input device component that the firmware calls.
It holds the scheduler settings and the tick conversion of the scheduler kernel, which carries its own license text under the `MIT` identifier.
The source of the boot mode page of the flashing tool lives under [upstream/esptool](upstream/esptool) at release `v5.6.0`.
The readme of that repository releases the readme and the attached source code under `GPL-2.0-or-later`.
The catalog takes the documentation sources as part of that source code, and the saved tree keeps the readme and the license text.
Pages of the chip errata of the ESP32-P4 and the ESP32 live under [upstream/esp-chip-errata](upstream/esp-chip-errata).
They come from commit `6701c0562a072244ac4a7908ef9fab3b6265e4af`, whose readme places the documentation under the Creative Commons Attribution Share Alike 4.0 license.
That tree keeps the license text, the readme, and the disclaimer and copyright notice of the publisher.
It keeps the revision identification of both chips, the summary of the ESP32-P4, and the one description that the part facts cite.
The other description pages that the summary links stay unsaved.
The readme, radio firmware header, and license text of release 0.4.0 of the coprocessor link component live under [upstream/esp-extconn](upstream/esp-extconn).

The [private copy manifest](private-copies.toml) lists each source whose terms keep its bytes out of the repository.
Those sources are the publisher's store and documentation pages, the data sheets of the parts, and the read files and the registry archive of the codec component.
Each record names the address, the license or terms, the digest, and the place of one copy on the development machine.
It also names the Internet Archive capture of its address when one existed on 2026-11-20.
The [part facts](parts.md) restate the facts of each part and link the record of each source.

The pin configuration, the peripheral and device definitions, and the transport configuration establish pin ownership.
The knob and vibration services establish switch timing and motor control.
The side key example establishes how long a key level has to hold.
The display bring-up and the board helper establish panel timing, brightness control, and the capacitive controller protocol.
The boot sequence establishes how the coprocessor starts.
The power, clock, and motion sensor examples establish bus addresses and bus speeds.
The panel driver establishes the reset, start, brightness, and display switch sequences.
The controller driver establishes the start sequence, the report layout, and the retry numbers.
The generic layer establishes how the publisher's build mirrors a position.
The framework files establish the bytes of each bus transfer, the command numbers, and the operations of the pixel stream panel.
They also establish the clock sources and the Philips format of the audio stream, the write rule of its driver, and the leader and the follower of a pair.
The clock data sheets establish the registers of the real-time clock, its free byte, its oscillator flag, and the one access of each time transfer.
The playback codec driver establishes the open, format, start, and stop sequences of the output path and the place of the amplifier switch in them.
The input codec driver establishes the open, format, start, and stop sequences of the input path and the register that its start writes back.
The label parser of the component establishes which inputs the labels of the saved device definition select.
The device layer of the codec component establishes the order of those calls, and its bus control establishes the address form and the framing of a transfer.
The framework pages establish the bus speeds, the stream formats, the card host slots, the regulator channels, and the storage limits.
The scheduler settings and the tick conversion establish how long a short wait lasts.
The boot mode page and the data sheet of the chip establish the levels that select download mode.
The errata pages establish how to read the chip revision and which errata each revision carries.
The part data sheets establish the addresses, registers, and limits that the part facts restate.
