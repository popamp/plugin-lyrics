//! Lyrics for Popamp: a panel plug-in (plug-in API 1.3).
//!
//! When a track starts, the player calls `on_track`. The plug-in asks the
//! lyrics sites in turn (see `search`), turns what it found into lines
//! (see `lrc`) and publishes them once. The player draws the panel, lights
//! the line being sung as the track plays and draws the track's cover;
//! the plug-in is not called again until the next track, or until the
//! panel's Again button is pressed.

pub mod lrc;
pub mod search;

use extism_pdk::*;
use popamp_plugin_api::{HttpRequest, HttpResponse, Line, NowPlaying, PanelCommand, Publish, Version, VERSION};
use search::{Found, Query, Site};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[host_fn]
extern "ExtismHost" {
    fn popamp_http(req: Json<HttpRequest>) -> Json<HttpResponse>;
    fn popamp_publish(p: Json<Publish>) -> Json<popamp_plugin_api::Done>;
}

/// The track that plays, for Again.
static PLAYING: Mutex<Option<NowPlaying>> = Mutex::new(None);

/// LRCLIB asks programs to say who they are.
const AGENT: &str = "Popamp lyrics plug-in (https://github.com/popamp/plugin-lyrics)";

#[plugin_fn]
pub fn api_version(_: String) -> FnResult<Json<Version>> {
    Ok(Json(VERSION))
}

#[plugin_fn]
pub fn on_track(Json(t): Json<NowPlaying>) -> FnResult<()> {
    *PLAYING.lock().unwrap_or_else(|e| e.into_inner()) = Some(t.clone());
    show(&t)
}

#[plugin_fn]
pub fn on_command(Json(c): Json<PanelCommand>) -> FnResult<()> {
    let playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match (c.command.as_str(), playing) {
        ("reload", Some(t)) => show(&t),
        _ => Ok(()),
    }
}

/// Finds the lyrics of `t` and publishes them, saying where they came
/// from or why there are none.
fn show(t: &NowPlaying) -> FnResult<()> {
    let Some(q) = Query::of(t) else {
        return publish(said("No artist and title to search by", Vec::new()));
    };
    publish(said("Searching…", Vec::new()))?;
    let (status, lines) = find(&q);
    publish(said(&status, lines))
}

/// The first site's lyrics, as the status line and the lines.
fn find(q: &Query) -> (String, Vec<Line>) {
    let mut unreachable = None;
    for (site, url) in q.urls() {
        let answer = get(&url);
        if let Some(why) = &answer.error {
            unreachable = Some(why.clone());
            continue;
        }
        match search::read(site, q, answer.status, &answer.body) {
            Found::Timed(lrc) => return (from(site), lrc::parse(&lrc)),
            Found::Plain(text) => return (format!("{} (not timed)", from(site)), lrc::plain(&text)),
            Found::Instrumental => return ("Instrumental".into(), Vec::new()),
            Found::Nothing => {}
        }
    }
    match unreachable {
        Some(why) => (format!("No lyrics: {why}"), Vec::new()),
        None => ("No lyrics found".into(), Vec::new()),
    }
}

fn from(site: Site) -> String {
    format!("From {}", site.name())
}

fn said(status: &str, lines: Vec<Line>) -> Publish {
    Publish::default().text("status", status).lines("lyrics", lines)
}

fn get(url: &str) -> HttpResponse {
    let headers = BTreeMap::from([("User-Agent".to_string(), AGENT.to_string())]);
    let req = HttpRequest { method: "GET".into(), url: url.into(), headers, body: None };
    // SAFETY: a host function of the player, declared above as it is.
    match unsafe { popamp_http(Json(req)) } {
        Ok(Json(answer)) => answer,
        Err(e) => HttpResponse { error: Some(e.to_string()), ..HttpResponse::default() },
    }
}

fn publish(p: Publish) -> FnResult<()> {
    // SAFETY: a host function of the player, declared above as it is.
    let done = unsafe { popamp_publish(Json(p))? }.0;
    if let Some(why) = done.error {
        log!(LogLevel::Warn, "the player refused the lyrics: {why}");
    }
    Ok(())
}
