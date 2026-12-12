//! Requests for the images feeds point at, made as a browser makes them.

mod referer;
pub mod size;
pub(crate) mod target;

use std::{sync::Arc, time::Duration};

use axum::http::{Uri, header};
use hyper_util::client::proxy::matcher::Matcher;
use reqwest::Url;

use crate::fetch::http::{self, MAX_REDIRECTS};

/// What a browser asks for when loading an image.
const ACCEPT_IMAGES: &str = "image/avif,image/webp,image/apng,image/*,*/*;q=0.8";

#[derive(Clone)]
pub struct Client {
    /// Which URLs go through the proxy the environment sets, decided as reqwest decides it.
    proxies: Arc<Matcher>,
    /// Through that proxy, which then decides what it reaches.
    proxied: reqwest::Client,
    /// Straight to the image host.
    direct: reqwest::Client,
    /// Whether straight requests may reach public addresses only.
    public_only: bool,
}

impl Client {
    /// A client that fetches straight, from public addresses only if `public_only`, and through the proxy the
    /// environment sets (`HTTPS_PROXY`, `HTTP_PROXY`, `ALL_PROXY`, `NO_PROXY`) from whatever that proxy reaches.
    pub fn new(public_only: bool) -> Self {
        Self {
            proxies: Arc::new(Matcher::from_env()),
            proxied: target::proxied_client(),
            direct: target::direct_client(public_only),
            public_only,
        }
    }

    /// The successful answer for `url`, following redirects, each on its own route and within `timeout`.
    pub(crate) async fn get(
        &self,
        mut url: Url,
        timeout: Duration,
    ) -> Result<reqwest::Response, String> {
        for _ in 0..=MAX_REDIRECTS {
            let uri: Uri = url.as_str().parse().map_err(|_| "Not a valid URI")?;
            let client = if self.proxies.intercept(&uri).is_some() {
                // What the operator's proxy reaches is theirs to decide
                &self.proxied
            } else if !self.public_only || target::allows(&url) {
                &self.direct
            } else {
                return Err("Not a public address".into());
            };
            let referer = referer::referer(&url);
            let response = client
                .get(url.clone())
                .header(header::USER_AGENT, referer::user_agent())
                .header(header::ACCEPT, ACCEPT_IMAGES)
                .header(header::REFERER, &referer)
                .header(header::ORIGIN, &referer)
                .timeout(timeout)
                .send()
                .await
                .map_err(http::describe)?;
            let status = response.status();
            if status.is_redirection() {
                let location = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|location| location.to_str().ok())
                    .ok_or("Redirect without Location")?;
                url = url.join(location).map_err(|err| err.to_string())?;
                continue;
            }
            if !status.is_success() {
                return Err(format!("HTTP {}", status.as_u16()));
            }
            return Ok(response);
        }
        Err("Too many redirects".into())
    }
}

#[cfg(test)]
impl Client {
    /// The client `new` makes, routed straight whatever proxy the environment sets.
    pub(crate) fn straight(public_only: bool) -> Self {
        Self {
            proxies: Arc::new(Matcher::builder().build()),
            ..Self::new(public_only)
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };

    use axum::{
        Router,
        http::{HeaderMap, header},
        response::Redirect,
        routing::get,
    };
    use tokio::net::TcpListener;

    use super::*;

    const TIMEOUT: Duration = Duration::from_secs(5);

    async fn serve(router: Router) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        url
    }

    /// A server answering at `/image` and counting the requests.
    async fn upstream() -> (String, Arc<AtomicUsize>) {
        let count = Arc::new(AtomicUsize::new(0));
        let counted = count.clone();
        let router = Router::new().route(
            "/image",
            get(move || async move {
                counted.fetch_add(1, Ordering::Relaxed);
                "image"
            }),
        );
        (format!("{}/image", serve(router).await), count)
    }

    #[tokio::test]
    async fn follows_redirects_asking_each_host_from_its_own_origin() {
        let referers = Arc::new(Mutex::new(Vec::new()));
        let recorded = referers.clone();
        let target = Router::new().route(
            "/image",
            get(move |headers: HeaderMap| async move {
                let referer = headers[header::REFERER].to_str().unwrap().to_string();
                recorded.lock().unwrap().push(referer);
                "image"
            }),
        );
        let target = serve(target).await;
        let moved = format!("{target}/image");
        let start = Router::new().route(
            "/old",
            get(move || async move { Redirect::temporary(&moved) }),
        );
        let start = Url::parse(&format!("{}/old", serve(start).await)).unwrap();

        let response = Client::straight(false).get(start, TIMEOUT).await;

        assert_eq!(response.unwrap().status(), 200);
        assert_eq!(*referers.lock().unwrap(), [target]);
    }

    #[tokio::test]
    async fn fetches_straight_from_private_addresses_only_when_allowed() {
        let (image, count) = upstream().await;
        let by_name = image.replace("127.0.0.1", "localhost");
        let urls = [image, by_name].map(|url| Url::parse(&url).unwrap());

        for url in &urls {
            let response = Client::straight(true).get(url.clone(), TIMEOUT).await;
            assert!(response.is_err(), "{url}");
        }
        assert_eq!(count.load(Ordering::Relaxed), 0);
        for url in &urls {
            let response = Client::straight(false).get(url.clone(), TIMEOUT).await;
            assert!(response.is_ok(), "{url}");
        }
    }

    #[tokio::test]
    async fn leaves_targets_to_the_environment_proxy_and_checks_only_straight_ones() {
        // A forward proxy that answers every request itself
        let (forward, count) = upstream().await;
        let forward = forward
            .replace("127.0.0.1", "localhost")
            .replace("/image", "");
        let client = Client {
            proxies: Arc::new(Matcher::builder().http(&forward).no("10.0.0.2").build()),
            proxied: reqwest::Client::builder()
                .proxy(reqwest::Proxy::http(&forward).unwrap())
                .build()
                .unwrap(),
            ..Client::straight(true)
        };
        let get = |url: &str| client.get(Url::parse(url).unwrap(), TIMEOUT);

        assert!(get("http://10.0.0.1/image").await.is_ok());
        assert!(get("http://10.0.0.2/image").await.is_err());
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }
}
