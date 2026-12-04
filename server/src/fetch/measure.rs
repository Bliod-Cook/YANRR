//! Sizes of the photos feeds leave unsized, measured once their entries are stored, so that clients can make room for
//! photos before they load. Clients that fetched an entry before get the sizes when they fetch it again.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use futures::future::join_all;
use reqwest::Url;
use sea_orm::{ConnectionTrait, DatabaseConnection, DbBackend, DbErr, Statement};
use serde_json::json;
use tokio::sync::Semaphore;

use super::{
    http,
    parse::{Media, MediaKind},
};
use crate::{
    AppState,
    config::ImageProxyConfig,
    entity::entry,
    image::{self, size::Size},
    image_proxy,
};

/// How many photos are measured at once, across all feeds.
const CONCURRENCY: usize = 16;

/// Measures photos: through the image proxy when there is one, as its operator wants requests for images to go out
/// there, else from here, to public addresses only.
#[derive(Clone)]
pub struct Measurer {
    route: Route,
    permits: Arc<Semaphore>,
}

#[derive(Clone)]
enum Route {
    /// The proxy's size endpoint, and the key URLs are signed with for it.
    Proxy {
        client: reqwest::Client,
        endpoint: String,
        key: String,
    },
    Direct(image::Client),
}

impl Measurer {
    /// Measures through `proxy` with `client` when there is one.
    pub fn new(proxy: Option<&ImageProxyConfig>, client: reqwest::Client) -> Self {
        match proxy {
            Some(proxy) => Self::routed(Route::Proxy {
                client,
                endpoint: format!("{}/size", proxy.url.trim_end_matches('/')),
                key: proxy.key.clone(),
            }),
            None => Self::direct(image::Client::new(true)),
        }
    }

    /// Measures from here with `client`.
    pub fn direct(client: image::Client) -> Self {
        Self::routed(Route::Direct(client))
    }

    fn routed(route: Route) -> Self {
        Self {
            route,
            permits: Arc::new(Semaphore::new(CONCURRENCY)),
        }
    }

    async fn measure(&self, url: &str) -> Result<Size, String> {
        let _permit = self.permits.acquire().await.expect("never closed");
        match &self.route {
            Route::Proxy {
                client,
                endpoint,
                key,
            } => {
                let signed = format!("{endpoint}/{}", image_proxy::signed_path(key, url));
                let response = client.get(signed).send().await.map_err(http::describe)?;
                let response = http::successful(response).await?;
                response.json().await.map_err(http::describe)
            }
            Route::Direct(client) => {
                let url = Url::parse(url).map_err(|err| err.to_string())?;
                image::size::measure(client, url).await
            }
        }
    }
}

/// Measures the unsized photos of `entries`, just stored, in the background, and writes their sizes into them.
pub(super) fn spawn(state: &AppState, entries: &[entry::Model]) {
    let Some(measurer) = state.measurer.clone() else {
        return;
    };
    let pending: Vec<_> = entries
        .iter()
        .filter_map(|entry| {
            let media: Vec<Media> = serde_json::from_value(entry.media.clone()?).ok()?;
            media.iter().any(lacks_size).then_some((entry.id, media))
        })
        .collect();
    if pending.is_empty() {
        return;
    }
    let db = state.db.clone();
    tokio::spawn(async move {
        if let Err(err) = size_photos(&measurer, &db, pending).await {
            tracing::warn!("storing the sizes of photos failed: {err}");
        }
    });
}

/// Whether `media` is a photo whose size the feed left out. A width alone is often the one it is shown at, which
/// tells nothing of its height.
fn lacks_size(media: &Media) -> bool {
    media.kind == MediaKind::Photo && (media.width.is_none() || media.height.is_none())
}

/// Measures the unsized photos of the entries, each photo once, and writes their sizes into the entries that got any.
async fn size_photos(
    measurer: &Measurer,
    db: &DatabaseConnection,
    entries: Vec<(i64, Vec<Media>)>,
) -> Result<(), DbErr> {
    let mut seen = HashSet::new();
    let photos: Vec<_> = entries
        .iter()
        .flat_map(|(_, media)| media)
        .filter(|media| lacks_size(media) && seen.insert(media.url.clone()))
        .map(|photo| photo.url.clone())
        .collect();
    let measured = join_all(photos.into_iter().map(|url| async move {
        let size = measurer.measure(&url).await;
        (url, size)
    }));
    let sizes: HashMap<_, _> = measured
        .await
        .into_iter()
        .filter_map(|(url, size)| match size {
            Ok(size) => Some((url, size)),
            Err(err) => {
                // Broken images are common in feeds
                tracing::debug!("measuring a photo failed: {err}");
                None
            }
        })
        .collect();

    let (mut ids, mut sized) = (Vec::new(), Vec::new());
    for (id, mut media) in entries {
        let mut got = false;
        for photo in media.iter_mut().filter(|media| lacks_size(media)) {
            if let Some(size) = sizes.get(&photo.url) {
                (photo.width, photo.height) = (Some(size.width), Some(size.height));
                got = true;
            }
        }
        if got {
            ids.push(id);
            sized.push(json!(media));
        }
    }
    if ids.is_empty() {
        return Ok(());
    }
    let sql = "UPDATE entries SET media = sized.media
        FROM unnest($1::bigint[], $2::jsonb[]) AS sized(id, media) WHERE entries.id = sized.id";
    let values = [ids.into(), sized.into()];
    let statement = Statement::from_sql_and_values(DbBackend::Postgres, sql, values);
    db.execute_raw(statement).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use axum::{Router, routing::get};
    use tokio::net::TcpListener;

    use super::*;
    use crate::image_proxy::{self, ImageProxy};

    const KEY: &str = "test-image-proxy-key-of-32-characters";
    const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x03\0\0\0\x02";

    async fn serve(router: Router) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    }

    #[tokio::test]
    async fn measures_through_the_image_proxy_when_there_is_one() {
        let photo = serve(Router::new().route("/photo.png", get(|| async { PNG }))).await;
        let proxy = serve(image_proxy::router(ImageProxy::local(KEY))).await;
        let config = ImageProxyConfig {
            url: format!("{proxy}/"),
            key: KEY.into(),
        };
        // Reaches the local proxy whatever proxy the environment sets
        let client = reqwest::Client::builder().no_proxy().build().unwrap();

        let size = Measurer::new(Some(&config), client)
            .measure(&format!("{photo}/photo.png"))
            .await;

        // Measuring from here would have refused the local address
        assert_eq!(
            size,
            Ok(Size {
                width: 3,
                height: 2
            })
        );
    }
}
