//! Decode the request once. Only session operations cross the worker queue.

use super::http::{Request, Response};
use crate::{PreviewApp, PreviewSession, session::PixelRequest};
use forma_model::Rect;

pub(super) enum Route {
    Index,
    Module,
    Favicon,
    Events,
    Session(Operation),
}

pub(super) enum Operation {
    Info,
    Render,
    Pixels {
        viewport: crate::PreviewViewport,
        x: u16,
        y: u16,
        w: u16,
        h: u16,
    },
    Export(String),
    Input(Request),
}

pub(super) fn parse(request: Request, module_path: &str) -> Result<Route, Response> {
    let mut parts = request.line()?.split_whitespace();
    let method = parts
        .next()
        .ok_or_else(|| Response::err("400 Bad Request", "missing method"))?;
    let target = parts
        .next()
        .ok_or_else(|| Response::err("400 Bad Request", "missing target"))?;
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let param = |name: &str| {
        form_urlencoded::parse(query.as_bytes())
            .find(|(key, _)| key == name)
            .map(|(_, value)| value)
    };
    let operation = match (method, path) {
        ("GET", "/") => return Ok(Route::Index),
        ("GET", path) if path == module_path => return Ok(Route::Module),
        ("GET", "/favicon.ico") => return Ok(Route::Favicon),
        ("GET", "/api/events") => return Ok(Route::Events),
        ("GET", "/api/info") => Operation::Info,
        ("POST", "/api/render") => Operation::Render,
        ("POST", "/api/input") => Operation::Input(request),
        ("GET", "/api/pixels") => {
            let coordinate = |key| {
                param(key)
                    .and_then(|value| value.parse().ok())
                    .ok_or_else(|| Response::err("400 Bad Request", "missing pixel coordinates"))
            };
            Operation::Pixels {
                viewport: crate::PreviewViewport::parse(
                    &param("viewport").unwrap_or_else(|| "16:9".into()),
                )
                .ok_or_else(|| Response::err("400 Bad Request", "invalid viewport"))?,
                x: coordinate("x")?,
                y: coordinate("y")?,
                w: coordinate("w")?,
                h: coordinate("h")?,
            }
        }
        ("GET", "/api/export") => Operation::Export(
            param("id")
                .ok_or_else(|| Response::err("400 Bad Request", "missing export id"))?
                .into_owned(),
        ),
        _ => return Err(Response::err("404 Not Found", "unknown route")),
    };
    Ok(Route::Session(operation))
}

pub(super) enum Reply {
    Ready(Response),
    Pixels(PixelRequest),
}

pub(super) fn dispatch<A: PreviewApp>(
    operation: &Operation,
    session: &mut PreviewSession<A>,
) -> Reply {
    let response = match operation {
        Operation::Info => match session.info() {
            Ok(json) => Response::json("200 OK", json),
            Err(msg) => Response::err("500 Internal Server Error", &msg),
        },
        Operation::Render => match session.render() {
            Ok(json) => Response::json("200 OK", json),
            Err(msg) => Response::err("400 Bad Request", &msg),
        },
        Operation::Pixels {
            viewport,
            x,
            y,
            w,
            h,
        } => {
            let region = Rect::new((*x).into(), (*y).into(), (*w).into(), (*h).into());
            match session.viewport_request(region, *viewport) {
                Ok(request) => return Reply::Pixels(request),
                Err(msg) => Response::err("400 Bad Request", &msg),
            }
        }
        Operation::Export(id) => match session.export_rgba(id) {
            Ok(Some((w, h, rgba))) => Response::image(w, h, rgba),
            Ok(None) => Response::err("404 Not Found", "export unavailable"),
            Err(msg) => Response::err("400 Bad Request", &msg),
        },
        Operation::Input(request) => {
            let Ok(json) = std::str::from_utf8(request.body()) else {
                return Reply::Ready(Response::err("400 Bad Request", "input must be UTF-8 JSON"));
            };
            match session.request(json) {
                Ok(result) => Response::json("200 OK", result),
                Err(message) => Response::err("400 Bad Request", &message),
            }
        }
    };
    Reply::Ready(response)
}
