use std::{error::Error, time::Duration};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    header::{ACCEPT, ACCEPT_ENCODING, CONTENT_ENCODING, CONTENT_TYPE, USER_AGENT},
    http::request::Builder,
};
use hyper_rustls::{HttpsConnector, HttpsConnectorBuilder};
use hyper_util::{
    client::legacy::{Client, connect::HttpConnector},
    rt::{TokioExecutor, TokioTimer},
};
use tokio::time::timeout;

use crate::answer::Answer;

pub type Failure = Box<dyn Error + Send + Sync>;

const PATIENCE: Duration = Duration::from_secs(15);
const LARGEST: usize = 16 << 20;

/// The one client for all databases. It keeps its connections, so only the first question pays for them.
pub struct Web(Client<HttpsConnector<HttpConnector>, Full<Bytes>>);

impl Web {
    pub fn new() -> Self {
        let mut tcp = HttpConnector::new();
        tcp.enforce_http(false);
        tcp.set_nodelay(true);
        tcp.set_connect_timeout(Some(Duration::from_secs(5)));
        let tls = HttpsConnectorBuilder::new()
            .with_provider_and_webpki_roots(rustls::crypto::aws_lc_rs::default_provider())
            .expect("the provider speaks TLS 1.2 and 1.3")
            .https_or_http()
            .enable_http1()
            .enable_http2()
            .wrap_connector(tcp);
        Self(
            Client::builder(TokioExecutor::new())
                .pool_timer(TokioTimer::new())
                .pool_idle_timeout(Duration::from_secs(90))
                .build(tls),
        )
    }

    /// Whatever came back as JSON, or a failure when nothing did.
    pub async fn ask(&self, question: Builder, body: impl Into<Bytes>) -> Result<Answer, Failure> {
        let question = question
            .header(ACCEPT, "application/json")
            .header(ACCEPT_ENCODING, "gzip")
            .header(USER_AGENT, "codec-api-proxy")
            .body(Full::new(body.into()))?;
        let reply = async {
            let reply = self.0.request(question).await?;
            let is = |name, wanted: &str| {
                reply
                    .headers()
                    .get(name)
                    .and_then(|value| value.to_str().ok())
                    .is_some_and(|value| value.contains(wanted))
            };
            let (status, is_json, is_packed) = (reply.status(), is(CONTENT_TYPE, "json"), is(CONTENT_ENCODING, "gzip"));
            let body = Limited::new(reply.into_body(), LARGEST).collect().await?.to_bytes();
            Ok::<_, Failure>((Answer { status, body, is_packed }, is_json))
        };
        match timeout(PATIENCE, reply).await?? {
            (answer, true) => Ok(answer),
            (answer, false) if answer.status.is_success() => Err("the answer is not JSON".into()),
            (answer, false) => Ok(Answer::error(answer.status, "The database did not say why.")),
        }
    }
}
