---
date: 2026-12-13
---

# Keep simulator input in Rust

## Status

Proposed.

## Context

The [loopback server](show-the-simulator-in-a-browser-through-a-loopback-server.md) runs the device tasks on the host.
The desktop window and browser need separate input adapters.
Both adapters need input tests without a graphical session.

## Decision

Use [winit](https://docs.rs/winit/latest/winit/platform/pump_events/trait.EventLoopExtPumpEvents.html) and [softbuffer](https://docs.rs/softbuffer/latest/softbuffer/struct.Surface.html) for desktop events and frames.
Translate [pointer events](https://www.w3.org/TR/pointerevents/) into ordered requests in WebAssembly.
Use the [Deno target](https://wasm-bindgen.github.io/wasm-bindgen/reference/deployment.html#deno) of the pinned `wasm-bindgen` generator.
Its output starts the Rust module on import through [WebAssembly.instantiateStreaming](https://developer.mozilla.org/en-US/docs/WebAssembly/Reference/JavaScript_interface/instantiateStreaming_static).
The server sends the module as `application/wasm`.

## Alternatives

The previous script avoided a build step but kept input rules in two languages.
Moving the bench into the browser would replace the host task loop.

## Consequences

Browser startup needs the WebAssembly target and a matching generator.
The browser needs JavaScript to load the module and call platform APIs.

## Confirmation

Compare input sequences and replay logs.
Compare both responses with the files from the generator.
Reject bindings that require Deno or Node.js.
Reject handwritten scripts in the page.
Revisit the bindings when browsers can run the module and its platform calls directly.
