//! API HTTP + WebSocket : comptes, mondes, sauvegardes, flux temps réel.

use crate::db::{Db, User, WorldRow};
use crate::manager::{Cmd, Inspect, Manager, SPEEDS};
use argon2::password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString};
use argon2::Argon2;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Path, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use futures_util::{SinkExt, StreamExt};
use rand::{Rng, RngCore};
use serde::Deserialize;
use serde_json::{Value, json};
use std::sync::Arc;
use tokio::sync::oneshot;

const COOKIE: &str = "genesis_session";
const SESSION_TTL: i64 = 60 * 60 * 24 * 30;

pub struct Config {
    pub allow_registration: bool,
    pub cookie_secure: bool,
    pub max_worlds: usize,
}

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Db>,
    pub mgr: Arc<Manager>,
    pub cfg: Arc<Config>,
}

pub fn router(state: AppState, static_dir: &str) -> Router {
    let index = format!("{static_dir}/index.html");
    let files = tower_http::services::ServeDir::new(static_dir).fallback(tower_http::services::ServeFile::new(index));
    Router::new()
        .route("/api/health", get(|| async { "ok" }))
        .route("/api/register", post(register))
        .route("/api/login", post(login))
        .route("/api/logout", post(logout))
        .route("/api/me", get(me))
        .route("/api/worlds", get(list_worlds).post(create_world))
        .route("/api/worlds/{id}", axum::routing::patch(rename_world).delete(delete_world))
        .route("/api/worlds/{id}/map", get(world_map))
        .route("/api/worlds/{id}/chronicle", get(chronicle))
        .route("/api/worlds/{id}/snapshots", get(list_snapshots).post(save_snapshot))
        .route("/api/worlds/{id}/snapshots/{sid}", axum::routing::delete(delete_snapshot))
        .route("/api/worlds/{id}/snapshots/{sid}/restore", post(restore_snapshot))
        .route("/api/worlds/{id}/snapshots/{sid}/download", get(download_snapshot))
        .route("/ws/worlds/{id}", get(ws_world))
        .fallback_service(files)
        .with_state(state)
}

// ---------------------------------------------------------------------------
// Erreurs
// ---------------------------------------------------------------------------

pub struct ApiError(StatusCode, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": self.1}))).into_response()
    }
}

impl From<anyhow::Error> for ApiError {
    fn from(e: anyhow::Error) -> Self {
        tracing::error!("{e:#}");
        ApiError(StatusCode::INTERNAL_SERVER_ERROR, "Erreur interne du serveur".into())
    }
}

fn err(code: StatusCode, msg: &str) -> ApiError {
    ApiError(code, msg.into())
}

type ApiResult<T> = Result<T, ApiError>;

// ---------------------------------------------------------------------------
// Authentification
// ---------------------------------------------------------------------------

fn token_from(headers: &HeaderMap) -> Option<String> {
    let raw = headers.get(header::COOKIE)?.to_str().ok()?;
    raw.split(';').find_map(|kv| {
        let (k, v) = kv.trim().split_once('=')?;
        (k == COOKIE).then(|| v.to_string())
    })
}

/// Extracteur : l'utilisateur connecté (sinon 401).
pub struct Auth(pub User);

impl FromRequestParts<AppState> for Auth {
    type Rejection = ApiError;
    async fn from_request_parts(parts: &mut Parts, state: &AppState) -> Result<Self, Self::Rejection> {
        let token = token_from(&parts.headers).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "Non connecté"))?;
        match state.db.session_user(&token)? {
            Some(u) => Ok(Auth(u)),
            None => Err(err(StatusCode::UNAUTHORIZED, "Session expirée")),
        }
    }
}

#[derive(Deserialize)]
struct Credentials {
    username: String,
    password: String,
}

fn session_cookie(state: &AppState, token: &str, max_age: i64) -> HeaderValue {
    let secure = if state.cfg.cookie_secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!("{COOKIE}={token}; HttpOnly; SameSite=Lax; Path=/; Max-Age={max_age}{secure}")).unwrap()
}

async fn open_session(state: &AppState, user: User) -> ApiResult<Response> {
    let mut bytes = [0u8; 32];
    rand::thread_rng().fill_bytes(&mut bytes);
    let token: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    state.db.create_session(&token, user.id, SESSION_TTL)?;
    let mut res = Json(json!({"user": user})).into_response();
    res.headers_mut().insert(header::SET_COOKIE, session_cookie(state, &token, SESSION_TTL));
    Ok(res)
}

fn valid_username(u: &str) -> bool {
    (3..=24).contains(&u.chars().count()) && u.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.')
}

async fn register(State(state): State<AppState>, Json(c): Json<Credentials>) -> ApiResult<Response> {
    let first = state.db.count_users()? == 0;
    if !state.cfg.allow_registration && !first {
        return Err(err(StatusCode::FORBIDDEN, "Les inscriptions sont fermées sur ce serveur."));
    }
    let username = c.username.trim().to_string();
    if !valid_username(&username) {
        return Err(err(StatusCode::BAD_REQUEST, "Pseudo : 3 à 24 caractères (lettres, chiffres, - _ .)."));
    }
    if c.password.chars().count() < 8 {
        return Err(err(StatusCode::BAD_REQUEST, "Le mot de passe doit faire au moins 8 caractères."));
    }
    let pw = c.password.clone();
    let hash = tokio::task::spawn_blocking(move || {
        let salt = SaltString::generate(&mut rand_core::OsRng);
        Argon2::default().hash_password(pw.as_bytes(), &salt).map(|h| h.to_string())
    })
    .await
    .map_err(|e| anyhow::anyhow!("{e}"))?
    .map_err(|e| anyhow::anyhow!("{e}"))?;
    match state.db.create_user(&username, &hash)? {
        Some(u) => {
            tracing::info!("nouveau compte : {}", u.username);
            open_session(&state, u).await
        }
        None => Err(err(StatusCode::CONFLICT, "Ce pseudo est déjà pris.")),
    }
}

async fn login(State(state): State<AppState>, Json(c): Json<Credentials>) -> ApiResult<Response> {
    let found = state.db.user_by_name(c.username.trim())?;
    let ok = match &found {
        Some((_, hash)) => {
            let (hash, pw) = (hash.clone(), c.password.clone());
            tokio::task::spawn_blocking(move || {
                PasswordHash::new(&hash).map(|h| Argon2::default().verify_password(pw.as_bytes(), &h).is_ok()).unwrap_or(false)
            })
            .await
            .unwrap_or(false)
        }
        None => false,
    };
    if !ok {
        // Ralentit les essais de mots de passe en série.
        tokio::time::sleep(std::time::Duration::from_millis(600)).await;
        return Err(err(StatusCode::UNAUTHORIZED, "Pseudo ou mot de passe incorrect."));
    }
    open_session(&state, found.unwrap().0).await
}

async fn logout(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Response> {
    if let Some(t) = token_from(&headers) {
        state.db.delete_session(&t)?;
    }
    let mut res = Json(json!({"ok": true})).into_response();
    res.headers_mut().insert(header::SET_COOKIE, session_cookie(&state, "", 0));
    Ok(res)
}

async fn me(State(state): State<AppState>, headers: HeaderMap) -> ApiResult<Json<Value>> {
    let user = match token_from(&headers) {
        Some(t) => state.db.session_user(&t)?,
        None => None,
    };
    let can_register = state.cfg.allow_registration || state.db.count_users()? == 0;
    Ok(Json(json!({"user": user, "canRegister": can_register})))
}

// ---------------------------------------------------------------------------
// Mondes
// ---------------------------------------------------------------------------

fn own_world(state: &AppState, user: &User, id: i64) -> ApiResult<WorldRow> {
    match state.db.world(id)? {
        Some(w) if w.owner == user.id => Ok(w),
        _ => Err(err(StatusCode::NOT_FOUND, "Monde introuvable")),
    }
}

async fn list_worlds(State(state): State<AppState>, Auth(user): Auth) -> ApiResult<Json<Value>> {
    let mut out = vec![];
    for w in state.db.worlds_of(user.id)? {
        let snaps = state.db.snapshots(w.id)?;
        let last = snaps.first().map(|s| json!({"year": s.year, "population": s.population, "at": s.created_at}));
        out.push(json!({"world": w, "lastSave": last, "saves": snaps.len(), "running": state.mgr.handle(w.id).is_some()}));
    }
    Ok(Json(json!({"worlds": out, "max": state.cfg.max_worlds})))
}

#[derive(Deserialize)]
struct NewWorld {
    name: String,
    size: Option<i64>,
    ocean: Option<f64>,
    climate: Option<f64>,
    mutation: Option<f64>,
    seed: Option<String>,
}

async fn create_world(State(state): State<AppState>, Auth(user): Auth, Json(nw): Json<NewWorld>) -> ApiResult<Json<Value>> {
    if state.db.worlds_of(user.id)?.len() >= state.cfg.max_worlds {
        return Err(err(StatusCode::BAD_REQUEST, &format!("Maximum {} mondes par compte.", state.cfg.max_worlds)));
    }
    let name: String = nw.name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Donne un nom à ton monde."));
    }
    let size = match nw.size.unwrap_or(384) {
        s if s <= 256 => 256,
        s if s <= 384 => 384,
        _ => 512,
    };
    // Graine : un texte libre (même graine = même carte) ou du hasard.
    let seed: i64 = match nw.seed.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
        Some(s) => s.parse::<i64>().unwrap_or_else(|_| {
            s.bytes().fold(1469598103934665603u64, |h, b| (h ^ b as u64).wrapping_mul(1099511628211)) as i64 & 0x7fff_ffff_ffff
        }),
        None => rand::thread_rng().gen_range(1..0x7fff_ffff_ffff),
    };
    let row = state.db.create_world(
        user.id,
        &name,
        seed,
        size,
        nw.ocean.unwrap_or(0.58).clamp(0.3, 0.8),
        nw.climate.unwrap_or(0.0).clamp(-12.0, 12.0),
        nw.mutation.unwrap_or(1.0).clamp(0.2, 5.0),
    )?;
    let mgr = state.mgr.clone();
    let r2 = row.clone();
    tokio::task::spawn_blocking(move || mgr.start(&r2)).await.map_err(|e| anyhow::anyhow!("{e}"))??;
    Ok(Json(json!({"world": row})))
}

#[derive(Deserialize)]
struct Rename {
    name: String,
}

async fn rename_world(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>, Json(r): Json<Rename>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    let name: String = r.name.trim().chars().take(40).collect();
    if name.is_empty() {
        return Err(err(StatusCode::BAD_REQUEST, "Nom vide"));
    }
    state.db.rename_world(id, &name)?;
    Ok(Json(json!({"ok": true})))
}

async fn delete_world(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    state.mgr.stop(id, false).await;
    state.db.delete_world(id)?;
    let _ = std::fs::remove_dir_all(state.mgr.world_dir(id));
    Ok(Json(json!({"ok": true})))
}

async fn ask<T>(state: &AppState, id: i64, make: impl FnOnce(oneshot::Sender<T>) -> Cmd) -> ApiResult<T> {
    let (tx, rx) = oneshot::channel();
    if !state.mgr.send(id, make(tx)) {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "Ce monde ne tourne pas"));
    }
    rx.await.map_err(|_| err(StatusCode::SERVICE_UNAVAILABLE, "Le monde ne répond pas"))
}

async fn world_map(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>) -> ApiResult<Response> {
    own_world(&state, &user, id)?;
    let map = ask(&state, id, Cmd::Map).await?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], map.as_ref().clone()).into_response())
}

async fn chronicle(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    let v = ask(&state, id, Cmd::Chronicle).await?;
    Ok(Json(json!({"events": v})))
}

// ---------------------------------------------------------------------------
// Sauvegardes
// ---------------------------------------------------------------------------

async fn list_snapshots(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    let snaps: Vec<Value> = state
        .db
        .snapshots(id)?
        .into_iter()
        .map(|s| json!({"id": s.id, "name": s.name, "kind": s.kind, "at": s.created_at, "year": s.year, "population": s.population, "bytes": s.bytes}))
        .collect();
    Ok(Json(json!({"snapshots": snaps})))
}

#[derive(Deserialize)]
struct SaveReq {
    name: Option<String>,
}

async fn save_snapshot(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>, Json(r): Json<SaveReq>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    let name: String = r.name.unwrap_or_default().trim().chars().take(60).collect();
    let name = if name.is_empty() { "Sauvegarde".to_string() } else { name };
    let res = ask(&state, id, |reply| Cmd::Save { name, reply }).await?;
    match res {
        Ok(s) => Ok(Json(json!({"snapshot": {"id": s.id, "name": s.name, "year": s.year, "population": s.population}}))),
        Err(e) => Err(ApiError(StatusCode::INTERNAL_SERVER_ERROR, e)),
    }
}

fn own_snapshot(state: &AppState, world: i64, sid: i64) -> ApiResult<crate::db::SnapshotRow> {
    match state.db.snapshot(sid)? {
        Some(s) if s.world == world => Ok(s),
        _ => Err(err(StatusCode::NOT_FOUND, "Sauvegarde introuvable")),
    }
}

async fn restore_snapshot(State(state): State<AppState>, Auth(user): Auth, Path((id, sid)): Path<(i64, i64)>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    let s = own_snapshot(&state, id, sid)?;
    let res = ask(&state, id, |reply| Cmd::Restore { path: s.path.clone(), reply }).await?;
    res.map_err(|e| ApiError(StatusCode::INTERNAL_SERVER_ERROR, e))?;
    Ok(Json(json!({"ok": true})))
}

async fn delete_snapshot(State(state): State<AppState>, Auth(user): Auth, Path((id, sid)): Path<(i64, i64)>) -> ApiResult<Json<Value>> {
    own_world(&state, &user, id)?;
    let s = own_snapshot(&state, id, sid)?;
    if s.kind == "auto" {
        return Err(err(StatusCode::BAD_REQUEST, "La sauvegarde automatique ne peut pas être supprimée."));
    }
    let _ = std::fs::remove_file(&s.path);
    state.db.delete_snapshot(sid)?;
    Ok(Json(json!({"ok": true})))
}

async fn download_snapshot(State(state): State<AppState>, Auth(user): Auth, Path((id, sid)): Path<(i64, i64)>) -> ApiResult<Response> {
    let w = own_world(&state, &user, id)?;
    let s = own_snapshot(&state, id, sid)?;
    let data = tokio::fs::read(&s.path).await.map_err(|e| anyhow::anyhow!("{e}"))?;
    let fname: String = format!("{}-an{}.genesis", w.name, s.year).chars().map(|c| if c.is_alphanumeric() || c == '-' || c == '.' { c } else { '_' }).collect();
    Ok((
        [
            (header::CONTENT_TYPE, "application/octet-stream".to_string()),
            (header::CONTENT_DISPOSITION, format!("attachment; filename=\"{fname}\"")),
        ],
        data,
    )
        .into_response())
}

// ---------------------------------------------------------------------------
// WebSocket : flux temps réel et commandes du joueur
// ---------------------------------------------------------------------------

async fn ws_world(State(state): State<AppState>, Auth(user): Auth, Path(id): Path<i64>, ws: WebSocketUpgrade) -> ApiResult<Response> {
    own_world(&state, &user, id)?;
    if state.mgr.handle(id).is_none() {
        return Err(err(StatusCode::SERVICE_UNAVAILABLE, "Ce monde ne tourne pas"));
    }
    Ok(ws.on_upgrade(move |socket| ws_session(state, id, socket)))
}

#[derive(Deserialize)]
#[serde(tag = "cmd", rename_all = "lowercase")]
enum ClientMsg {
    Spawn { x: f32, y: f32, count: Option<usize> },
    Animals { x: f32, y: f32, carnivore: bool },
    Bless { x: f32, y: f32 },
    Meteor { x: f32, y: f32 },
    Speed { value: f32 },
    Inspect { kind: String, id: Option<u32>, x: Option<f32>, y: Option<f32> },
}

async fn ws_session(state: AppState, id: i64, socket: WebSocket) {
    let Some((tx, mut frames)) = state.mgr.handle(id) else { return };
    let (mut sink, mut stream) = socket.split();
    let (out_tx, mut out_rx) = tokio::sync::mpsc::channel::<Message>(64);

    // Envoi : frames de la simulation + réponses aux inspections.
    let sender = tokio::spawn(async move {
        let (mut meta_seq, mut veg_seq, mut hist_seq) = (0u64, 0u64, 0u64);
        let mut last_entities: usize = 0;
        loop {
            tokio::select! {
                changed = frames.changed() => {
                    if changed.is_err() { break; }
                    let f = frames.borrow_and_update().clone();
                    let ptr = Arc::as_ptr(&f.entities) as usize;
                    if ptr != last_entities && !f.entities.is_empty() {
                        last_entities = ptr;
                        if sink.send(Message::Binary(f.entities.as_ref().clone().into())).await.is_err() { break; }
                    }
                    if f.meta_seq != meta_seq && !f.meta.is_empty() {
                        meta_seq = f.meta_seq;
                        if sink.send(Message::Text(f.meta.as_str().into())).await.is_err() { break; }
                    }
                    if f.veg_seq != veg_seq && !f.veg.is_empty() {
                        veg_seq = f.veg_seq;
                        if sink.send(Message::Binary(f.veg.as_ref().clone().into())).await.is_err() { break; }
                    }
                    if f.history_seq != hist_seq && !f.history.is_empty() {
                        hist_seq = f.history_seq;
                        if sink.send(Message::Text(f.history.as_str().into())).await.is_err() { break; }
                    }
                }
                msg = out_rx.recv() => {
                    match msg {
                        Some(m) => if sink.send(m).await.is_err() { break; },
                        None => break,
                    }
                }
            }
        }
    });

    // Réception : commandes du joueur.
    while let Some(Ok(msg)) = stream.next().await {
        let Message::Text(text) = msg else { continue };
        let Ok(cmd) = serde_json::from_str::<ClientMsg>(&text) else { continue };
        let c = match cmd {
            ClientMsg::Spawn { x, y, count } => Cmd::Spawn { x, y, count: count.unwrap_or(10) },
            ClientMsg::Animals { x, y, carnivore } => Cmd::Animals { x, y, carnivore },
            ClientMsg::Bless { x, y } => Cmd::Bless { x, y },
            ClientMsg::Meteor { x, y } => Cmd::Meteor { x, y },
            ClientMsg::Speed { value } => {
                let v = SPEEDS.iter().copied().min_by(|a, b| (a - value).abs().partial_cmp(&(b - value).abs()).unwrap()).unwrap_or(1.0);
                Cmd::Speed(v)
            }
            ClientMsg::Inspect { kind, id: eid, x, y } => {
                let what = match (kind.as_str(), eid, x, y) {
                    ("human", Some(i), _, _) => Inspect::Human(i),
                    ("village", Some(i), _, _) => Inspect::Village(i),
                    (_, _, Some(x), Some(y)) => Inspect::Tile(x, y),
                    _ => continue,
                };
                let (rtx, rrx) = oneshot::channel();
                if tx.send(Cmd::Inspect(what, rtx)).is_err() {
                    break;
                }
                let out = out_tx.clone();
                tokio::spawn(async move {
                    if let Ok(v) = rrx.await {
                        let _ = out.send(Message::Text(v.to_string().into())).await;
                    }
                });
                continue;
            }
        };
        if tx.send(c).is_err() {
            break;
        }
    }
    sender.abort();
}
