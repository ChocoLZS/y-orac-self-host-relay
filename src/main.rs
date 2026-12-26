mod limits;
mod sockets;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Path, State},
    http::{HeaderMap, StatusCode},
    routing::{get, post, put},
};
use limits::{Budget, Limits, full};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env, fs,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::{SystemTime, UNIX_EPOCH},
};
use subtle::ConstantTimeEq;

type Hash = [u8; 32];
type Error = (StatusCode, Json<Value>);
type Reply = Result<Json<Value>, Error>;
type App = Arc<Mutex<Store>>;
fn err(code: u16, msg: &str) -> Error {
    (
        StatusCode::from_u16(code).unwrap(),
        Json(json!({"error":msg})),
    )
}
fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn valid(s: &str, min: usize, max: usize) -> bool {
    (min..=max).contains(&s.len())
        && s.bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_-".contains(&c))
}
fn hash(s: &str) -> Hash {
    Sha256::digest(s).into()
}
fn bearer(h: &HeaderMap) -> Result<Hash, Error> {
    h.get("authorization")
        .and_then(|v| v.to_str().ok())
        .and_then(|s| s.strip_prefix("Bearer "))
        .filter(|s| valid(s, 32, 256))
        .map(hash)
        .ok_or_else(|| err(401, "unauthorized"))
}

#[derive(Serialize, Deserialize, Clone)]
struct Phone {
    secret: Hash,
    added: u64,
    first: Option<u64>,
    last: Option<u64>,
}
#[derive(Serialize, Deserialize, Clone, Default)]
struct Host {
    owner: Hash,
    key: Hash,
    phones: HashMap<String, Phone>,
    legacy: bool,
    legacy_seen: Option<u64>,
}
struct Store {
    limits: Limits,
    budget: Budget,
    path: PathBuf,
    owners: Vec<Hash>,
    hosts: HashMap<String, Host>,
    live: HashMap<String, sockets::Live>,
}
impl Store {
    fn check(&self, id: &str, h: &HeaderMap) -> Result<Hash, Error> {
        let key = bearer(h)?;
        if self
            .hosts
            .get(id)
            .is_some_and(|host| bool::from(host.key.ct_eq(&key)))
        {
            Ok(key)
        } else {
            Err(err(401, "unauthorized"))
        }
    }
    // Replace the file before publishing changes to concurrent requests.
    fn save(&mut self, id: &str, host: Host) -> Result<(), Error> {
        let mut next = self.hosts.clone();
        next.insert(id.to_owned(), host);
        let write = || -> std::io::Result<()> {
            let mut tmp = tempfile::NamedTempFile::new_in(self.path.parent().unwrap())?;
            serde_json::to_writer(tmp.as_file_mut(), &next)?;
            tmp.as_file().sync_all()?;
            tmp.persist(&self.path)?;
            Ok(())
        };
        write().map_err(|e| {
            eprintln!("state write: {e}");
            err(500, "storage_failed")
        })?;
        self.hosts = next;
        Ok(())
    }
}
async fn register(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Reply {
    let owner = bearer(&h)?;
    let mut s = app.lock().unwrap();
    if !s.owners.iter().any(|x| bool::from(x.ct_eq(&owner))) {
        return Err(err(403, "owned_by_another_desktop"));
    }
    if !valid(&id, 16, 64) {
        return Err(err(400, "invalid_host"));
    }
    let key = body["key"]
        .as_str()
        .filter(|v| valid(v, 32, 256))
        .ok_or_else(|| err(400, "invalid_key"))?;
    if !s.hosts.contains_key(&id) && full(s.hosts.len(), s.limits.max_hosts) {
        return Err(err(409, "too_many_hosts"));
    }
    let mut host = s.hosts.get(&id).cloned().unwrap_or_default();
    if s.hosts.contains_key(&id) && host.owner != owner {
        return Err(err(409, "host_id_taken"));
    }
    let changed = host.key != hash(key);
    host.owner = owner;
    host.key = hash(key);
    s.save(&id, host)?;
    if changed {
        s.live.remove(&id);
    }
    Ok(Json(json!({"ok":true})))
}
async fn list(State(app): State<App>, Path(id): Path<String>, h: HeaderMap) -> Reply {
    let s = app.lock().unwrap();
    s.check(&id, &h)?;
    let host = &s.hosts[&id];
    let count = |key: &str| s.live.get(&id).map_or(0, |x| x.count(key));
    let phones:Vec<_>=host.phones.iter().map(|(k,p)|json!({"id":k,"addedAt":p.added,"firstSeen":p.first,"lastSeen":p.last,"connected":count(k)})).collect();
    Ok(Json(
        json!({"ok":true,"phones":phones,"legacy":{"allowed":host.legacy,"lastSeen":host.legacy_seen,"connected":count("legacy")}}),
    ))
}
async fn add(
    State(app): State<App>,
    Path((id, p)): Path<(String, String)>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Reply {
    let mut s = app.lock().unwrap();
    s.check(&id, &h)?;
    if !valid(&p, 8, 32) {
        return Err(err(400, "invalid_phone"));
    }
    let secret = body["secret"]
        .as_str()
        .filter(|v| valid(v, 22, 64))
        .ok_or_else(|| err(400, "invalid_secret"))?;
    let mut host = s.hosts[&id].clone();
    if host.phones.contains_key(&p) {
        return Err(err(409, "phone_exists"));
    }
    if full(host.phones.len(), s.limits.max_devices_per_host) {
        return Err(err(409, "too_many_phones"));
    }
    host.phones.insert(
        p,
        Phone {
            secret: hash(secret),
            added: now(),
            first: None,
            last: None,
        },
    );
    s.save(&id, host)?;
    Ok(Json(json!({"ok":true})))
}
async fn remove(
    State(app): State<App>,
    Path((id, p)): Path<(String, String)>,
    h: HeaderMap,
) -> Reply {
    let mut s = app.lock().unwrap();
    s.check(&id, &h)?;
    if !valid(&p, 8, 32) {
        return Err(err(400, "invalid_phone"));
    }
    let mut host = s.hosts[&id].clone();
    let removed = host.phones.remove(&p).is_some();
    s.save(&id, host)?;
    if let Some(l) = s.live.get_mut(&id) {
        l.revoke(&p)
    }
    Ok(Json(json!({"ok":true,"removed":removed})))
}
async fn legacy(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    Json(body): Json<Value>,
) -> Reply {
    let mut s = app.lock().unwrap();
    s.check(&id, &h)?;
    let allowed = body["allowed"]
        .as_bool()
        .ok_or_else(|| err(400, "invalid_body"))?;
    let mut host = s.hosts[&id].clone();
    host.legacy = allowed;
    s.save(&id, host)?;
    if !allowed && let Some(l) = s.live.get_mut(&id) {
        l.revoke("legacy")
    }
    Ok(Json(json!({"ok":true,"allowed":allowed})))
}
// Keep the upstream wire version separate from the server release.
const VERSION: &str = "1.3.1";
async fn health() -> Json<Value> {
    Json(
        json!({"ok":true,"service":"orca-cloudflare-relay","protocol":3,"version":VERSION,"implementation":"y-orac-self-host-relay","serverVersion":env!("CARGO_PKG_VERSION")}),
    )
}
#[tokio::main]
async fn main() -> std::io::Result<()> {
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Config {
        listen: String,
        state: PathBuf,
        owner_tokens: Vec<String>,
        #[serde(default)]
        limits: Limits,
    }
    let file = env::current_dir()?.join(env::args().nth(1).unwrap_or("relay.toml".into()));
    let config: Config = toml::from_str(fs::read_to_string(&file)?.trim_start_matches('\u{feff}'))
        .map_err(|_| std::io::Error::other("invalid relay TOML"))?;
    let budget = Budget::new(config.limits.max_websockets)?;
    let mut owners = Vec::new();
    for token in config.owner_tokens {
        if !valid(&token, 32, 256) || token.starts_with("paste-") {
            return Err(std::io::Error::other("invalid owner token"));
        }
        owners.push(hash(&token));
    }
    if owners.is_empty() {
        eprintln!("no owner tokens configured; registration disabled")
    }
    let path = file.parent().unwrap().join(config.state);
    fs::create_dir_all(path.parent().unwrap())?;
    let mut hosts: HashMap<String, Host> = match fs::read(&path) {
        Ok(data) => serde_json::from_slice(&data)?,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => HashMap::new(),
        Err(e) => return Err(e),
    };
    hosts.retain(|_, host| owners.contains(&host.owner));
    let app = Arc::new(Mutex::new(Store {
        limits: config.limits,
        budget,
        path,
        owners,
        hosts,
        live: HashMap::new(),
    }));
    let router = Router::new()
        .route("/", get(health))
        .route("/health", get(health))
        .route("/v1/hosts/{host}/register", post(register))
        .route("/v1/hosts/{host}/phones", get(list))
        .route("/v1/hosts/{host}/phones/{phone}", put(add).delete(remove))
        .route("/v1/hosts/{host}/legacy", put(legacy))
        .route("/v1/hosts/{host}/control", get(sockets::control))
        .route("/v1/hosts/{host}/data/{conn}", get(sockets::data))
        .route("/v1/c/{host}/{phone}", get(sockets::phone))
        .route("/v1/c/{host}", get(sockets::phone))
        .layer(DefaultBodyLimit::max(4096))
        .with_state(app);
    let listener = tokio::net::TcpListener::bind(config.listen).await?;
    println!("listening {}", listener.local_addr()?);
    eprintln!("relay limits: {:?}", config.limits);
    axum::serve(
        listener,
        router.into_make_service_with_connect_info::<std::net::SocketAddr>(),
    )
    .await
}
