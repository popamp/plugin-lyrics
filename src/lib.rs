//! Lyrics for Popamp: a panel plug-in (plug-in API 1.3).
//!
//! When a track starts, the player calls `on_track`. The plug-in reads
//! the lyrics kept beside the track (`Song.lrc` beside `Song.flac`) when
//! there are, else asks the lyrics sites in turn (see `search`), turns
//! what it found into lines (see `lrc`) and publishes them once; with the
//! `save` setting on it keeps what it found beside the track. A handler's
//! lines show only when it returns, so `on_track` first clears the last
//! track's lyrics and returns, and the search runs in a timer right after.
//! The player draws the panel, lights
//! the line being sung as the track plays and draws the track's cover;
//! the plug-in is not called again until the next track, or until the
//! panel's Again button is pressed: that searches the sites again, past
//! what is kept.

pub mod lrc;
pub mod search;

use extism_pdk::*;
use popamp_plugin_api::{
    Beside, BesideText, BesideWrite, Done, HttpRequest, HttpResponse, Line, NowPlaying, PanelCommand, Publish, SetTimer, Timer,
    Version, When, TIMER_MIN_MS, VERSION,
};
use search::{Found, Query, Site};
use std::collections::BTreeMap;
use std::sync::Mutex;

#[host_fn]
extern "ExtismHost" {
    fn popamp_http(req: Json<HttpRequest>) -> Json<HttpResponse>;
    fn popamp_publish(p: Json<Publish>) -> Json<Done>;
    fn popamp_beside_read(b: Json<Beside>) -> Json<BesideText>;
    fn popamp_beside_write(b: Json<BesideWrite>) -> Json<Done>;
    fn popamp_timer(t: Json<SetTimer>) -> Json<Done>;
}

/// The timer the search of a new track runs in.
const SEARCH: &str = "search";

/// The kind of file the lyrics are kept in beside a track.
const KEPT: &str = "lrc";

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
    match kept(&t) {
        Some(text) => publish(said("From the file beside the track", lrc::parse(&text))),
        None if Query::of(&t).is_none() => show(&t),
        None => {
            publish(said("Searching…", Vec::new()))?;
            search_soon()
        }
    }
}

#[plugin_fn]
pub fn on_timer(Json(timer): Json<Timer>) -> FnResult<()> {
    let playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match (timer.id.as_str(), playing) {
        (SEARCH, Some(t)) => show(&t),
        _ => Ok(()),
    }
}

/// Runs the search of the track that plays as soon as the player allows.
fn search_soon() -> FnResult<()> {
    let t = SetTimer { id: SEARCH.into(), when: When::After(TIMER_MIN_MS) };
    // SAFETY: a host function of the player, declared above as it is.
    let done = unsafe { popamp_timer(Json(t))? }.0;
    done.error.map_or(Ok(()), |why| Err(Error::msg(why).into()))
}

#[plugin_fn]
pub fn on_command(Json(c): Json<PanelCommand>) -> FnResult<()> {
    let playing = PLAYING.lock().unwrap_or_else(|e| e.into_inner()).clone();
    match (c.command.as_str(), playing) {
        ("reload", Some(t)) => show(&t),
        _ => Ok(()),
    }
}

/// Finds the lyrics of `t` on the sites and publishes them, saying where
/// they came from or why there are none; keeps them beside the track when
/// the user asked for that.
fn show(t: &NowPlaying) -> FnResult<()> {
    let Some(q) = Query::of(t) else {
        return publish(said("No artist and title to search by", Vec::new()));
    };
    let (mut status, lines, text) = find(&q);
    if let Some(text) = text.filter(|_| saving()) {
        if let Err(why) = keep(t, &text) {
            status = format!("{status}; not saved: {why}");
        }
    }
    publish(said(&status, lines))
}

/// The lyrics kept beside `t`, if there are any.
fn kept(t: &NowPlaying) -> Option<String> {
    // SAFETY: a host function of the player, declared above as it is.
    let answer = unsafe { popamp_beside_read(Json(Beside { track: t.id, ext: KEPT.into() })) }.ok()?.0;
    if let Some(why) = &answer.error {
        log!(LogLevel::Info, "no lyrics beside the track: {why}");
    }
    answer.text.filter(|text| !text.trim().is_empty())
}

/// Keeps `text` beside `t`.
fn keep(t: &NowPlaying, text: &str) -> Result<(), String> {
    let w = BesideWrite { track: t.id, ext: KEPT.into(), text: text.into() };
    // SAFETY: a host function of the player, declared above as it is.
    let done = unsafe { popamp_beside_write(Json(w)) }.map_err(|e| e.to_string())?.0;
    done.error.map_or(Ok(()), Err)
}

/// The user's `save` setting: off unless turned on.
fn saving() -> bool {
    config::get("save").ok().flatten().is_some_and(|v| v == "true")
}

/// The first site's lyrics, as the status line, the lines and the text
/// to keep beside the track.
fn find(q: &Query) -> (String, Vec<Line>, Option<String>) {
    let mut unreachable = None;
    for (site, url) in q.urls() {
        let answer = get(&url);
        if let Some(why) = &answer.error {
            unreachable = Some(why.clone());
            continue;
        }
        match search::read(site, q, answer.status, &answer.body) {
            Found::Timed(lrc) => return (from(site), lrc::parse(&lrc), Some(lrc)),
            Found::Plain(text) => return (format!("{} (not timed)", from(site)), lrc::plain(&text), Some(text)),
            Found::Instrumental => return ("Instrumental".into(), Vec::new(), None),
            Found::Nothing => {}
        }
    }
    match unreachable {
        Some(why) => (format!("No lyrics: {why}"), Vec::new(), None),
        None => ("No lyrics found".into(), Vec::new(), None),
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
