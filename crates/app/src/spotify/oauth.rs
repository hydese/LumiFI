//! Signing in to Spotify in the browser: OAuth with PKCE (no secret), the same client id and
//! redirect as `librespot --enable-oauth`. LumiFi's own small server waits for the browser on
//! 127.0.0.1:5588: it takes every connection (browsers open spare ones and ask for the icon),
//! answers each, and stops at the one that brings the code. It can be cancelled and gives up
//! after a while, so the sign-in never waits forever.

use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{anyhow, bail};
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const CLIENT_ID: &str = "65b708073fc0480ea92a077233ca87bd";
pub const PORT: u16 = 5588;
const AUTHORIZE: &str = "https://accounts.spotify.com/authorize";
const TOKEN: &str = "https://accounts.spotify.com/api/token";
/// How long the browser has to come back.
const WAIT: Duration = Duration::from_secs(10 * 60);

pub fn redirect() -> String {
    format!("http://127.0.0.1:{PORT}/login")
}

/// Moves on with every sign-in and with "Annulla": a server whose number is no longer the
/// current one stops waiting (and frees the port).
static ATTEMPT: AtomicU64 = AtomicU64::new(0);

pub fn cancel() {
    ATTEMPT.fetch_add(1, Ordering::Relaxed);
}

#[derive(Debug, Clone)]
pub struct Token {
    pub access: String,
    pub refresh: String,
    /// Seconds from now.
    pub expires_in: u64,
}

#[derive(Deserialize)]
struct TokenAnswer {
    access_token: String,
    #[serde(default)]
    refresh_token: Option<String>,
    #[serde(default)]
    expires_in: Option<u64>,
}

fn base64url(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = match chunk.len() {
            3 => u32::from(chunk[0]) << 16 | u32::from(chunk[1]) << 8 | u32::from(chunk[2]),
            2 => u32::from(chunk[0]) << 16 | u32::from(chunk[1]) << 8,
            _ => u32::from(chunk[0]) << 16,
        };
        let count = chunk.len() + 1;
        for i in 0..count {
            out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

fn random_text(bytes: usize) -> String {
    let mut data = Vec::with_capacity(bytes);
    let mut rng = crate::queue::Rng::from_entropy();
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    while data.len() < bytes {
        data.extend_from_slice(&(rng.next_u64() ^ nanos).to_le_bytes());
    }
    data.truncate(bytes);
    base64url(&data)
}

fn challenge(verifier: &str) -> String {
    base64url(&Sha256::digest(verifier.as_bytes()))
}

fn encode(text: &str) -> String {
    super::web::encode(text)
}

/// The value of `key` in a query string (`a=1&b=2`).
fn query_value(query: &str, key: &str) -> Option<String> {
    query.split('&').find_map(|pair| {
        let (k, v) = pair.split_once('=')?;
        (k == key).then(|| decode(v))
    })
}

fn decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => {
                let hex = std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("");
                match u8::from_str_radix(hex, 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 3;
                    }
                    Err(_) => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn page(title: &str, text: &str) -> String {
    format!(
        "<!doctype html><html lang=\"it\"><head><meta charset=\"utf-8\"><title>LumiFi</title>\
<style>body{{font-family:system-ui,sans-serif;background:#161618;color:#eee;display:flex;\
align-items:center;justify-content:center;height:100vh;margin:0}}div{{text-align:center;max-width:460px}}\
h1{{font-size:22px;margin:0 0 8px}}p{{color:#aaa;margin:0;line-height:1.5}}</style></head>\
<body><div><h1>{title}</h1><p>{text}</p></div></body></html>"
    )
}

fn answer(stream: &mut TcpStream, status: &str, body: &str) {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(response.as_bytes());
    let _ = stream.flush();
}

/// What one connection brought: the code, Spotify's refusal, or nothing useful.
enum Visit {
    Code(String),
    Refused(String),
    Other,
}

fn serve(stream: &mut TcpStream, state: &str) -> Visit {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(3)));
    let mut line = String::new();
    if BufReader::new(&*stream).read_line(&mut line).is_err() || line.is_empty() {
        // A spare connection the browser opened and didn't use.
        return Visit::Other;
    }
    let target = line.split_whitespace().nth(1).unwrap_or("");
    let Some(query) = target
        .strip_prefix("/login?")
        .or_else(|| target.strip_prefix("/?"))
    else {
        answer(stream, "404 Not Found", "");
        return Visit::Other;
    };
    if let Some(error) = query_value(query, "error") {
        answer(
            stream,
            "200 OK",
            &page(
                "Accesso non riuscito",
                "Spotify non ha dato il permesso. Torna su LumiFi e riprova.",
            ),
        );
        return Visit::Refused(error);
    }
    match (query_value(query, "code"), query_value(query, "state")) {
        (Some(code), Some(s)) if s == state => {
            answer(
                stream,
                "200 OK",
                &page(
                    "Fatto!",
                    "Spotify è collegato. Puoi chiudere questa pagina e tornare su LumiFi.",
                ),
            );
            Visit::Code(code)
        }
        _ => {
            answer(
                stream,
                "400 Bad Request",
                &page(
                    "Pagina scaduta",
                    "Torna su LumiFi e premi di nuovo Accedi con Spotify.",
                ),
            );
            Visit::Other
        }
    }
}

/// Opens the browser on Spotify's sign-in page and waits for it to come back with a code;
/// then trades the code for a token.
pub fn sign_in(scopes: &[&str]) -> anyhow::Result<Token> {
    let attempt = ATTEMPT.fetch_add(1, Ordering::Relaxed) + 1;
    let verifier = random_text(64);
    let state = random_text(16);
    // An earlier attempt may still be letting go of the port.
    let mut bound = TcpListener::bind(("127.0.0.1", PORT));
    for _ in 0..10 {
        if bound.is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(200));
        bound = TcpListener::bind(("127.0.0.1", PORT));
    }
    let listener = bound.map_err(|e| {
        anyhow!(
            "la porta {PORT} è occupata da un altro programma (forse un altro LumiFi aperto): {e}"
        )
    })?;
    listener.set_nonblocking(true)?;
    let url = format!(
        "{AUTHORIZE}?response_type=code&client_id={CLIENT_ID}&redirect_uri={}&scope={}&state={state}&code_challenge={}&code_challenge_method=S256",
        encode(&redirect()),
        encode(&scopes.join(" ")),
        challenge(&verifier),
    );
    log::info!("spotify: opening the browser for the sign-in");
    if let Err(error) = open_browser(&url) {
        log::warn!("spotify: cannot open the browser: {error}");
    }
    let started = Instant::now();
    let code = loop {
        if ATTEMPT.load(Ordering::Relaxed) != attempt {
            bail!("accesso annullato");
        }
        if started.elapsed() > WAIT {
            bail!("il browser non è tornato su LumiFi entro 10 minuti: riprova");
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                match serve(&mut stream, &state) {
                    Visit::Code(code) => break code,
                    Visit::Refused(error) => bail!("Spotify ha rifiutato l'accesso ({error})"),
                    Visit::Other => log::info!("spotify: a browser visit without the code"),
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(150));
            }
            Err(error) => log::warn!("spotify: sign-in server: {error}"),
        }
    };
    log::info!("spotify: code received, asking for the token");
    request_token(&[
        ("grant_type", "authorization_code"),
        ("code", &code),
        ("redirect_uri", &redirect()),
        ("client_id", CLIENT_ID),
        ("code_verifier", &verifier),
    ])
}

/// A new token from the long-lived refresh token.
pub fn refresh(refresh_token: &str) -> anyhow::Result<Token> {
    let mut token = request_token(&[
        ("grant_type", "refresh_token"),
        ("refresh_token", refresh_token),
        ("client_id", CLIENT_ID),
    ])?;
    if token.refresh.is_empty() {
        token.refresh = refresh_token.to_owned();
    }
    Ok(token)
}

fn request_token(form: &[(&str, &str)]) -> anyhow::Result<Token> {
    let agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .http_status_as_error(false)
        .build()
        .new_agent();
    let body = form
        .iter()
        .map(|(k, v)| format!("{k}={}", encode(v)))
        .collect::<Vec<_>>()
        .join("&");
    let mut response = agent
        .post(TOKEN)
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(body)
        .map_err(|e| anyhow!("non riesco a raggiungere Spotify ({e})"))?;
    let status = response.status().as_u16();
    let text = response.body_mut().read_to_string().unwrap_or_default();
    if !(200..300).contains(&status) {
        log::warn!("spotify: token answer {status}: {text}");
        bail!("Spotify ha risposto {status} alla richiesta di accesso");
    }
    let answer: TokenAnswer = serde_json::from_str(&text)?;
    Ok(Token {
        access: answer.access_token,
        refresh: answer.refresh_token.unwrap_or_default(),
        expires_in: answer.expires_in.unwrap_or(3600),
    })
}

fn open_browser(url: &str) -> std::io::Result<()> {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        // rundll32 opens the default browser without a console window and without cmd's
        // trouble with "&" in the address.
        std::process::Command::new("rundll32")
            .args(["url.dll,FileProtocolHandler", url])
            .creation_flags(0x0800_0000)
            .spawn()
            .map(|_| ())
    }
    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map(|_| ())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pkce_challenge_matches_the_rfc_example() {
        // RFC 7636, appendix B.
        assert_eq!(
            challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn reads_the_query() {
        assert_eq!(
            query_value("code=a%2Fb&state=x", "code").as_deref(),
            Some("a/b")
        );
        assert_eq!(query_value("code=a&state=x", "state").as_deref(), Some("x"));
        assert_eq!(query_value("error=access_denied", "code"), None);
    }

    #[test]
    fn waits_through_spare_connections_and_takes_the_code() {
        let state = "s1";
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = std::thread::spawn(move || {
            // A spare connection that says nothing, then the icon, then the real one.
            let silent = TcpStream::connect(address).unwrap();
            let mut icon = TcpStream::connect(address).unwrap();
            icon.write_all(b"GET /favicon.ico HTTP/1.1\r\n\r\n")
                .unwrap();
            let mut real = TcpStream::connect(address).unwrap();
            real.write_all(b"GET /login?code=abc&state=s1 HTTP/1.1\r\n\r\n")
                .unwrap();
            drop(silent);
        });
        let mut found = None;
        for _ in 0..3 {
            let (mut stream, _) = listener.accept().unwrap();
            if let Visit::Code(code) = serve(&mut stream, state) {
                found = Some(code);
                break;
            }
        }
        client.join().unwrap();
        assert_eq!(found.as_deref(), Some("abc"));
    }
}
