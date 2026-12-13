use super::{change, element, listen, press, send, window};
use crate::{Drag, Gesture, Location, Moves, Position, project};
use std::cell::Cell;
use wasm_bindgen::{JsCast, JsValue, closure::Closure};
use web_sys::{Element, HtmlElement, PointerEvent};

const MOVE_MS: i32 = 30;
thread_local! {
    static DRAG: Cell<Drag> = Cell::default();
    static MOVES: Cell<Moves> = Cell::default();
    static TIMER: Cell<Option<i32>> = const { Cell::new(None) };
    static FLUSH: Closure<dyn FnMut()> = Closure::new(|| {
        TIMER.set(None);
        if let Some(line) = change(&MOVES, Moves::flush) {
            send(line);
        }
    });
}

fn place(event: &PointerEvent) -> Result<Location, JsValue> {
    let bounds = element("device")?.get_bounding_client_rect();
    project(
        f64::from(event.client_x()),
        f64::from(event.client_y()),
        bounds.left(),
        bounds.top(),
        bounds.width(),
    )
    .ok_or(JsValue::NULL)
}

fn show(point: Position) -> Result<(), JsValue> {
    let contact = element("contact")?;
    contact.set_attribute("cx", &point.x.to_string())?;
    contact.set_attribute("cy", &point.y.to_string())?;
    contact.set_attribute("visibility", "visible")
}

fn down(event: PointerEvent) -> Result<(), JsValue> {
    let Some(hit) = place(&event)?.hit() else {
        return Ok(());
    };
    let id = event.pointer_id();
    let device = element("device")?.dyn_into::<HtmlElement>()?;
    let Some(start) = change(&DRAG, |drag| drag.start(id, hit)) else {
        return Ok(());
    };
    event.prevent_default();
    if let Err(error) = device.focus().and_then(|()| device.set_pointer_capture(id)) {
        change(&DRAG, |drag| drag.release(id));
        return Err(error);
    }
    if let Gesture::Contact(point) = start {
        show(point)?;
        send(point.line());
    }
    Ok(())
}

fn moved(event: PointerEvent) -> Result<(), JsValue> {
    let location = place(&event)?;
    let action = change(&DRAG, |drag| {
        drag.update(event.pointer_id(), location.point(), location.angle())
    });
    match action {
        Some(Gesture::Move(point)) => {
            show(point)?;
            if change(&MOVES, |moves| moves.hold(point)) {
                match FLUSH.with(|flush| {
                    window()?.set_timeout_with_callback_and_timeout_and_arguments_0(
                        flush.as_ref().unchecked_ref(),
                        MOVE_MS,
                    )
                }) {
                    Ok(timer) => TIMER.set(Some(timer)),
                    Err(error) => {
                        change(&MOVES, Moves::cancel);
                        return Err(error);
                    }
                }
            }
        }
        Some(Gesture::Turn(count)) => {
            let line = if count > 0 { "turn cw" } else { "turn ccw" };
            for _ in 0..count.unsigned_abs() {
                press(line)?;
            }
        }
        None | Some(Gesture::Capture | Gesture::Contact(_) | Gesture::Lift) => {}
    }
    Ok(())
}

fn release(event: PointerEvent) -> Result<(), JsValue> {
    if change(&DRAG, |drag| drag.release(event.pointer_id())) == Some(Gesture::Lift) {
        if let Some(timer) = TIMER.take() {
            window()?.clear_timeout_with_handle(timer);
        }
        send(change(&MOVES, Moves::lift).to_owned());
        element("contact")?.set_attribute("visibility", "hidden")?;
    }
    Ok(())
}

pub(super) fn install(device: &Element) -> Result<(), JsValue> {
    listen(device, "pointerdown", |event| down(event.dyn_into()?))?;
    listen(device, "pointermove", |event| moved(event.dyn_into()?))?;
    for kind in ["pointerup", "pointercancel", "lostpointercapture"] {
        listen(device, kind, |event| release(event.dyn_into()?))?;
    }
    Ok(())
}
