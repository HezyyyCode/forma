//! One request per connection. Decode each operation before queueing it on the session worker.

use super::{
    Server,
    routes::{self, Operation, Reply, Route},
};
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt},
    time::{sleep, timeout},
};

const MAX_HEADER_BYTES: usize = 8 * 1024;
const MAX_BODY_BYTES: usize = 64 * 1024;
const SOCKET_TIMEOUT: Duration = Duration::from_secs(5);

pub(super) struct Request {
    buffer: Vec<u8>,
    line_end: usize,
    body_start: usize,
}

impl Request {
    pub(super) fn line(&self) -> Result<&str, Response> {
        std::str::from_utf8(&self.buffer[..self.line_end])
            .map_err(|_| Response::err("400 Bad Request", "invalid request line"))
    }

    pub(super) fn body(&self) -> &[u8] {
        &self.buffer[self.body_start..]
    }
}

pub(super) struct Response<B = Vec<u8>> {
    status: &'static str,
    content_type: &'static str,
    cache_control: &'static str,
    dimensions: Option<[u8; 4]>,
    body: B,
}

impl<B> Response<B> {
    fn new(status: &'static str, content_type: &'static str, body: B) -> Self {
        Self {
            status,
            content_type,
            cache_control: "no-store",
            dimensions: None,
            body,
        }
    }
}

impl Response {
    pub(super) fn json(status: &'static str, body: impl Into<Vec<u8>>) -> Self {
        Self::new(status, "application/json; charset=utf-8", body.into())
    }

    pub(super) fn image(width: u16, height: u16, rgba: Vec<u8>) -> Self {
        let [w0, w1] = width.to_le_bytes();
        let [h0, h1] = height.to_le_bytes();
        Self {
            dimensions: Some([w0, w1, h0, h1]),
            ..Self::new("200 OK", "application/octet-stream", rgba)
        }
    }

    pub(super) fn err(status: &'static str, message: &str) -> Self {
        let payload = serde_json::json!({ "error": message }).to_string();
        Self::json(status, payload)
    }
}

async fn read_route(
    mut stream: impl AsyncRead + Unpin,
    module_path: &str,
) -> Result<Option<Route>, Response> {
    let mut buffer = Vec::with_capacity(1024);
    let header_end = loop {
        let previous = buffer.len();
        if previous == MAX_HEADER_BYTES {
            return Err(Response::err(
                "431 Request Header Fields Too Large",
                "headers too large",
            ));
        }
        let n = (&mut stream)
            .take((MAX_HEADER_BYTES - previous) as u64)
            .read_buf(&mut buffer)
            .await
            .map_err(|_| Response::err("400 Bad Request", "cannot read request"))?;
        if n == 0 {
            if buffer.is_empty() {
                return Ok(None);
            }
            return Err(Response::err("400 Bad Request", "truncated request"));
        }
        let start = previous.saturating_sub(3);
        if let Some(offset) = buffer[start..].windows(4).position(|w| w == b"\r\n\r\n") {
            break start + offset;
        }
    };
    let head = std::str::from_utf8(&buffer[..header_end])
        .map_err(|_| Response::err("400 Bad Request", "invalid UTF-8 headers"))?;
    let mut lines = head.split("\r\n");
    let line = lines
        .next()
        .ok_or_else(|| Response::err("400 Bad Request", "missing request line"))?;
    let line_end = line.len();
    let mut content_length = 0_usize;
    for header in lines {
        if let Some((name, value)) = header.split_once(':')
            && name.trim().eq_ignore_ascii_case("Content-Length")
        {
            content_length = value
                .trim()
                .parse::<usize>()
                .map_err(|_| Response::err("400 Bad Request", "invalid Content-Length"))?;
        }
    }
    if content_length > MAX_BODY_BYTES {
        return Err(Response::err("413 Payload Too Large", "body too large"));
    }
    let body_start = header_end + 4;
    let received = buffer.len();
    buffer.resize(body_start + content_length, 0);
    if received < buffer.len() {
        stream
            .read_exact(&mut buffer[received..])
            .await
            .map_err(|_| Response::err("400 Bad Request", "truncated body"))?;
    }
    routes::parse(
        &Request {
            line_end,
            buffer,
            body_start,
        },
        module_path,
    )
    .map(Some)
}

pub(super) fn response_head(
    status: &str,
    content_type: &str,
    cache_control: &str,
    len: usize,
) -> String {
    format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {len}\r\nCache-Control: {cache_control}\r\nConnection: close\r\n\r\n"
    )
}

pub(super) async fn write_response(
    mut stream: impl AsyncWrite + Unpin,
    response: Response<impl AsRef<[u8]>>,
) -> io::Result<()> {
    let body = response.body.as_ref();
    let dimensions = response.dimensions.as_slice().as_flattened();
    let head = response_head(
        response.status,
        response.content_type,
        response.cache_control,
        dimensions.len() + body.len(),
    );
    timeout(SOCKET_TIMEOUT, async {
        stream.write_all(head.as_bytes()).await?;
        stream.write_all(dimensions).await?;
        stream.write_all(body).await?;
        stream.flush().await
    })
    .await?
}

pub(super) async fn respond(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    server: &Server,
    boot_id: u64,
) -> io::Result<()> {
    let route = match timeout(
        SOCKET_TIMEOUT,
        read_route(&mut stream, &server.page.module_path),
    )
    .await
    {
        Ok(Ok(Some(route))) => route,
        Ok(Ok(None)) => return Ok(()),
        Ok(Err(response)) => return write_response(stream, response).await,
        Err(_) => {
            return write_response(
                stream,
                Response::err("408 Request Timeout", "timed out reading request"),
            )
            .await;
        }
    };
    // Keep permits through the write. Cancelling a socket task releases both the
    // queue slot and any raster it holds, even if the peer stopped reading.
    match route {
        Route::Events(client) => {
            let Ok(_event) = server.events.try_acquire() else {
                return write_response(
                    stream,
                    Response::err("503 Service Unavailable", "too many event streams"),
                )
                .await;
            };
            events(stream, boot_id, server.renderer.subscribe(client)).await
        }
        Route::Index => {
            let page = Response::new("200 OK", "text/html; charset=utf-8", &server.page.html);
            write_response(stream, page).await
        }
        Route::Module => {
            let module = Response {
                cache_control: "private, max-age=31536000, immutable",
                ..Response::new("200 OK", "application/wasm", &server.page.module)
            };
            write_response(stream, module).await
        }
        Route::Favicon => {
            let empty = Response::new("204 No Content", "text/plain; charset=utf-8", []);
            write_response(stream, empty).await
        }
        Route::Session(operation) => {
            let _admission = if matches!(
                operation,
                Operation::Pixels { .. } | Operation::Export { .. }
            ) {
                let Ok(permit) = server.image_requests.try_acquire() else {
                    return write_response(
                        stream,
                        Response::err("503 Service Unavailable", "too many image requests"),
                    )
                    .await;
                };
                Some(permit)
            } else {
                None
            };
            // Export callbacks produce an owned image on the session worker.
            // Pixel requests capture a drawing and acquire a buffer only to paint it.
            let _export = if matches!(operation, Operation::Export { .. }) {
                Some(server.images.acquire().await.map_err(io::Error::other)?)
            } else {
                None
            };
            match server.renderer.render(operation).await? {
                Reply::Ready(response) => write_response(stream, response).await,
                Reply::Snapshot(json) => {
                    write_response(
                        stream,
                        Response::new("200 OK", "application/json; charset=utf-8", json.as_bytes()),
                    )
                    .await
                }
                Reply::Pixels(request) => {
                    let slot = Arc::clone(&server.images)
                        .acquire_owned()
                        .await
                        .map_err(io::Error::other)?;
                    timeout(SOCKET_TIMEOUT, super::pixels::write(stream, request, slot)).await?
                }
            }
        }
    }
}

async fn events(
    mut stream: impl AsyncRead + AsyncWrite + Unpin,
    boot_id: u64,
    mut subscription: super::render::Subscription<'_>,
) -> io::Result<()> {
    use super::render::Notification;
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nConnection: keep-alive\r\n\r\nevent: boot\ndata: {boot_id}\n\n"
    );
    timeout(SOCKET_TIMEOUT, stream.write_all(head.as_bytes())).await??;
    let mut byte = [0];
    let mut publish = true;
    loop {
        if publish {
            publish = false;
            let current = *subscription.changes.borrow_and_update();
            let event = match current {
                Notification::Initial => None,
                Notification::Revision(revision) => Some(("revision", revision)),
                Notification::Failed(connection) => Some(("failed", connection)),
            };
            if let Some((name, data)) = event {
                let message = format!("event: {name}\ndata: {data}\n\n");
                timeout(SOCKET_TIMEOUT, stream.write_all(message.as_bytes())).await??;
            }
        }
        tokio::select! {
            _ = stream.read(&mut byte) => return Ok(()),
            change = subscription.changes.changed() => {
                if change.is_err() { return Ok(()); }
                publish = true;
            }
            _ = sleep(Duration::from_secs(10)) => {
                timeout(SOCKET_TIMEOUT, stream.write_all(b": ping\n\n")).await??;
            }
        }
    }
}
