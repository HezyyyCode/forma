//! Render consecutive full-width bands. Each write completes before the next band starts.

use super::http::{Response, response_head, write_response};
use crate::session::PixelRequest;
use forma_model::Rect;
use std::io;
use tokio::{
    io::{AsyncWrite, AsyncWriteExt},
    sync::OwnedSemaphorePermit,
    task,
};

// One logical row is the minimum transferable unit, even on very wide surfaces.
const BAND_BYTES: usize = 1024 * 1024;

pub(super) async fn write(
    mut stream: impl AsyncWrite + Unpin,
    mut request: PixelRequest,
    mut slot: OwnedSemaphorePermit,
) -> io::Result<()> {
    let region = request.region;
    let bytes_per_row = request.size / region.height as usize;
    let rows = (BAND_BYTES / bytes_per_row)
        .max(1)
        .min(region.height as usize);
    let mut buffer = vec![0; rows * bytes_per_row];
    let mut top = region.top;
    while top < region.bottom() {
        let height = (region.bottom() - top).min(rows as i32);
        let band = Rect::new(region.left, top, region.width, height);
        let len = height as usize * bytes_per_row;
        // If a client goes away during painting, retain the slot until the CPU
        // task ends. No continuation holds the session or schedules another band.
        let result;
        (request, slot, buffer, result) = task::spawn_blocking(move || {
            if top != region.top {
                buffer[..len].fill(0);
            }
            let result = request.draw(band, &mut buffer[..len]);
            (request, slot, buffer, result)
        })
        .await
        .map_err(io::Error::other)?;
        if top == region.top {
            if let Err(error) = result {
                return write_response(
                    stream,
                    Response::err("400 Bad Request", &error.to_string()),
                )
                .await;
            }
            let head = response_head(
                "200 OK",
                "application/octet-stream",
                "no-store",
                request.size,
            );
            stream.write_all(head.as_bytes()).await?;
        } else {
            // After headers have gone out, close an incomplete response on failure.
            result.map_err(io::Error::other)?;
        }
        stream.write_all(&buffer[..len]).await?;
        top += height;
    }
    stream.flush().await
}
