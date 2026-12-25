use std::time::{Duration, Instant};

use bytes::Bytes;
use hyper::{
    Request, StatusCode,
    header::{AUTHORIZATION, CONTENT_TYPE},
};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde_json::Value;
use tokio::{sync::Mutex, time::sleep};

use crate::{
    answer::Answer,
    limits::Turnstile,
    web::{Failure, Web},
};

const A_DAY: Duration = Duration::from_secs(86_400);
const BACKOFFS: [Duration; 3] = [Duration::from_millis(250), Duration::from_millis(500), Duration::from_secs(1)];

pub const GAME_FIELDS: &str = "id,name,slug,url,summary,storyline,first_release_date,aggregated_rating,\
aggregated_rating_count,total_rating,total_rating_count,rating,rating_count,hypes,follows,category,status,game_type,\
game_status,version_title,cover.*,artworks.*,screenshots.*,videos.*,websites.*,genres.*,themes.*,game_modes.*,\
player_perspectives.*,platforms.*,release_dates.*,involved_companies.*,involved_companies.company.*,age_ratings.*,\
alternative_names.*,external_games.*,game_engines.*,keywords.*,language_supports.*,multiplayer_modes.*,collections.*,\
collection.*,franchise.*,franchises.*,similar_games.*,parent_game.*,version_parent.*,dlcs.*,expansions.*,bundles.*,\
remakes.*,remasters.*,ports.*,standalone_expansions.*,expanded_games.*,forks.*,game_localizations.*,tags,checksum,\
created_at,updated_at";

struct Token {
    value: String,
    good_until: Instant,
}

/// IGDB takes four questions a second and eight at a time, from all visitors together.
pub struct Igdb {
    host: String,
    login: String,
    client: String,
    secret: String,
    token: Mutex<Option<Token>>,
    gate: Turnstile,
}

impl Igdb {
    pub fn new(host: String, login: String, client: String, secret: String) -> Self {
        Self {
            host,
            login,
            client,
            secret,
            token: Mutex::new(None),
            gate: Turnstile::new(4, Duration::from_secs(1), 8),
        }
    }

    pub async fn ask(&self, web: &Web, endpoint: &str, question: &Bytes) -> Result<Answer, Failure> {
        let mut refused = None;
        let mut backoffs = BACKOFFS.into_iter();
        loop {
            let token = self.token(web, refused.as_deref()).await?;
            let answer = {
                let _turn = self.gate.enter().await;
                let request = Request::post(format!("{}/v4/{endpoint}", self.host))
                    .header(CONTENT_TYPE, "text/plain")
                    .header("client-id", &self.client)
                    .header(AUTHORIZATION, format!("Bearer {token}"));
                web.ask(request, question.clone()).await?
            };
            match answer.status {
                StatusCode::UNAUTHORIZED if refused.is_none() => refused = Some(token),
                StatusCode::TOO_MANY_REQUESTS => match backoffs.next() {
                    Some(backoff) => sleep(backoff).await,
                    None => return Ok(answer),
                },
                _ => return Ok(answer),
            }
        }
    }

    // Whoever needs a token while one is being fetched waits at the lock and finds it there.
    async fn token(&self, web: &Web, refused: Option<&str>) -> Result<String, Failure> {
        let mut token = self.token.lock().await;
        if let Some(known) = &*token
            && known.good_until > Instant::now()
            && refused != Some(&known.value)
        {
            return Ok(known.value.clone());
        }
        let encoded = |text| utf8_percent_encode(text, NON_ALPHANUMERIC);
        let form = format!(
            "client_id={}&client_secret={}&grant_type=client_credentials",
            encoded(&self.client),
            encoded(&self.secret)
        );
        let request = Request::post(format!("{}/oauth2/token", self.login)).header(CONTENT_TYPE, "application/x-www-form-urlencoded");
        let answer = web.ask(request, form).await?;
        if !answer.status.is_success() {
            return Err(format!("Twitch refused a token with {}", answer.status).into());
        }
        let reply: Value = serde_json::from_slice(&answer.plain()?)?;
        let value = reply["access_token"].as_str().ok_or("Twitch sent no token")?.to_owned();
        let lifetime = Duration::from_secs(reply["expires_in"].as_u64().unwrap_or(0));
        *token = Some(Token {
            value: value.clone(),
            good_until: Instant::now() + lifetime.saturating_sub(A_DAY),
        });
        Ok(value)
    }
}

/// The question of a request body: plain Apicalypse, or JSON that carries it as `query`.
pub fn question(body: &[u8]) -> Option<Bytes> {
    let text = std::str::from_utf8(body).ok()?.trim();
    let wrapped = serde_json::from_str::<Value>(text).ok();
    let question = wrapped.as_ref().and_then(|value| value["query"].as_str()).unwrap_or(text);
    (!question.is_empty()).then(|| Bytes::copy_from_slice(question.as_bytes()))
}

pub fn is_endpoint(name: &str) -> bool {
    let name = name.strip_suffix("/count").unwrap_or(name);
    !name.is_empty() && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
}

pub fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}
