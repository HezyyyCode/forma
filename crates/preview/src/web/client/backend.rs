//! The event loop owns one backend. Live frames come from HTTP, exported
//! workbenches call the linked project directly, without a JS session proxy.
use super::data::{Frame, Info, Snapshot};
use crate::{PreviewApp, PreviewDownload, PreviewSession, protocol::Request};
use forma_model::Rect;
use forma_render::Damage;
use leptos::prelude::*;
use wasm_bindgen::{Clamped, JsCast, JsValue};
use web_sys::{CanvasRenderingContext2d, HtmlAnchorElement, HtmlCanvasElement, ImageData};

pub(super) trait Backend: 'static {
    const LIVE: bool;
    async fn info(&self) -> Result<Info, String>;
    async fn render(&mut self) -> Result<String, String>;
    async fn input(&mut self, request: Request) -> Result<String, String>;
    async fn pixels(
        &mut self,
        area: Rect,
        density: u32,
        viewport: crate::PreviewViewport,
    ) -> Result<ImageData, String>;
    async fn export(&self, id: &str) -> Result<ImageData, String>;
}

pub(super) struct Offline<A: PreviewApp> {
    pub session: PreviewSession<A>,
    pub buffer: Vec<u8>,
}

impl<A: PreviewApp> Backend for Offline<A> {
    const LIVE: bool = false;

    async fn info(&self) -> Result<Info, String> {
        Ok(self.session.describe())
    }
    async fn render(&mut self) -> Result<String, String> {
        self.session.render()
    }
    async fn input(&mut self, request: Request) -> Result<String, String> {
        self.session.apply_request(request)
    }

    async fn pixels(
        &mut self,
        area: Rect,
        density: u32,
        viewport: crate::PreviewViewport,
    ) -> Result<ImageData, String> {
        let w = area.width as u32 * density;
        let h = area.height as u32 * density;
        let size = w
            .checked_mul(h)
            .and_then(|n| n.checked_mul(4))
            .ok_or("invalid region")?;
        self.buffer.resize(size as usize, 0);
        self.session
            .viewport_pixels_into(area, &mut self.buffer, viewport)?;
        ImageData::new_with_u8_clamped_array_and_sh(Clamped(&self.buffer), w, h)
            .map_err(|e| js_error(&e))
    }

    async fn export(&self, id: &str) -> Result<ImageData, String> {
        let (w, h, bytes) = self.session.export_rgba(id)?.ok_or("export unavailable")?;
        ImageData::new_with_u8_clamped_array_and_sh(Clamped(&bytes), w.into(), h.into())
            .map_err(|e| js_error(&e))
    }
}

fn js_error(error: &JsValue) -> String {
    format!("{error:?}")
}

#[cfg(feature = "server")]
pub(super) use http::Live;

#[cfg(feature = "server")]
mod http {
    use super::super::parse;
    use super::*;
    use gloo_net::http::{Request as Http, Response};
    use js_sys::Uint8ClampedArray;
    use wasm_bindgen_futures::JsFuture;

    pub(in super::super) struct Live;

    async fn checked(response: Result<Response, gloo_net::Error>) -> Result<Response, String> {
        let response = response.map_err(|e| e.to_string())?;
        if response.ok() {
            Ok(response)
        } else {
            let text = response
                .text()
                .await
                .unwrap_or_else(|_| response.status_text());
            Err(serde_json::from_str::<serde_json::Value>(&text)
                .ok()
                .and_then(|value| value["error"].as_str().map(str::to_owned))
                .unwrap_or(text))
        }
    }

    async fn body(response: Result<Response, gloo_net::Error>) -> Result<String, String> {
        checked(response)
            .await?
            .text()
            .await
            .map_err(|e| e.to_string())
    }

    async fn bytes(path: &str) -> Result<JsValue, String> {
        let response: web_sys::Response = checked(Http::get(path).send().await).await?.into();
        JsFuture::from(response.array_buffer().map_err(|e| js_error(&e))?)
            .await
            .map_err(|e| js_error(&e))
    }

    impl Backend for Live {
        const LIVE: bool = true;

        async fn info(&self) -> Result<Info, String> {
            parse(&body(Http::get("/api/info").send().await).await?)
        }

        async fn render(&mut self) -> Result<String, String> {
            body(Http::post("/api/render").send().await).await
        }

        async fn input(&mut self, request: Request) -> Result<String, String> {
            let json = serde_json::to_string(&request).map_err(|e| e.to_string())?;
            let request = Http::post("/api/input")
                .header("Content-Type", "application/json")
                .body(json)
                .map_err(|e| e.to_string())?;
            body(request.send().await).await
        }

        async fn pixels(
            &mut self,
            area: Rect,
            density: u32,
            viewport: crate::PreviewViewport,
        ) -> Result<ImageData, String> {
            let Rect {
                left,
                top,
                width,
                height,
            } = area;
            let buffer = bytes(&format!(
                "/api/pixels?x={left}&y={top}&w={width}&h={height}&viewport={}",
                viewport.label()
            ))
            .await?;
            // ImageData can hold a view of the fetch buffer. Do not copy into WASM.
            ImageData::new_with_js_u8_clamped_array_and_sh(
                &Uint8ClampedArray::new(&buffer),
                width as u32 * density,
                height as u32 * density,
            )
            .map_err(|e| js_error(&e))
        }

        async fn export(&self, id: &str) -> Result<ImageData, String> {
            let buffer = bytes(&format!(
                "/api/export?id={}",
                js_sys::encode_uri_component(id)
            ))
            .await?;
            let data = Uint8ClampedArray::new(&buffer);
            if data.length() < 4 {
                return Err("missing image dimensions".into());
            }
            let w = u16::from_le_bytes([data.get_index(0), data.get_index(1)]);
            let h = u16::from_le_bytes([data.get_index(2), data.get_index(3)]);
            ImageData::new_with_js_u8_clamped_array_and_sh(
                &data.subarray(4, data.length()),
                w.into(),
                h.into(),
            )
            .map_err(|e| js_error(&e))
        }
    }
}

pub(super) fn context(canvas: &HtmlCanvasElement) -> Result<CanvasRenderingContext2d, String> {
    canvas
        .get_context("2d")
        .map_err(|e| js_error(&e))?
        .and_then(|ctx| ctx.dyn_into().ok())
        .ok_or_else(|| "Canvas unavailable".into())
}

pub(super) async fn paint(
    backend: &mut impl Backend,
    snapshot: &Snapshot,
    force: bool,
    viewport: crate::PreviewViewport,
) -> Result<(), String> {
    let Some(frame) = &snapshot.frame else {
        return Ok(());
    };
    let canvas = super::element::<HtmlCanvasElement>("image").ok_or("missing canvas")?;
    let Frame { density, .. } = *frame;
    let uses_canvas = snapshot.presentation.uses_canvas();
    let screen = if uses_canvas {
        viewport.bounds()
    } else {
        frame.bounds()
    };
    let (width, height) = (screen.width as u16, screen.height as u16);
    let scale = u32::from(density);
    let (w, h) = (u32::from(width) * scale, u32::from(height) * scale);
    let resized = (canvas.width(), canvas.height()) != (w, h);
    if resized {
        canvas.set_width(w);
        canvas.set_height(h);
    }
    let full = [screen];
    let regions: &[Rect] = match &snapshot.damage {
        _ if resized || force => &full,
        Damage::Full => &full,
        Damage::Regions(areas) => areas,
        Damage::None => return Ok(()),
    };
    let context = context(&canvas)?;
    for &area in regions {
        let area = if uses_canvas && area != screen && viewport != crate::PreviewViewport::Wide {
            viewport.damage(area)
        } else {
            area
        };
        let pixels = backend.pixels(area, scale, viewport).await?;
        context
            .put_image_data(
                &pixels,
                f64::from(area.left) * f64::from(scale),
                f64::from(area.top) * f64::from(scale),
            )
            .map_err(|e| js_error(&e))?;
    }
    Ok(())
}

pub(super) async fn download(backend: &impl Backend, item: &PreviewDownload) -> Result<(), String> {
    let pixels = backend.export(&item.id).await?;
    let canvas = document()
        .create_element("canvas")
        .map_err(|e| js_error(&e))?
        .unchecked_into::<HtmlCanvasElement>();
    canvas.set_width(pixels.width());
    canvas.set_height(pixels.height());
    context(&canvas)?
        .put_image_data(&pixels, 0., 0.)
        .map_err(|e| js_error(&e))?;
    let link = document()
        .create_element("a")
        .map_err(|e| js_error(&e))?
        .unchecked_into::<HtmlAnchorElement>();
    link.set_download(&item.filename);
    link.set_href(&canvas.to_data_url().map_err(|e| js_error(&e))?);
    link.click();
    Ok(())
}
