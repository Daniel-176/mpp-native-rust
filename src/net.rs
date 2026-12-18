//! WebSocket client thread: handshake, time sync, ping, note batching, reconnect.
use serde_json::{json, Value};
use std::net::TcpStream;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use tungstenite::client::IntoClientRequest;
use tungstenite::http::HeaderValue;
use tungstenite::stream::MaybeTlsStream;
use crate::{logd, loge, logi, logw};
use tungstenite::{Error as WsError, Message, WebSocket};

pub enum Out {
    Raw(Value),
    StartNote(String, Option<f64>),
    StopNote(String),
    SetChannel(String, Option<Value>),
    SetToken(Option<String>),
    Reconnect,
    Start,
    Quit,
}

pub enum Event {
    Status(String),
    /// Why we are offline (shown under the status line)
    Error(Option<String>),
    Connected,
    Disconnected,
    Msg(Value),
}

pub struct Net {
    pub tx: Sender<Out>,
    pub rx: Receiver<Event>,
    /// serverTime - localTime, in ms
    pub offset: Arc<AtomicI64>,
}

pub fn now_ms() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64() * 1000.0).unwrap_or(0.0)
}

impl Net {
    pub fn spawn(ctx: eframe::egui::Context, url: String, origin: String, token: Option<String>, room: String) -> Net {
        let (tx, rx_out) = channel::<Out>();
        let (tx_ev, rx) = channel::<Event>();
        let offset = Arc::new(AtomicI64::new(0));
        let off2 = offset.clone();
        let tx_panic = tx_ev.clone();
        let ctx_panic = ctx.clone();
        std::thread::spawn(move || {
            let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(ctx, url, origin, token, room, tx_ev, rx_out, off2)));
            if let Err(e) = r {
                let msg = e.downcast_ref::<String>().cloned().or_else(|| e.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
                loge!("network thread panicked: {msg}");
                let _ = tx_panic.send(Event::Error(Some(format!("network thread crashed: {msg}"))));
                ctx_panic.request_repaint();
            }
        });
        Net { tx, rx, offset }
    }
    pub fn send(&self, v: Value) {
        let _ = self.tx.send(Out::Raw(v));
    }
}

type Ws = WebSocket<MaybeTlsStream<TcpStream>>;

fn redact(v: &Value) -> String {
    let mut c = v.clone();
    if let Some(o) = c.as_object_mut() {
        if o.contains_key("token") {
            o.insert("token".into(), json!("[REDACTED]"));
        }
    }
    let s = c.to_string();
    if s.len() > 400 { format!("{}… ({} bytes)", &s.chars().take(400).collect::<String>(), s.len()) } else { s }
}

fn connect(url: &str, origin: &str) -> Result<Ws, String> {
    use std::net::ToSocketAddrs;
    let mut req = url.into_client_request().map_err(|e| format!("bad url: {e}"))?;
    if let Ok(h) = HeaderValue::from_str(origin) {
        req.headers_mut().insert("Origin", h);
    }
    // Browsers always send a User-Agent; some proxies reject requests without one.
    req.headers_mut().insert("User-Agent", HeaderValue::from_static(concat!("mpp-native/", env!("CARGO_PKG_VERSION"))));
    let uri = req.uri().clone();
    let host = uri.host().ok_or("bad url (no host)")?.to_string();
    let port = uri.port_u16().unwrap_or(if uri.scheme_str() == Some("wss") { 443 } else { 80 });
    logi!("resolving {host}:{port}");
    let addrs: Vec<_> = (host.as_str(), port).to_socket_addrs().map_err(|e| format!("DNS failed: {e}"))?.collect();
    logi!("resolved to {} address(es): {:?}", addrs.len(), addrs);
    let mut last = String::from("no addresses");
    let mut stream = None;
    for a in addrs {
        logd!("tcp connect {a}");
        match TcpStream::connect_timeout(&a, Duration::from_secs(6)) {
            Ok(s) => {
                logi!("tcp connected to {a}");
                stream = Some(s);
                break;
            }
            Err(e) => {
                logw!("tcp connect to {a} failed: {e}");
                last = format!("TCP {a}: {e}");
            }
        }
    }
    let stream = stream.ok_or(last)?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    logi!("TLS + websocket handshake (Origin: {origin})");
    let (mut ws, resp) = tungstenite::client_tls(req, stream).map_err(|e| match e {
        tungstenite::HandshakeError::Failure(tungstenite::Error::Http(r)) => {
            let body = r.body().as_ref().map(|b| String::from_utf8_lossy(b).chars().take(200).collect::<String>()).unwrap_or_default();
            format!("HTTP {} during handshake {}", r.status(), body)
        }
        tungstenite::HandshakeError::Failure(e) => format!("handshake failed: {e}"),
        tungstenite::HandshakeError::Interrupted(_) => "handshake timed out".to_string(),
    })?;
    logi!("websocket open, HTTP {}", resp.status());
    for (k, v) in resp.headers() {
        logd!("  < {}: {}", k, v.to_str().unwrap_or("?"));
    }
    let to = Some(Duration::from_millis(5));
    match ws.get_mut() {
        MaybeTlsStream::Plain(s) => {
            let _ = s.set_nodelay(true);
            let _ = s.set_read_timeout(to);
        }
        MaybeTlsStream::Rustls(s) => {
            let _ = s.get_mut().set_nodelay(true);
            let _ = s.get_mut().set_read_timeout(to);
        }
        _ => {}
    }
    Ok(ws)
}

fn send(ws: &mut Ws, v: Value) {
    logd!("-> {}", redact(&v));
    if let Err(e) = ws.send(Message::text(json!([v]).to_string())) {
        logw!("send failed: {e}");
    }
}

#[allow(clippy::too_many_arguments)]
fn run(
    ctx: eframe::egui::Context,
    url: String,
    origin: String,
    mut token: Option<String>,
    room: String,
    tx: Sender<Event>,
    rx: Receiver<Out>,
    offset: Arc<AtomicI64>,
) {
    let emit = |e: Event| {
        let _ = tx.send(e);
        ctx.request_repaint();
    };
    let mut desired: (String, Option<Value>) = (room, None);
    // wait until the UI confirms which token to use
    emit(Event::Status("Offline mode".into()));
    logi!("network thread ready, waiting for the token dialog");
    loop {
        match rx.recv() {
            Ok(Out::Start) | Ok(Out::Reconnect) => break,
            Ok(Out::SetToken(t)) => token = t,
            Ok(Out::SetChannel(id, set)) => desired = (id, set),
            Ok(Out::Quit) | Err(_) => return,
            _ => {}
        }
    }
    logi!("starting. url={url} room={} token={}", desired.0, match &token { Some(t) => format!("set ({} chars)", t.len()), None => "none".into() });
    let mut attempts = 0usize;
    let mut cat: u32 = 0; // the original client's hi counter
    let backoff = [50u64, 2500, 10000];
    loop {
        emit(Event::Status("Connecting...".into()));
        emit(Event::Error(None));
        let mut was_connected = false;
        let mut reason: Option<String> = None;
        match connect(&url, &origin) {
            Err(e) => {
                loge!("connect failed: {e}");
                reason = Some(e);
            }
            Ok(mut ws) => {
                emit(Event::Connected);
                emit(Event::Status("Joining channel...".into()));
                let mut note_buf: Vec<Value> = vec![];
                let mut note_time = 0f64;
                let mut last_flush = Instant::now();
                let mut last_ping = Instant::now();
                let opened = Instant::now();
                let mut sent_hi = false;
                'sess: loop {
                    // The server sends "b" right after open. If it never does, send hi anyway.
                    if !sent_hi && opened.elapsed() > Duration::from_millis(2500) {
                        logw!("no 'b' message within 2.5s, sending hi anyway");
                        let mut hi = json!({"m":"hi"});
                        if let Some(t) = &token {
                            hi["token"] = json!(t);
                        }
                        send(&mut ws, hi);
                        sent_hi = true;
                    }
                    loop {
                        match rx.try_recv() {
                            Ok(Out::Raw(v)) => send(&mut ws, v),
                            Ok(Out::StartNote(n, v)) => {
                                let mut o = json!({"n": n});
                                if let Some(v) = v {
                                    o["v"] = json!((v * 1000.0).round() / 1000.0);
                                }
                                if note_time == 0.0 {
                                    note_time = now_ms();
                                } else {
                                    o["d"] = json!((now_ms() - note_time).round());
                                }
                                note_buf.push(o);
                            }
                            Ok(Out::StopNote(n)) => {
                                let mut o = json!({"n": n, "s": 1});
                                if note_time == 0.0 {
                                    note_time = now_ms();
                                } else {
                                    o["d"] = json!((now_ms() - note_time).round());
                                }
                                note_buf.push(o);
                            }
                            Ok(Out::SetChannel(id, set)) => {
                                desired = (id.clone(), set.clone());
                                let mut m = json!({"m":"ch","_id":id});
                                if let Some(s) = set {
                                    m["set"] = s;
                                }
                                send(&mut ws, m);
                            }
                            Ok(Out::SetToken(t)) => token = t,
                            Ok(Out::Start) => {}
                            Ok(Out::Reconnect) => {
                                logi!("reconnect requested");
                                let _ = ws.close(None);
                                break 'sess;
                            }
                            Ok(Out::Quit) => {
                                let _ = ws.close(None);
                                return;
                            }
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => return,
                        }
                    }
                    if last_flush.elapsed() >= Duration::from_millis(200) {
                        last_flush = Instant::now();
                        if note_time != 0.0 && !note_buf.is_empty() {
                            let t = note_time + offset.load(Ordering::Relaxed) as f64;
                            let m = json!({"m":"n","t":t,"n":std::mem::take(&mut note_buf)});
                            send(&mut ws, m);
                            note_time = 0.0;
                        }
                    }
                    if sent_hi && last_ping.elapsed() >= Duration::from_secs(20) {
                        last_ping = Instant::now();
                        send(&mut ws, json!({"m":"t","e":now_ms()}));
                    }
                    let msgs: Vec<Value> = match ws.read() {
                        Ok(Message::Text(t)) => {
                            logd!("<- {}", if t.len() > 400 { format!("{}…", t.chars().take(400).collect::<String>()) } else { t.to_string() });
                            match serde_json::from_str::<Value>(t.as_str()) {
                                Ok(Value::Array(a)) => a,
                                _ => {
                                    logw!("unparseable text message");
                                    vec![]
                                }
                            }
                        }
                        Ok(Message::Binary(b)) => {
                            logd!("<- binary message ({} bytes)", b.len());
                            decode_binary(&b).into_iter().collect()
                        }
                        Ok(Message::Close(f)) => {
                            let r = match f {
                                Some(f) => format!("closed by server: {} {}", u16::from(f.code), f.reason),
                                None => "closed by server".to_string(),
                            };
                            logw!("{r}");
                            reason = Some(r);
                            break 'sess;
                        }
                        Ok(_) => vec![],
                        Err(WsError::Io(e))
                            if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut) =>
                        {
                            vec![]
                        }
                        Err(WsError::ConnectionClosed) | Err(WsError::AlreadyClosed) => {
                            logw!("connection closed");
                            if reason.is_none() {
                                reason = Some("connection closed".into());
                            }
                            break 'sess;
                        }
                        Err(e) => {
                            loge!("read error: {e}");
                            reason = Some(format!("read error: {e}"));
                            break 'sess;
                        }
                    };
                    for msg in msgs {
                        match msg.get("m").and_then(|m| m.as_str()).unwrap_or("") {
                            // Anti-bot challenge. The original client executes msg.code as JS and
                            // answers with the result. We do not run server-sent code: we answer
                            // with the plain handshake (plus the token, which bypasses the check).
                            "b" => {
                                let code_len = msg.get("code").and_then(|c| c.as_str()).map(|c| c.len()).unwrap_or(0);
                                logi!("got 'b' (anti-bot, code {code_len} chars); replying with hi, token={}", token.is_some());
                                let mut hi = json!({"m":"hi"});
                                if cat > 0 {
                                    hi["\u{1F408}"] = json!(cat);
                                }
                                cat += 1;
                                if let Some(t) = &token {
                                    hi["token"] = json!(t);
                                }
                                send(&mut ws, hi);
                                sent_hi = true;
                            }
                            "hi" => {
                                was_connected = true;
                                logi!("hi received: {}", redact(&msg).chars().take(300).collect::<String>());
                                if let Some(t) = msg.get("t").and_then(|t| t.as_f64()) {
                                    offset.store((t - now_ms()) as i64, Ordering::Relaxed);
                                }
                                if let Some(t) = msg.get("token").and_then(|t| t.as_str()) {
                                    token = Some(t.to_string());
                                }
                                let mut m = json!({"m":"ch","_id":desired.0});
                                if let Some(s) = &desired.1 {
                                    m["set"] = s.clone();
                                }
                                send(&mut ws, m);
                                send(&mut ws, json!({"m":"t","e":now_ms()}));
                                last_ping = Instant::now();
                            }
                            "t" => {
                                if let Some(t) = msg.get("t").and_then(|t| t.as_f64()) {
                                    offset.store((t - now_ms()) as i64, Ordering::Relaxed);
                                }
                            }
                            "ch" => {
                                if let Some(id) = msg.pointer("/ch/_id").and_then(|v| v.as_str()) {
                                    logi!("joined channel {id}");
                                    desired = (id.to_string(), msg.pointer("/ch/settings").cloned());
                                }
                            }
                            "notification" => logi!("server notification: {}", redact(&msg)),
                            _ => {}
                        }
                        emit(Event::Msg(msg));
                    }
                }
            }
        }
        if let Some(r) = &reason {
            emit(Event::Error(Some(r.clone())));
        }
        emit(Event::Disconnected);
        emit(Event::Status("Offline mode".into()));
        attempts = if was_connected { 0 } else { attempts + 1 };
        let ms = backoff[attempts.min(backoff.len() - 1)];
        logi!("offline; reconnecting in {ms}ms (attempt {attempts})");
        let until = Instant::now() + Duration::from_millis(ms);
        while Instant::now() < until {
            match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(Out::Quit) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => return,
                Ok(Out::SetChannel(id, set)) => desired = (id, set),
                Ok(Out::SetToken(t)) => token = t,
                _ => {}
            }
        }
    }
}

fn decode_binary(b: &[u8]) -> Option<Value> {
    if b.len() < 4 {
        return None;
    }
    let n = u32::from_be_bytes([b[0], b[1], b[2], b[3]]) as usize;
    serde_json::from_slice(b.get(4..4 + n)?).ok()
}
