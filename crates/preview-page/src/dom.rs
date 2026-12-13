use crate::{Feed, SHOWN_LINES};
use wasm_bindgen::{JsCast, JsValue, closure::Closure, prelude::wasm_bindgen};
use wasm_bindgen_futures::{JsFuture, spawn_local};
use web_sys::{Document, Element, Response, Window};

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
    poll(Feed::default());
    Ok(())
}
