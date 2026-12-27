//! The start on a web page, and files from its server.

use eframe::wasm_bindgen::JsCast as _;
use wasm_bindgen_futures::JsFuture;

/// The id of the canvas in `index.html`.
const CANVAS: &str = "lab";

/// Gets a file that lies beside the page.
pub async fn fetch(path: &str) -> Result<Vec<u8>, String> {
    let address: Vec<String> = path.split('/').map(encoded).collect();
    let window = web_sys::window().ok_or("there is no window")?;
    let failed = |e: eframe::wasm_bindgen::JsValue| format!("{e:?}");
    let answer = JsFuture::from(window.fetch_with_str(&address.join("/"))).await;
    let answer: web_sys::Response = answer.map_err(failed)?.dyn_into().map_err(failed)?;
    if !answer.ok() {
        return Err(format!("the server answers {}", answer.status()));
    }
    let content = JsFuture::from(answer.array_buffer().map_err(failed)?).await;
    Ok(js_sys::Uint8Array::new(&content.map_err(failed)?).to_vec())
}

fn encoded(word: &str) -> String {
    js_sys::encode_uri_component(word).into()
}

/// Starts the lab. `?project=` and a part of a name opens that project.
pub fn start() {
    let Some(window) = web_sys::window() else {
        return;
    };
    let Some(page) = window.document() else {
        return;
    };
    let query = window.location().search().unwrap_or_default();
    let canvas = page.get_element_by_id(CANVAS);
    let canvas = canvas.and_then(|c| c.dyn_into::<web_sys::HtmlCanvasElement>().ok());
    wasm_bindgen_futures::spawn_local(async move {
        let started = match canvas {
            Some(canvas) => {
                let options = eframe::WebOptions {
                    depth_buffer: 24,
                    ..eframe::WebOptions::default()
                };
                let make: eframe::AppCreator<'static> =
                    Box::new(move |cc| Ok(Box::new(crate::App::new(&cc.egui_ctx, &words(&query)))));
                let started = eframe::WebRunner::new().start(canvas, options, make).await;
                started.map_err(|e| format!("{e:?}"))
            }
            None => Err(format!("the page has no canvas named {CANVAS}")),
        };
        if let Some(message) = page.get_element_by_id("message") {
            message.set_text_content(started.err().as_deref());
        }
    });
}

/// The values of a query, such as `?project=openlog&view=3d`, as `name=value`.
fn words(query: &str) -> Vec<String> {
    let query = query.trim_start_matches('?').split('&');
    let plain = |word: &str| {
        let decoded = js_sys::decode_uri_component(word).map(String::from);
        decoded.unwrap_or_else(|_| word.to_owned())
    };
    query.map(plain).collect()
}
