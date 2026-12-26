use super::*;
use axum::extract::{
    ConnectInfo,
    ws::{CloseFrame, Message, WebSocket, WebSocketUpgrade},
};
use axum::response::Response;
use std::{
    net::{IpAddr, SocketAddr},
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, oneshot},
    time::timeout,
};
type Upgrade = Result<Response, Error>;
#[derive(Default)]
pub(super) struct Live {
    control: Option<mpsc::Sender<Message>>,
    pairs: HashMap<String, Pair>,
    recent: HashMap<IpAddr, Vec<Instant>>,
}
struct Pair {
    access: String,
    ip: IpAddr,
    data: Option<oneshot::Sender<WebSocket>>,
    _cancel: oneshot::Sender<()>,
}
impl Live {
    pub fn count(&self, k: &str) -> usize {
        self.pairs.values().filter(|p| p.access == k).count()
    }
    pub fn revoke(&mut self, k: &str) {
        self.pairs.retain(|_, v| v.access != k)
    }
    fn rate(&mut self, ip: IpAddr, max: usize) -> Result<(), Error> {
        if max == 0 {
            return Ok(());
        }
        self.recent.retain(|_, v| {
            v.retain(|t| t.elapsed().as_secs() < 60);
            !v.is_empty()
        });
        let v = self.recent.entry(ip).or_default();
        if v.len() >= max {
            return Err(err(429, "rate_limited"));
        }
        v.push(Instant::now());
        Ok(())
    }
}
fn close(code: u16) -> Message {
    Message::Close(Some(CloseFrame {
        code,
        reason: "".into(),
    }))
}
fn text(v: Value) -> Message {
    Message::Text(v.to_string().into())
}
async fn send(ws: &mut WebSocket, m: Message) -> bool {
    matches!(
        timeout(Duration::from_secs(10), ws.send(m)).await,
        Ok(Ok(()))
    )
}
pub async fn control(
    State(app): State<App>,
    Path(id): Path<String>,
    h: HeaderMap,
    ws: Result<WebSocketUpgrade, axum::extract::ws::rejection::WebSocketUpgradeRejection>,
) -> Upgrade {
    let (key, slot) = {
        let s = app.lock().unwrap();
        (s.check(&id, &h)?, s.budget.reserve(1)?)
    };
    let ws = ws.map_err(|_| err(426, "websocket_upgrade_required"))?;
    Ok(ws
        .max_message_size(4096)
        .on_upgrade(move |mut socket| async move {
            let _slot = slot;
            let (tx, mut rx) = mpsc::channel(32);
            {
                let mut s = app.lock().unwrap();
                if s.hosts[&id].key != key {
                    return;
                }
                s.live.entry(id.clone()).or_default().control = Some(tx);
            }
            if !send(&mut socket, text(json!({"t":"hello","version":VERSION}))).await {
                return;
            }
            loop {
                let msg = tokio::select! {
                    cmd = rx.recv() => cmd.unwrap_or_else(|| close(4000)),
                    input = timeout(Duration::from_secs(90), socket.recv()) => match input {
                        Ok(Some(Ok(Message::Text(t)))) if t == "ping" => Message::Text("pong".into()),
                        Ok(Some(Ok(Message::Close(_)))) => break,
                        Ok(Some(Ok(_))) => continue,
                        _ => break
                    }
                };
                let end = matches!(msg, Message::Close(_));
                if !send(&mut socket, msg).await || end {
                    break;
                }
            }
        }))
}
pub async fn data(
    State(app): State<App>,
    Path((id, conn)): Path<(String, String)>,
    h: HeaderMap,
    ws: WebSocketUpgrade,
) -> Upgrade {
    let mut s = app.lock().unwrap();
    s.check(&id, &h)?;
    let tx = s
        .live
        .get_mut(&id)
        .and_then(|l| l.pairs.get_mut(&conn))
        .and_then(|p| p.data.take())
        .ok_or_else(|| err(410, "phone_gone"))?;
    Ok(ws
        .max_message_size(16 << 20)
        .on_upgrade(move |socket| async move {
            let _ = tx.send(socket);
        }))
}
pub async fn phone(
    State(app): State<App>,
    Path(params): Path<HashMap<String, String>>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    h: HeaderMap,
    ws: WebSocketUpgrade,
) -> Upgrade {
    let id = params["host"].clone();
    let ip = if peer.ip().is_loopback() {
        h.get("x-real-ip")
            .and_then(|x| x.to_str().ok()?.parse().ok())
            .unwrap_or(peer.ip())
    } else {
        peer.ip()
    };
    let conn = format!("{:032x}", rand::random::<u128>());
    let (tx, rx) = oneshot::channel();
    let (cancel, mut stop) = oneshot::channel();
    let deny = || err(403, "phone_not_allowed");
    let slots;
    {
        let mut s = app.lock().unwrap();
        let mut host = s.hosts.get(&id).ok_or_else(deny)?.clone();
        let access = match params.get("phone") {
            None if host.legacy => {
                host.legacy_seen = Some(now());
                "legacy"
            }
            Some(k) => {
                let (pid, secret) = k.split_once('.').ok_or_else(deny)?;
                let p = host.phones.get_mut(pid).ok_or_else(deny)?;
                if !bool::from(p.secret.ct_eq(&hash(secret))) {
                    return Err(deny());
                }
                p.first.get_or_insert_with(now);
                p.last = Some(now());
                pid
            }
            _ => return Err(deny()),
        };
        let limits = s.limits;
        let live = s.live.entry(id.clone()).or_default();
        live.rate(ip, limits.max_attempts_per_minute)?;
        if full(live.pairs.len(), limits.max_connections_per_host) {
            return Err(err(503, "too_many_connections"));
        }
        if limits.max_connections_per_ip != 0
            && live.pairs.values().filter(|p| p.ip == ip).count() >= limits.max_connections_per_ip
        {
            return Err(err(429, "too_many_connections"));
        }
        let offline = || err(503, "host_offline");
        let permit = live
            .control
            .clone()
            .ok_or_else(offline)?
            .try_reserve_owned()
            .map_err(|_| offline())?;
        // Reserve the client and its matching data socket together, before upgrading.
        slots = s.budget.reserve(2)?;
        s.save(&id, host)?;
        s.live.get_mut(&id).unwrap().pairs.insert(
            conn.clone(),
            Pair {
                access: access.to_owned(),
                ip,
                data: Some(tx),
                _cancel: cancel,
            },
        );
        permit.send(text(
            json!({"t":"open","id":conn,"phone":(access!="legacy").then_some(access)}),
        ));
    }
    // Drop the reservation even when the HTTP upgrade itself fails.
    let guard = Reservation(app, id, conn);
    Ok(ws
        .max_message_size(16 << 20)
        .on_upgrade(move |mut phone| async move {
            let _slots = slots;
            let result = tokio::select! {
                _ = &mut stop => { send(&mut phone, close(4003)).await; return; },
                result = timeout(Duration::from_secs(15),rx) => result,
            };
            if let Ok(Ok(mut desktop)) = result {
                tokio::select! {
                    _ = &mut stop => {
                        tokio::join!(send(&mut phone, close(4003)), send(&mut desktop,close(4003)));
                    },
                    _ = splice(&mut phone, &mut desktop) => {}
                }
            } else {
                send(&mut phone, close(1013)).await;
            }
            drop(guard);
        }))
}
struct Reservation(App, String, String);
impl Drop for Reservation {
    fn drop(&mut self) {
        if let Some(l) = self.0.lock().unwrap().live.get_mut(&self.1) {
            l.pairs.remove(&self.2);
        }
    }
}
// Read only when a peer is attached. TCP backpressure bounds pre-attach buffering.
async fn splice(a: &mut WebSocket, b: &mut WebSocket) {
    loop {
        let (m, dst) = tokio::select! {m=a.recv()=>(m,&mut *b),m=b.recv()=>(m,&mut *a)};
        let msg = match m {
            Some(Ok(Message::Ping(_) | Message::Pong(_))) => continue,
            Some(Ok(Message::Close(c))) => {
                send(dst, Message::Close(c)).await;
                break;
            }
            Some(Ok(m)) => m,
            _ => {
                send(dst, close(1000)).await;
                break;
            }
        };
        if !send(dst, msg).await {
            break;
        }
    }
}
