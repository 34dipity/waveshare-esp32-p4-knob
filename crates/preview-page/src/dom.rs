mod pointer;

use crate::{CENTER, Controls, DETENT, Feed, Outbox, SHOWN_LINES, shortcut};
use std::{cell::Cell, thread::LocalKey};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{
    AddEventListenerOptions, Document, Element, Event, Headers, KeyboardEvent, RequestInit,
    Response, WheelEvent, Window,
};

const POLL_MS: i32 = 50;

fn window() -> Result<Window, JsValue> {
    web_sys::window().ok_or(JsValue::NULL)
}

fn document() -> Result<Document, JsValue> {
    window()?.document().ok_or(JsValue::NULL)
}

fn element(name: &str) -> Result<Element, JsValue> {
    document()?
        .get_element_by_id(name)
        .ok_or_else(|| JsValue::from_str(name))
}

fn status(message: &str) {
    if let Ok(line) = element("status") {
        line.set_text_content(Some(message));
    }
}

async fn text(response: &Response) -> Result<String, JsValue> {
    JsFuture::from(response.text()?)
        .await?
        .as_string()
        .ok_or(JsValue::NULL)
}

async fn refresh(feed: &mut Feed) -> Result<(), JsValue> {
    let response: Response = JsFuture::from(window()?.fetch_with_str(&feed.address()))
        .await?
        .dyn_into()?;
    if !response.ok() {
        return Err(JsValue::NULL);
    }
    let update = feed.read(&text(&response).await?).ok_or(JsValue::NULL)?;
    let log = element("log")?;
    if !update.lines.is_empty() {
        let document = document()?;
        for line in update.lines {
            let item = document.create_element("li")?;
            item.set_text_content(Some(&line));
            log.append_child(&item)?;
        }
        while log.child_element_count() as usize > SHOWN_LINES {
            let first = log.first_element_child().ok_or(JsValue::NULL)?;
            first.remove();
        }
        log.set_scroll_top(log.scroll_height());
    }
    if let Some(frame) = update.frame {
        element("frame")?.set_attribute("src", &frame)?;
    }
    Ok(())
}

fn poll(mut feed: Feed) {
    spawn_local(async move {
        if refresh(&mut feed).await.is_ok() {
            status("Connected to the simulator.");
        } else {
            status("The simulator stopped, so the page shows its last state.");
        }
        if let Ok(window) = window() {
            let callback = Closure::once_into_js(move || poll(feed));
            if window
                .set_timeout_with_callback_and_timeout_and_arguments_0(
                    callback.unchecked_ref(),
                    POLL_MS,
                )
                .is_err()
            {
                status("The page could not schedule a refresh.");
            }
        }
    });
}

#[wasm_bindgen(start)]
pub fn start() -> Result<(), JsValue> {
    ticks()?;
    let device = element("device")?;
    controls(&device)?;
    pointer::install(&device)?;
    poll(Feed::default());
    Ok(())
}

thread_local! {
    static CONTROLS: Cell<Controls> = Cell::default();
    static REQUESTS: Cell<Outbox> = Cell::default();
}

fn change<T: Default + 'static, R>(
    key: &'static LocalKey<Cell<T>>,
    edit: impl FnOnce(&mut T) -> R,
) -> R {
    let mut value = key.take();
    let result = edit(&mut value);
    key.set(value);
    result
}

async fn post(line: &str) -> Result<(), JsValue> {
    let headers = Headers::new()?;
    headers.set("X-Knob-Input", "1")?;
    headers.set("Content-Type", "text/plain")?;
    let request = RequestInit::new();
    request.set_method("POST");
    request.set_body_opt_str(Some(line));
    request.set_headers_headers(&headers);
    let response: Response = JsFuture::from(window()?.fetch_with_str_and_init("/input", &request))
        .await?
        .dyn_into()?;
    if !response.ok() {
        status(&format!(
            "The simulator refused an input: {}",
            text(&response).await?
        ));
    }
    Ok(())
}

fn send(line: String) {
    if let Some(first) = change(&REQUESTS, |queue| queue.submit(line)) {
        spawn_local(async move {
            let mut queued = Some(first);
            while let Some(line) = queued {
                if post(&line).await.is_err() {
                    status("The simulator stopped, so the page can't send inputs.");
                }
                queued = change(&REQUESTS, Outbox::finish);
            }
        });
    }
}

fn listen(
    target: &Element,
    kind: &str,
    mut handle: impl FnMut(Event) -> Result<(), JsValue> + 'static,
) -> Result<(), JsValue> {
    let callback = Closure::<dyn FnMut(Event)>::own_aborting(move |event| {
        if handle(event).is_err() {
            status("The page could not process an input.");
        }
    })
    .into_js_value();
    let options = AddEventListenerOptions::new();
    options.set_passive(false);
    target.add_event_listener_with_callback_and_add_event_listener_options(
        kind,
        callback.unchecked_ref(),
        &options,
    )
}

fn ticks() -> Result<(), JsValue> {
    let dial = element("dial")?;
    let document = document()?;
    for index in 0..(360.0 / DETENT) as u32 {
        let tick = document.create_element_ns(Some("http://www.w3.org/2000/svg"), "line")?;
        let angle = (f64::from(index) * DETENT).to_radians();
        let (sin, cos) = angle.sin_cos();
        let inner = if index == 0 { 242.0 } else { 252.0 };
        tick.set_attribute("x1", &(CENTER + inner * sin).to_string())?;
        tick.set_attribute("y1", &(CENTER - inner * cos).to_string())?;
        tick.set_attribute("x2", &(CENTER + 270.0 * sin).to_string())?;
        tick.set_attribute("y2", &(CENTER - 270.0 * cos).to_string())?;
        tick.set_attribute("stroke", "currentColor")?;
        tick.set_attribute("stroke-width", if index == 0 { "6" } else { "2" })?;
        dial.append_child(&tick)?;
    }
    Ok(())
}

fn rotate() -> Result<(), JsValue> {
    let degrees = CONTROLS.get().degrees();
    element("dial")?.set_attribute("transform", &format!("rotate({degrees} {CENTER} {CENTER})"))
}

fn press(line: &str) -> Result<(), JsValue> {
    let command = change(&CONTROLS, |controls| controls.press(line));
    if line == "link" {
        element("link")?.set_attribute(
            "aria-pressed",
            if command == "link up" {
                "true"
            } else {
                "false"
            },
        )?;
    }
    send(command.to_owned());
    rotate()
}

fn controls(device: &Element) -> Result<(), JsValue> {
    listen(device, "wheel", |event| {
        let event = event.dyn_into::<WheelEvent>()?;
        event.prevent_default();
        if let Some(line) = change(&CONTROLS, |controls| {
            controls.wheel(event.delta_y(), event.delta_mode())
        }) {
            send(line);
            rotate()?;
        }
        Ok(())
    })?;
    listen(device, "keydown", |event| {
        let event = event.dyn_into::<KeyboardEvent>()?;
        if let Some(line) = shortcut(
            &event.key(),
            event.alt_key() || event.ctrl_key() || event.meta_key(),
        ) {
            event.prevent_default();
            press(line)?;
        }
        Ok(())
    })?;
    let buttons = document()?.query_selector_all("button[data-input]")?;
    for index in 0..buttons.length() {
        let button = buttons
            .item(index)
            .ok_or(JsValue::NULL)?
            .dyn_into::<Element>()?;
        let line = button.get_attribute("data-input").ok_or(JsValue::NULL)?;
        listen(&button, "click", move |_| press(&line))?;
    }
    listen(&element("link")?, "click", |_| press("link"))
}
