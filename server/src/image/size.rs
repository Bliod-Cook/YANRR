//! The size an image is shown at, read from as few of its leading bytes as tell it.

use std::time::Duration;

use reqwest::Url;
use serde::{Deserialize, Serialize};

use super::Client;
use crate::{fetch::http, image_type};

/// The longest a request for an image takes.
pub const TIMEOUT: Duration = Duration::from_secs(5);
/// The most of an image read for its size, which camera metadata may come before.
const HEAD_MAX: usize = 512 << 10;
/// The EXIF tag of how a picture is turned.
const ORIENTATION: u32 = 0x0112;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

/// The size the image at `url` is shown at, read from as much of it as tells it.
pub async fn measure(client: &Client, url: Url) -> Result<Size, String> {
    let mut response = client.get(url, TIMEOUT).await?;
    let mut head = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(http::describe)? {
        head.extend_from_slice(&chunk);
        if let Some(size) = size(&head)? {
            return Ok(size);
        }
        if head.len() > HEAD_MAX {
            break;
        }
    }
    Err("No size in the image's leading bytes".into())
}

/// The size the raster image starting with `head` is shown at; `None` while `head` is too short to tell.
fn size(head: &[u8]) -> Result<Option<Size>, &'static str> {
    if head.len() < image_type::HEAD_LEN {
        return Ok(None);
    }
    let content_type = image_type::sniff(head).ok_or("Not an image")?;
    // A cut-off image and a corrupt one look alike, so both wait for more
    let Ok(stored) = imagesize::blob_size(head) else {
        return Ok(None);
    };
    let turned = content_type == "image/jpeg" && matches!(orientation(head), Some(5..=8));
    let (width, height) = match turned {
        true => (stored.height, stored.width),
        false => (stored.width, stored.height),
    };
    let side = |pixels: usize| u32::try_from(pixels).ok().filter(|pixels| *pixels > 0);
    match (side(width), side(height)) {
        (Some(width), Some(height)) => Ok(Some(Size { width, height })),
        _ => Err("Image has no size"),
    }
}

/// The EXIF orientation of the JPEG starting with `jpeg`.
fn orientation(jpeg: &[u8]) -> Option<u32> {
    // Past the start of image come segments, each a marker and a length that counts itself; EXIF data comes first,
    // and the scan, whose data is no segment, ends the walk.
    let mut at = 2;
    loop {
        let &[0xFF, marker, high, low] = jpeg.get(at..at + 4)? else {
            return None;
        };
        let end = at + 2 + usize::from(u16::from_be_bytes([high, low]));
        let data = jpeg.get(at + 4..end)?;
        if marker == 0xE1
            && let Some(tiff) = data.strip_prefix(b"Exif\0\0")
        {
            return exif_orientation(tiff);
        }
        at = end;
    }
}

/// The orientation in the first directory of `tiff`, the TIFF structure EXIF data is.
fn exif_orientation(tiff: &[u8]) -> Option<u32> {
    let little = match tiff.get(..2)? {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read = |at: usize, len: usize| {
        let bytes = tiff.get(at..at + len)?;
        let next = |value: u32, byte: &u8| value << 8 | u32::from(*byte);
        Some(match little {
            true => bytes.iter().rev().fold(0, next),
            false => bytes.iter().fold(0, next),
        })
    };
    let directory = usize::try_from(read(4, 4)?).ok()?;
    let entries = usize::try_from(read(directory, 2)?).ok()?;
    // Entries of 12 bytes: the tag, the type, the count, then the value, at the start of its four bytes
    (0..entries)
        .map(|index| directory + 2 + index * 12)
        .find(|&entry| read(entry, 2) == Some(ORIENTATION))
        .and_then(|entry| read(entry + 8, 2))
}

#[cfg(test)]
mod tests {
    use std::io;

    use axum::{
        Router,
        body::{Body, Bytes},
        routing::get,
    };
    use futures::{StreamExt, stream};
    use tokio::net::TcpListener;

    use super::*;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x03\0\0\0\x02";

    /// A JPEG stored 200 wide and 100 high, with `tiff` as its EXIF data when given.
    fn jpeg(tiff: Option<Vec<u8>>) -> Vec<u8> {
        let mut bytes = vec![0xFF, 0xD8];
        if let Some(tiff) = tiff {
            let exif = [b"Exif\0\0".as_slice(), &tiff].concat();
            bytes.extend([0xFF, 0xE1]);
            bytes.extend(u16::try_from(exif.len() + 2).unwrap().to_be_bytes());
            bytes.extend(exif);
        }
        // The frame: 8 bits deep, 100 high, 200 wide, of one component
        bytes.extend([0xFF, 0xC0, 0, 11, 8, 0, 100, 0, 200, 1, 1, 0x11, 0]);
        bytes
    }

    /// EXIF data whose first directory holds only `orientation`, in the byte order `little` says.
    fn exif(orientation: u16, little: bool) -> Vec<u8> {
        let short = |value: u16| {
            let bytes = if little {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            };
            bytes.to_vec()
        };
        let long = |value: u32| {
            let bytes = if little {
                value.to_le_bytes()
            } else {
                value.to_be_bytes()
            };
            bytes.to_vec()
        };
        let order = if little { b"II" } else { b"MM" };
        [
            order.to_vec(),
            short(42),
            // The first directory comes right after
            long(8),
            short(1),
            // Its one entry: the orientation, one SHORT at the start of four bytes
            short(0x0112),
            short(3),
            long(1),
            short(orientation),
            vec![0, 0],
            // No next directory
            long(0),
        ]
        .concat()
    }

    #[test]
    fn sizes_raster_images_as_they_are_shown() {
        let shown = |head: &[u8]| size(head).unwrap().map(|size| (size.width, size.height));

        assert_eq!(shown(PNG), Some((3, 2)));
        // The rest is on its way
        assert_eq!(shown(&PNG[..16]), None);
        assert_eq!(shown(&jpeg(None)), Some((200, 100)));
        // Orientations 5 to 8 turn the picture a quarter, as browsers show it
        assert_eq!(shown(&jpeg(Some(exif(6, true)))), Some((100, 200)));
        assert_eq!(shown(&jpeg(Some(exif(8, false)))), Some((100, 200)));
        assert_eq!(shown(&jpeg(Some(exif(3, false)))), Some((200, 100)));
        assert!(size(b"<!doctype html><title>Sign in</title>").is_err());
    }

    #[tokio::test]
    async fn stops_reading_once_the_size_is_known() {
        let router = Router::new().route(
            "/image",
            get(|| async {
                // The rest of the image never comes
                let head = stream::once(async { Ok::<_, io::Error>(Bytes::from_static(PNG)) });
                Body::from_stream(head.chain(stream::pending()))
            }),
        );
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/image", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });

        let size = measure(&Client::straight(false), Url::parse(&url).unwrap()).await;

        assert_eq!(
            size,
            Ok(Size {
                width: 3,
                height: 2
            })
        );
    }
}
