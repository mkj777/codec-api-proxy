use std::{
    net::IpAddr,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited};
use hyper::{
    Method, Request, Response, StatusCode, Uri,
    body::Body,
    header::{ACCEPT_ENCODING, AUTHORIZATION, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_TYPE, HeaderMap, HeaderValue, VARY},
};
use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, utf8_percent_encode};
use serde_json::json;

use crate::{
    answer::Answer,
    art,
    cache::Cache,
    hltb::{self, Hltb},
    igdb::{self, Igdb},
    limits::Visitors,
    web::{Failure, Web},
};

const DAY: Duration = Duration::from_secs(86_400);
const HOUR: Duration = Duration::from_secs(3600);
const LARGEST_QUESTION: usize = 64 << 10;
const PASSED_ON: &str = "x-codec-passed-on";

/// Where the databases are. Tests put their own in place.
#[derive(Clone)]
pub struct Hosts {
    pub rawg: String,
    pub steamgrid: String,
    pub igdb: String,
    pub twitch: String,
    pub hltb: String,
    /// The proxy before this one. It answers for a database as long as this one has no key for it.
    pub predecessor: Option<String>,
}

impl Default for Hosts {
    fn default() -> Self {
        Self {
            rawg: "https://api.rawg.io".into(),
            steamgrid: "https://www.steamgriddb.com".into(),
            igdb: "https://api.igdb.com".into(),
            twitch: "https://id.twitch.tv".into(),
            hltb: "https://howlongtobeat.com".into(),
            predecessor: None,
        }
    }
}

#[derive(Clone, Default)]
pub struct Keys {
    pub rawg: String,
    pub steamgrid: String,
    pub igdb_client: String,
    pub igdb_secret: String,
}

pub struct Proxy {
    hosts: Hosts,
    keys: Keys,
    web: Web,
    igdb: Igdb,
    hltb: Hltb,
    cache: Cache,
    visitors: Visitors,
    began: Instant,
    asked: AtomicU64,
    known: AtomicU64,
}

type Outcome = Result<Answer, Answer>;

impl Proxy {
    pub fn new(hosts: Hosts, keys: Keys, cache_bytes: u64) -> Self {
        Self {
            igdb: Igdb::new(
                hosts.igdb.clone(),
                hosts.twitch.clone(),
                keys.igdb_client.clone(),
                keys.igdb_secret.clone(),
            ),
            hltb: Hltb::new(hosts.hltb.clone()),
            web: Web::new(),
            cache: Cache::new(cache_bytes),
            visitors: Visitors::default(),
            began: Instant::now(),
            asked: AtomicU64::new(0),
            known: AtomicU64::new(0),
            hosts,
            keys,
        }
    }

    pub async fn respond<B>(&self, request: Request<B>, peer: IpAddr) -> Response<Full<Bytes>>
    where
        B: Body<Data = Bytes>,
        B::Error: Into<Failure>,
    {
        let (parts, body) = request.into_parts();
        let path = parts.uri.path().trim_end_matches('/');
        if let Some(picture) = path.strip_prefix("/api/art/") {
            return match art::picture(picture) {
                Some((bytes, media)) => picture_response(bytes, media),
                None => respond_with(&parts.headers, Answer::error(StatusCode::NOT_FOUND, "There is no such picture.")),
            };
        }
        let answer = match path {
            "/health" => self.health(),
            "/api/art" => art::index(),
            _ if !self.visitors.admit(visitor(&parts.headers, peer), Instant::now()) => {
                Answer::error(StatusCode::TOO_MANY_REQUESTS, "Too many questions. Wait a moment.")
            }
            _ if self.is_without_key(path) && !parts.headers.contains_key(PASSED_ON) => self.pass_on(&parts.uri).await,
            _ => self
                .look_up(&parts.method, path, &parts.uri, body)
                .await
                .unwrap_or_else(|refusal| refusal),
        };
        respond_with(&parts.headers, answer)
    }

    fn is_without_key(&self, path: &str) -> bool {
        self.hosts.predecessor.is_some()
            && (path.starts_with("/api/rawg/") && self.keys.rawg.is_empty()
                || path.starts_with("/api/griddb/") && self.keys.steamgrid.is_empty())
    }

    async fn pass_on(&self, uri: &Uri) -> Answer {
        let question = uri.path_and_query().map_or("", |question| question.as_str());
        let host = self.hosts.predecessor.as_deref().unwrap_or_default();
        let answer = self.remember(question.to_owned(), DAY, "the old proxy", async {
            let answer = self
                .web
                .ask(Request::get(format!("{host}{question}")).header(PASSED_ON, "1"), "")
                .await?;
            Ok(Answer::new(
                answer.status,
                without_keys(&String::from_utf8(answer.plain()?)?).into_bytes(),
            ))
        });
        answer.await.unwrap_or_else(|refusal| refusal)
    }

    async fn look_up<B>(&self, method: &Method, path: &str, uri: &Uri, body: B) -> Outcome
    where
        B: Body<Data = Bytes>,
        B::Error: Into<Failure>,
    {
        let term = || parameter(uri, &["term"]).ok_or_else(|| refuse("Search term is required."));
        let number = || match parameter(uri, &["id"]) {
            Some(id) if id.bytes().all(|byte| byte.is_ascii_digit()) => Ok(id),
            Some(_) => Err(refuse("Game ID must be numeric.")),
            None => Err(refuse("Game ID is required.")),
        };
        match (path.strip_prefix("/api/").unwrap_or_default(), method == Method::POST) {
            ("rawg/search", false) => self.rawg(&format!("games?search={}&page_size=5&key=", encoded(&term()?))).await,
            ("rawg/details", false) => match parameter(uri, &["id"]) {
                Some(id) if id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-') => {
                    self.rawg(&format!("games/{id}?key=")).await
                }
                Some(_) => Err(refuse("This is not a game ID.")),
                None => Err(refuse("Game ID is required.")),
            },
            ("griddb/search", false) => self.steamgrid(&format!("search/autocomplete/{}", encoded(&term()?))).await,
            ("griddb/game", false) => self.steamgrid(&format!("games/id/{}", number()?)).await,
            (kind @ ("griddb/grids" | "griddb/heroes" | "griddb/logos" | "griddb/icons"), false) => {
                self.steamgrid(&format!("{}/game/{}", &kind["griddb/".len()..], number()?)).await
            }
            ("hltb/search", false) => self.hltb(&term()?).await,
            ("igdb", false) => self.igdb("games", games_question(uri)?.into()).await,
            ("igdb", true) => self.igdb("games", read(body).await?).await,
            (path, true) if path.strip_prefix("igdb/").is_some_and(igdb::is_endpoint) => {
                self.igdb(&path["igdb/".len()..], read(body).await?).await
            }
            (path, false) if path.starts_with("igdb/") => Err(Answer::error(StatusCode::METHOD_NOT_ALLOWED, "Method not allowed.")),
            _ => Err(Answer::json(
                StatusCode::NOT_FOUND,
                &json!({ "error": "Endpoint not found", "documentation": "https://github.com/mkj777/codec-api-proxy" }),
            )),
        }
    }

    async fn rawg(&self, question: &str) -> Outcome {
        let key = needs(&self.keys.rawg, "RAWG_API_KEY")?;
        self.remember(format!("rawg {question}"), DAY, "RAWG", async {
            let answer = self
                .web
                .ask(Request::get(format!("{}/api/{question}{}", self.hosts.rawg, encoded(key))), "")
                .await?;
            Ok(Answer::new(
                answer.status,
                without_keys(&String::from_utf8(answer.plain()?)?).into_bytes(),
            ))
        })
        .await
    }

    async fn steamgrid(&self, question: &str) -> Outcome {
        let key = needs(&self.keys.steamgrid, "STEAMGRID_API_KEY")?;
        self.remember(format!("griddb {question}"), DAY, "SteamGridDB", async {
            let request =
                Request::get(format!("{}/api/v2/{question}", self.hosts.steamgrid)).header(AUTHORIZATION, format!("Bearer {key}"));
            self.web.ask(request, "").await
        })
        .await
    }

    async fn igdb(&self, endpoint: &str, question: Bytes) -> Outcome {
        needs(&self.keys.igdb_client, "IGDB_CLIENT_ID")?;
        needs(&self.keys.igdb_secret, "IGDB_CLIENT_SECRET")?;
        let name = format!("igdb {endpoint} {}", String::from_utf8_lossy(&question));
        self.remember(name, 6 * HOUR, "IGDB", self.igdb.ask(&self.web, endpoint, &question))
            .await
    }

    async fn hltb(&self, title: &str) -> Outcome {
        self.remember(
            format!("hltb {title}"),
            7 * DAY,
            "HowLongToBeat",
            self.hltb.search(&self.web, title),
        )
        .await
    }

    /// Asks what HowLongToBeat had no time for, so that the answer is here when Codec comes back for it.
    /// The pauses leave some of its questions to those who ask meanwhile.
    pub async fn catch_up(&self) {
        loop {
            let title = self.hltb.next().await;
            let _ = self.hltb(&title).await;
            tokio::time::sleep(hltb::MINUTE / 40).await;
        }
    }

    async fn remember(
        &self,
        question: String,
        lifetime: Duration,
        database: &str,
        ask: impl Future<Output = Result<Answer, Failure>>,
    ) -> Outcome {
        let ask = async {
            ask.await.unwrap_or_else(|failure| {
                eprintln!("{database} could not be asked: {failure}");
                Answer::error(StatusCode::BAD_GATEWAY, &format!("Failed to fetch from {database}."))
            })
        };
        let (answer, was_known) = self.cache.answer(question, lifetime, ask).await;
        self.asked.fetch_add(1, Ordering::Relaxed);
        self.known.fetch_add(was_known.into(), Ordering::Relaxed);
        Ok(answer)
    }

    fn health(&self) -> Answer {
        Answer::json(
            StatusCode::OK,
            &json!({
                "ok": true,
                "version": option_env!("SOURCE_COMMIT").unwrap_or("dev"),
                "seconds": self.began.elapsed().as_secs(),
                "asked": self.asked.load(Ordering::Relaxed),
                "known": self.known.load(Ordering::Relaxed),
                "kept": { "answers": self.cache.len(), "bytes": self.cache.size() },
            }),
        )
    }
}

/// RAWG repeats the key in the addresses it answers with, so it has to be taken out again.
fn without_keys(text: &str) -> String {
    let mut clean = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(start) = ["?key=", "&key="].iter().filter_map(|key| rest.find(key)).min() {
        let (before, key) = rest.split_at(start + "?key=".len());
        clean.push_str(before);
        rest = &key[key.find(['&', '"', '\\']).unwrap_or(key.len())..];
    }
    clean + rest
}

fn refuse(message: &str) -> Answer {
    Answer::error(StatusCode::BAD_REQUEST, message)
}

fn needs<'a>(key: &'a str, name: &str) -> Result<&'a str, Answer> {
    if key.is_empty() {
        return Err(Answer::error(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("{name} not configured on the server."),
        ));
    }
    Ok(key)
}

async fn read<B>(body: B) -> Result<Bytes, Answer>
where
    B: Body<Data = Bytes>,
    B::Error: Into<Failure>,
{
    match Limited::new(body, LARGEST_QUESTION).collect().await {
        Ok(body) => igdb::question(&body.to_bytes())
            .ok_or_else(|| refuse("IGDB query body is required. Send text/plain APICalypse or JSON { query }.")),
        Err(_) => Err(Answer::error(StatusCode::PAYLOAD_TOO_LARGE, "The question is too long.")),
    }
}

fn games_question(uri: &Uri) -> Result<String, Answer> {
    let fields = igdb::GAME_FIELDS;
    if let Some(id) = parameter(uri, &["id"]) {
        let id: u64 = id.parse().map_err(|_| refuse("Game ID must be numeric."))?;
        return Ok(format!("fields {fields}; where id = {id}; limit 1;"));
    }
    let term = parameter(uri, &["term", "name"]).ok_or_else(|| refuse("Search term or game ID is required."))?;
    let limit = parameter(uri, &["limit"])
        .and_then(|limit| limit.parse::<i64>().ok())
        .unwrap_or(5)
        .clamp(1, 50);
    Ok(format!("search {}; fields {fields}; limit {limit};", igdb::quoted(&term)))
}

/// The first of the named parameters that says something.
fn parameter(uri: &Uri, names: &[&str]) -> Option<String> {
    let pairs = || uri.query().unwrap_or_default().split('&').filter_map(|pair| pair.split_once('='));
    names.iter().find_map(|name| {
        let (_, value) = pairs().find(|(key, value)| key == name && !value.is_empty())?;
        Some(percent_decode_str(&value.replace('+', " ")).decode_utf8_lossy().into_owned())
    })
}

fn encoded(text: &str) -> String {
    utf8_percent_encode(text, NON_ALPHANUMERIC).to_string()
}

// The server's own front door names the visitor; anyone else could make that up.
fn visitor(headers: &HeaderMap, peer: IpAddr) -> IpAddr {
    let is_front_door = match peer.to_canonical() {
        IpAddr::V4(address) => address.is_private() || address.is_loopback(),
        IpAddr::V6(address) => address.is_unique_local() || address.is_loopback(),
    };
    let named = headers
        .get("x-forwarded-for")
        .and_then(|value| value.to_str().ok()?.rsplit(',').next()?.trim().parse().ok());
    named.filter(|_| is_front_door).unwrap_or(peer)
}

fn respond_with(headers: &HeaderMap, answer: Answer) -> Response<Full<Bytes>> {
    let reads_gzip = headers
        .get_all(ACCEPT_ENCODING)
        .iter()
        .any(|value| value.to_str().is_ok_and(|value| value.contains("gzip")));
    let (status, is_packed) = (answer.status, answer.is_packed && reads_gzip);
    let body = if is_packed {
        answer.body
    } else {
        answer.plain().unwrap_or_default().into()
    };
    let mut response = Response::new(Full::new(body));
    *response.status_mut() = status;
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json; charset=utf-8"));
    headers.insert(VARY, HeaderValue::from_static("accept-encoding"));
    if is_packed {
        headers.insert(CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    }
    response
}

fn picture_response(bytes: &'static [u8], media: &'static str) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from_static(bytes)));
    response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static(media));
    response
        .headers_mut()
        .insert(CACHE_CONTROL, HeaderValue::from_static("public, max-age=31536000, immutable"));
    response
}
