use std::{
    collections::{HashSet, VecDeque},
    sync,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use hyper::{
    Request, StatusCode,
    header::{CONTENT_TYPE, REFERER},
};
use serde_json::{Map, Value, json};
use tokio::sync::{Mutex, Notify};

use crate::{
    answer::Answer,
    limits::Turnstile,
    web::{Failure, Web},
};

/// HowLongToBeat refuses the 61st question within a minute, and all players share them.
pub const MINUTE: Duration = Duration::from_millis(if cfg!(test) { 600 } else { 60_000 });
pub const PER_MINUTE: usize = if cfg!(test) { 5 } else { 50 };
const MOST_WAITING: usize = 5000;

/// HowLongToBeat has no public API. Its own search hands out a pass first and wants it back with every search.
pub struct Hltb {
    host: String,
    pass: Mutex<Option<Value>>,
    gate: Turnstile,
    waiting: sync::Mutex<VecDeque<String>>,
    came: Notify,
}

impl Hltb {
    pub fn new(host: String) -> Self {
        Self {
            host,
            pass: Mutex::new(None),
            gate: Turnstile::new(PER_MINUTE, MINUTE, 8),
            waiting: sync::Mutex::default(),
            came: Notify::new(),
        }
    }

    pub async fn search(&self, web: &Web, title: &str) -> Result<Answer, Failure> {
        let Some(_turn) = self.gate.enter_now().await else {
            return Ok(self.put_off(title));
        };
        let mut refused = None;
        loop {
            let pass = self.pass(web, refused.as_ref()).await?;
            let mut request = Request::post(format!("{}/api/search/site", self.host))
                .header(CONTENT_TYPE, "application/json")
                .header(REFERER, format!("{}/", self.host))
                .header("x-auth-token", pass["token"].as_str().unwrap_or_default());
            let mut question = question(title);
            if let (Some(key), Some(value)) = (pass["hpKey"].as_str(), pass.get("hpVal")) {
                let text = value.as_str().map_or_else(|| value.to_string(), str::to_owned);
                request = request.header("x-hp-key", key).header("x-hp-val", text);
                question[key] = value.clone();
            }
            let answer = web.ask(request, question.to_string()).await?;
            if answer.status.is_success() {
                let reply: Value = serde_json::from_slice(&answer.plain()?)?;
                let games = reply["data"].as_array().ok_or("HowLongToBeat sent no list")?;
                return Ok(Answer::json(StatusCode::OK, &results(games, title)));
            }
            if answer.status == StatusCode::TOO_MANY_REQUESTS {
                self.gate.use_up();
                return Ok(self.put_off(title));
            }
            if refused.is_some() {
                return Err(format!("HowLongToBeat answered {}", answer.status).into());
            }
            refused = Some(pass);
        }
    }

    fn put_off(&self, title: &str) -> Answer {
        let mut waiting = self.waiting.lock().unwrap();
        if waiting.len() < MOST_WAITING && !waiting.iter().any(|other| other == title) {
            waiting.push_back(title.to_owned());
            self.came.notify_one();
        }
        Answer::error(
            StatusCode::SERVICE_UNAVAILABLE,
            "HowLongToBeat takes no more questions for now. Ask again in a few minutes.",
        )
    }

    /// The next title that was put off, once HowLongToBeat takes questions again.
    pub async fn next(&self) -> String {
        loop {
            self.gate.opening().await;
            let title = self.waiting.lock().unwrap().pop_front();
            match title {
                Some(title) => return title,
                None => self.came.notified().await,
            }
        }
    }

    async fn pass(&self, web: &Web, refused: Option<&Value>) -> Result<Value, Failure> {
        let mut pass = self.pass.lock().await;
        if let Some(known) = pass.as_ref().filter(|known| Some(*known) != refused) {
            return Ok(known.clone());
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
        let request = Request::get(format!("{}/api/search/site/init?t={now}", self.host)).header(REFERER, format!("{}/", self.host));
        let answer = web.ask(request, "").await?;
        let fresh: Value = serde_json::from_slice(&answer.plain()?)?;
        if fresh["token"].as_str().is_none() {
            return Err(format!("HowLongToBeat gave no pass ({})", answer.status).into());
        }
        *pass = Some(fresh.clone());
        Ok(fresh)
    }
}

fn question(title: &str) -> Value {
    json!({
        "searchType": "games",
        "searchTerms": title.split_whitespace().collect::<Vec<_>>(),
        "searchPage": 1,
        "size": 20,
        "searchOptions": {
            "games": {
                "userId": 0, "platform": "", "sortCategory": "popular", "rangeCategory": "main",
                "rangeTime": { "min": 0, "max": 0 },
                "gameplay": { "perspective": "", "flow": "", "genre": "", "difficulty": "" },
                "rangeYear": { "min": "", "max": "" },
                "modifier": ""
            },
            "users": { "sortCategory": "postcount" },
            "lists": { "sortCategory": "follows" },
            "filter": "", "sort": 0, "randomizer": 0
        },
        "useCache": true
    })
}

fn results(games: &[Value], title: &str) -> Value {
    let mut results: Vec<Value> = games.iter().map(|game| result(game, title)).collect();
    results.sort_by(|a, b| b["similarity"].as_f64().partial_cmp(&a["similarity"].as_f64()).unwrap());
    json!({ "success": true, "count": results.len(), "results": results })
}

// The names are those Codec has always been given; times are in seconds and missing where nobody played that way.
fn result(game: &Value, title: &str) -> Value {
    let mut result = Map::new();
    let mut put = |name: &str, value: Value| {
        if !value.is_null() {
            result.insert(name.to_owned(), value);
        }
    };
    for (name, field) in [
        ("id", "game_id"),
        ("name", "game_name"),
        ("alias", "game_alias"),
        ("type", "game_type"),
        ("reviewScore", "review_score"),
    ] {
        put(name, game[field].clone());
    }
    for (needs, name, field) in [
        ("comp_lvl_sp", "mainTime", "comp_main"),
        ("comp_lvl_sp", "mainExtraTime", "comp_plus"),
        ("comp_lvl_sp", "completionistTime", "comp_100"),
        ("comp_lvl_sp", "allStylesTime", "comp_all"),
        ("comp_lvl_co", "coopTime", "invested_co"),
        ("comp_lvl_mp", "multiplayerTime", "invested_mp"),
    ] {
        if game[needs].as_i64().unwrap_or(0) != 0 {
            put(name, game[field].clone());
        }
    }
    let platforms = game["profile_platform"].as_str().unwrap_or_default();
    put("platforms", platforms.split(", ").filter(|name| !name.is_empty()).collect());
    put("releaseYear", json!(year(&game["release_world"])));
    if let Some(image) = game["game_image"].as_str().filter(|name| !name.is_empty()) {
        put("imageUrl", json!(format!("https://howlongtobeat.com/games/{image}")));
    }
    let alike = |field: &str| similarity(game[field].as_str().unwrap_or_default(), title);
    put("similarity", json!(alike("game_name").max(alike("game_alias"))));
    Value::Object(result)
}

fn year(released: &Value) -> i64 {
    let written = || released.as_str().and_then(|date| date.get(..4)).and_then(|year| year.parse().ok());
    released.as_i64().or_else(written).unwrap_or(0)
}

/// 1 for the same title, otherwise the better of how alike the letters are and how many words they share.
fn similarity(name: &str, title: &str) -> f64 {
    let words = |text: &str| -> Vec<String> {
        text.to_lowercase()
            .split(|letter: char| !letter.is_alphanumeric())
            .filter(|word| !word.is_empty())
            .map(str::to_owned)
            .collect()
    };
    let (name, title) = (words(name), words(title));
    if name.is_empty() || title.is_empty() {
        return 0.0;
    }
    if name == title {
        return 1.0;
    }
    let (a, b): (Vec<char>, Vec<char>) = (name.join(" ").chars().collect(), title.join(" ").chars().collect());
    let letters = 1.0 - distance(&a, &b) as f64 / a.len().max(b.len()) as f64;
    let (in_name, in_title): (HashSet<_>, HashSet<_>) = (name.iter().collect(), title.iter().collect());
    let shared = in_title.intersection(&in_name).count() as f64;
    let found = title.iter().filter(|word| in_name.contains(word)).count() as f64 / title.len() as f64;
    letters.max(found * (0.5 + shared / (in_name.len() + in_title.len()) as f64))
}

fn distance(a: &[char], b: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=b.len()).collect();
    for (i, from) in a.iter().enumerate() {
        let mut diagonal = std::mem::replace(&mut row[0], i + 1);
        for (j, to) in b.iter().enumerate() {
            let replaced = diagonal + usize::from(from != to);
            diagonal = row[j + 1];
            row[j + 1] = replaced.min(diagonal + 1).min(row[j] + 1);
        }
    }
    row[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_carries_what_codec_reads() {
        let games = [
            json!({ "game_id": 118218, "game_name": "Hades II", "comp_lvl_sp": 1, "comp_main": 115328, "comp_100": 380333, "release_world": 2025 }),
            json!({ "game_id": 62941, "game_name": "Hades", "game_alias": "", "game_type": "game", "comp_lvl_sp": 1, "comp_lvl_mp": 0,
                    "comp_main": 85026, "comp_plus": 175351, "comp_100": 342956, "invested_mp": 0, "profile_platform": "Mac, PC",
                    "game_image": "62941_Hades.jpg", "release_world": "2020-09-17" }),
        ];
        let answer = results(&games, "hades");
        assert_eq!((&answer["success"], &answer["count"]), (&json!(true), &json!(2)));
        let first = &answer["results"][0];
        assert_eq!(first["id"], 62941);
        assert_eq!(
            (&first["mainTime"], &first["completionistTime"], &first["releaseYear"]),
            (&json!(85026), &json!(342956), &json!(2020))
        );
        assert_eq!((&first["similarity"], &first["platforms"]), (&json!(1.0), &json!(["Mac", "PC"])));
        assert!(first.get("multiplayerTime").is_none());
        assert!(answer["results"][1]["similarity"].as_f64().unwrap() < 1.0);
    }

    #[test]
    fn similar_titles_score_higher_than_others() {
        assert_eq!(similarity("Baldur's Gate 3", "baldur s gate 3"), 1.0);
        assert!(similarity("The Legend of Zelda: Tears of the Kingdom", "Zelda") > 0.5);
        assert!(similarity("Hades", "Minesweeper") < 0.3);
        assert_eq!(similarity("", "Hades"), 0.0);
        assert_eq!(
            distance(&"kitten".chars().collect::<Vec<_>>(), &"sitting".chars().collect::<Vec<_>>()),
            3
        );
    }
}
