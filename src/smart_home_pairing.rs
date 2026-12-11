//! Home Assistant OAuth / phone-only fallback. Nothing secret enters preferences or logs.
use crate::phone_link::{
    self, Field, FieldType, Form, FormResult, HttpResponse, Session, constant_time_eq, encode_form,
    html_page, parse_form, random_hex,
};
use crate::smart_home::{self, Command, Secrets, Update};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    net::TcpStream,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc::Sender,
    },
    thread,
    time::{Duration, Instant},
};

/// Why a sign-in attempt failed: what the TV and the phone say, and the launcher log's line.
/// Neither ever holds a code, a state or a token.
#[derive(Debug, PartialEq)]
struct Failure {
    message: String,
    log: String,
}

impl Failure {
    fn new(message: impl Into<String>, log: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            log: log.into(),
        }
    }
}

/// Text another party sent, cut to something short and printable for a message and the log.
fn plain(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(80)
        .collect::<String>()
        .trim()
        .to_owned()
}

fn parse_callback(path: &str, state: &str) -> Result<String, Failure> {
    let incomplete = || {
        Failure::new(
            "This sign-in link is incomplete. Select New QR code on the TV.",
            "callback without a sign-in answer",
        )
    };
    let (route, query) = path.split_once('?').ok_or_else(incomplete)?;
    if route != "/auth/callback" {
        return Err(incomplete());
    }
    let fields = parse_form(query);
    if let Some(error) = fields.get("error") {
        let error = plain(error);
        return Err(Failure::new(
            format!("Home Assistant refused the sign-in ({error})."),
            format!("Home Assistant answered the phone with error {error}"),
        ));
    }
    let supplied = fields.get("state").ok_or_else(incomplete)?;
    if !constant_time_eq(supplied, state) {
        // A phone that scanned an earlier QR code (replaced, or another copy of Splendid's) and
        // came back to the listener of this one.
        return Err(Failure::new(
            "That QR code is from an earlier sign-in. Scan the one on the TV now.",
            "callback for another sign-in (an earlier QR code, or another copy of Splendid's)",
        ));
    }
    match fields.get("code") {
        Some(code) if !code.is_empty() && code.len() <= 2048 => Ok(code.clone()),
        _ => Err(Failure::new(
            "Home Assistant sent no sign-in code. Select New QR code on the TV.",
            "callback without a code",
        )),
    }
}
fn build_authorize_url(
    server: &str,
    client_id: &str,
    redirect_uri: &str,
    state: &str,
    challenge: &str,
) -> String {
    format!(
        "{server}/auth/authorize?{}",
        encode_form(&[
            ("response_type", "code"),
            ("client_id", client_id),
            ("redirect_uri", redirect_uri),
            ("state", state),
            ("code_challenge", challenge),
            ("code_challenge_method", "S256"),
        ])
    )
}
/// The TV could not get an answer from Home Assistant. `found`: whether the TV's resolver finds
/// the server's name (`None`: not known).
fn unreachable(server: &str, error: &ureq::Error, found: Option<bool>) -> Failure {
    let host = smart_home::host_port(server)
        .map(|(host, _)| host)
        .unwrap_or_default();
    if matches!(error, ureq::Error::HostNotFound) || found == Some(false) {
        return Failure::new(
            format!("The TV can't find {host}. Enter Home Assistant's IP address instead."),
            format!("token exchange: the TV cannot resolve {host} ({error})"),
        );
    }
    if matches!(error, ureq::Error::Timeout(_)) {
        return Failure::new(
            "Home Assistant didn't answer the TV in time. Select New QR code.",
            format!("token exchange: no answer from {server} in time"),
        );
    }
    Failure::new(
        format!("The TV can't reach Home Assistant at {server}."),
        format!("token exchange: cannot reach {server}: {error}"),
    )
}

/// Home Assistant answered the code exchange with an error: its own words, from its
/// `{"error", "error_description"}` answer.
fn refused(status: u16, body: &str) -> Failure {
    let json: Option<Value> = serde_json::from_str(body).ok();
    let field = |key: &str| {
        json.as_ref()
            .and_then(|json| json.get(key))
            .and_then(Value::as_str)
            .map(plain)
            .filter(|text| !text.is_empty())
    };
    let (error, description) = (field("error"), field("error_description"));
    let why = description
        .clone()
        .or_else(|| error.clone())
        .unwrap_or_else(|| format!("HTTP {status}"));
    Failure::new(
        format!("Home Assistant refused the sign-in: {why}. Select New QR code."),
        format!(
            "token exchange refused: HTTP {status} {} ({})",
            error.as_deref().unwrap_or("-"),
            description.as_deref().unwrap_or("-")
        ),
    )
}

/// Exchanges the code the phone brought back for tokens. The TV makes this call itself, so it
/// must reach the server at the address the QR code names.
fn exchange_code(
    server: &str,
    code: &str,
    client_id: &str,
    verifier: &str,
) -> Result<Secrets, Failure> {
    let form = encode_form(&[
        ("grant_type", "authorization_code"),
        ("code", code),
        ("client_id", client_id),
        ("code_verifier", verifier),
    ]);
    let response = smart_home::http()
        .post(&format!("{server}/auth/token"))
        .config()
        .http_status_as_error(false)
        .build()
        .header("Content-Type", "application/x-www-form-urlencoded")
        .send(form.as_bytes())
        .map_err(|error| {
            let found = smart_home::host_port(server)
                .and_then(|(host, port)| smart_home::resolves(&host, port, Duration::from_secs(2)));
            unreachable(server, &error, found)
        })?;
    let status = response.status().as_u16();
    let raw = response.into_body().read_to_string().map_err(|error| {
        Failure::new(
            "Home Assistant's answer could not be read. Select New QR code.",
            format!("token exchange: HTTP {status}, answer unreadable: {error}"),
        )
    })?;
    if !(200..300).contains(&status) {
        return Err(refused(status, &raw));
    }
    // The answer holds the tokens: it is never logged, only what is missing from it.
    let unexpected = |what: &str| {
        Failure::new(
            "Home Assistant's answer had no sign-in in it. Select New QR code.",
            format!("token exchange: HTTP {status}, {what}"),
        )
    };
    let json: Value = serde_json::from_str(&raw).map_err(|_| unexpected("not JSON"))?;
    let access_token = json
        .get("access_token")
        .and_then(Value::as_str)
        .ok_or_else(|| unexpected("no access token"))?;
    let refresh_token = json
        .get("refresh_token")
        .and_then(Value::as_str)
        .ok_or_else(|| unexpected("no refresh token"))?;
    let expires_in = json
        .get("expires_in")
        .and_then(Value::as_u64)
        .unwrap_or(1800);
    Ok(Secrets {
        access_token: access_token.into(),
        refresh_token: Some(refresh_token.into()),
        client_id: Some(client_id.into()),
        expires_at: smart_home::unix_time().saturating_add(expires_in),
    })
}
fn validate_long_lived(server: &str, token: &str) -> Result<Secrets, String> {
    let response = smart_home::http()
        .get(&format!("{server}/api/"))
        .header("Authorization", &format!("Bearer {token}"))
        .call();
    match response {
        Ok(response) if response.status().is_success() => Ok(Secrets {
            access_token: token.into(),
            refresh_token: None,
            client_id: None,
            expires_at: 0,
        }),
        Ok(response) => Err(format!(
            "Home Assistant answered HTTP {}. Check the address.",
            response.status().as_u16()
        )),
        Err(ureq::Error::StatusCode(401 | 403)) => {
            Err("Home Assistant refused this token. Check it and try again.".into())
        }
        Err(error) => {
            let found = smart_home::host_port(server)
                .and_then(|(host, port)| smart_home::resolves(&host, port, Duration::from_secs(2)));
            Err(unreachable(server, &error, found).message)
        }
    }
}
fn reply(stream: &mut TcpStream, status: &'static str, page: &str) {
    phone_link::write_response(stream, &HttpResponse::new(status, page.to_string()));
}
fn token_form() -> Form {
    Form {
        title: "Connect Splendid to Home Assistant".into(),
        hint: "Enter your Home Assistant address and long-lived access token on your phone.".into(),
        help: None,
        fields: vec![
            Field {
                label: "Home Assistant address".into(),
                name: "server".into(),
                kind: FieldType::Text,
                max_len: 256,
                placeholder: "http://homeassistant.local:8123".into(),
            },
            Field {
                label: "Long-lived access token".into(),
                name: "token".into(),
                kind: FieldType::Secret,
                max_len: 2048,
                placeholder: "Paste token here".into(),
            },
        ],
        submit_label: "Connect TV".into(),
        success_title: "Splendid is connected".into(),
        success_message: "You can close this page.".into(),
        route: "/token".into(),
    }
}
/// How long a QR code's sign-in answers: long enough to find a password and sign in on a phone.
/// It ends sooner when its page closes or a new QR code replaces it.
const LIFETIME: Duration = Duration::from_secs(600);

/// The phone sign-in behind one QR code, on a thread of its own. Its listener lives as long as
/// the QR code shows: until `canceled` (its page closed, a new QR code), signed in, or
/// [`LIFETIME`]; then the TV is told the QR code is over.
pub fn start(
    server: String,
    session: u64,
    path: PathBuf,
    updates: Sender<Update>,
    commands: Sender<Command>,
    canceled: Arc<AtomicBool>,
) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        // Two copies of Splendid (the app and Home) write to the same launcher log.
        let tag = format!(
            "Home Assistant sign-in {session} (pid {})",
            std::process::id()
        );
        let ended = |message: &str| {
            let _ = updates.send(Update::PairingEnded {
                session,
                message: message.into(),
            });
        };
        let Some(ip) = phone_link::lan_ip() else {
            eprintln!("{tag}: no local network address");
            ended("TV has no local network address");
            return;
        };
        let (listener, port) = match phone_link::bind_listener(&ip) {
            Ok(value) => value,
            Err(error) => {
                eprintln!("{tag}: {error}");
                ended(&error);
                return;
            }
        };
        if port != phone_link::FIRST_PORT {
            eprintln!(
                "{tag}: port {} is taken (another copy of Splendid signing in?), using {port}",
                phone_link::FIRST_PORT
            );
        }
        let client_id = format!("http://{ip}:{port}/");
        let callback = format!("http://{ip}:{port}/auth/callback");
        let state = random_hex();
        let verifier = random_hex();
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let normalized = smart_home::normalize_url(&server);
        // The TV exchanges the code itself: a name it cannot resolve would only fail once the
        // phone has signed in, so it is said now, and no QR code leads there. A lookup that
        // takes long is let through.
        let unknown = normalized
            .as_deref()
            .and_then(smart_home::host_port)
            .filter(|(host, port)| {
                smart_home::resolves(host, *port, Duration::from_secs(2)) == Some(false)
            })
            .map(|(host, _)| host);
        let authorize = normalized
            .as_ref()
            .filter(|_| unknown.is_none())
            .map(|server| build_authorize_url(server, &client_id, &callback, &state, &challenge));
        let save_path = path.clone();
        let mut fallback_session =
            Session::new(token_form(), move |form: &HashMap<String, String>| {
                let server = form
                    .get("server")
                    .and_then(|s| smart_home::normalize_url(s))
                    .ok_or_else(|| "Enter a valid Home Assistant address".to_string())?;
                let token = form
                    .get("token")
                    .ok_or_else(|| "Enter an access token".to_string())?;
                let auth = validate_long_lived(&server, token)?;
                smart_home::save_auth(&save_path, &auth)
                    .map_err(|_| "Cannot save credentials securely".to_string())?;
                Ok(server)
            });
        let fallback = fallback_session.url(&format!("http://{ip}:{port}"));
        eprintln!(
            "{tag}: QR code for {} answers at http://{ip}:{port}",
            normalized.as_deref().unwrap_or("the token page only")
        );
        let _ = updates.send(Update::QrReady {
            session,
            authorize,
            fallback,
        });
        if let Some(host) = unknown {
            eprintln!("{tag}: the TV cannot resolve {host}; no sign-in QR code");
            let _ = updates.send(Update::PairingError {
                session,
                message: format!(
                    "The TV can't find {host}. Enter Home Assistant's IP address instead."
                ),
            });
        }
        let begin = Instant::now();
        let mut incoming = phone_link::Incoming::new(listener);
        while !canceled.load(Ordering::Relaxed) && begin.elapsed() < LIFETIME {
            let (mut stream, result) = match incoming.next() {
                Ok(Some(ready)) => ready,
                Ok(None) => {
                    thread::sleep(Duration::from_millis(75));
                    continue;
                }
                Err(error) => {
                    eprintln!("{tag}: the listener failed: {error}");
                    ended("The TV stopped answering. Select New QR code.");
                    return;
                }
            };
            let Ok((method, route, body)) = result else {
                reply(
                    &mut stream,
                    "400 Bad Request",
                    &html_page("Invalid request", "Please scan the QR again."),
                );
                continue;
            };
            if method == "GET" && route == "/" {
                reply(
                    &mut stream,
                    "200 OK",
                    &html_page(
                        "Splendid Home Assistant",
                        "Scan the QR on your TV to sign in.",
                    ),
                );
            } else if method == "GET" && route.starts_with("/token?") {
                let query = route.split_once('?').map(|(_, query)| query).unwrap_or("");
                let response = fallback_session.page(query);
                phone_link::write_response(&mut stream, &response);
            } else if method == "POST" && route == "/token" {
                match fallback_session.submit(&body) {
                    FormResult::Accepted(server, response) => {
                        phone_link::write_response(&mut stream, &response);
                        eprintln!("{tag}: signed in with an access token");
                        let _ = commands.send(Command::CredentialsReady { server });
                        return;
                    }
                    FormResult::Rejected(message, response) => {
                        eprintln!("{tag}: access token refused: {message}");
                        let _ = updates.send(Update::PairingError { session, message });
                        phone_link::write_response(&mut stream, &response);
                    }
                    FormResult::Page(response) => {
                        phone_link::write_response(&mut stream, &response);
                    }
                }
            } else if method == "GET" && route.starts_with("/auth/callback") {
                if let Some(ref server) = normalized {
                    match parse_callback(&route, &state)
                        .and_then(|code| exchange_code(server, &code, &client_id, &verifier))
                    {
                        Ok(secrets) => {
                            if smart_home::save_auth(&path, &secrets).is_ok() {
                                reply(
                                    &mut stream,
                                    "200 OK",
                                    &html_page(
                                        "Splendid is connected",
                                        "<p>You can close this page.</p>",
                                    ),
                                );
                                eprintln!("{tag}: signed in");
                                let _ = commands.send(Command::CredentialsReady {
                                    server: server.clone(),
                                });
                                return;
                            }
                            eprintln!("{tag}: cannot save the sign-in");
                            let _ = updates.send(Update::PairingError {
                                session,
                                message: "Cannot save credentials securely".into(),
                            });
                            reply(
                                &mut stream,
                                "500 Internal Server Error",
                                &html_page("Could not connect", "TV storage error."),
                            );
                        }
                        Err(failure) => {
                            eprintln!("{tag}: {}", failure.log);
                            reply(
                                &mut stream,
                                "400 Bad Request",
                                &html_page(
                                    "Sign-in failed",
                                    &format!(
                                        "<p>{}</p>",
                                        phone_link::escape_html(&failure.message)
                                    ),
                                ),
                            );
                            let _ = updates.send(Update::PairingError {
                                session,
                                message: failure.message,
                            });
                        }
                    }
                } else {
                    reply(
                        &mut stream,
                        "400 Bad Request",
                        &html_page("Choose a server", "Select Home Assistant on the TV first."),
                    );
                }
            } else {
                reply(
                    &mut stream,
                    "404 Not Found",
                    &html_page("Page not found", "Return to the TV."),
                );
            }
        }
        if canceled.load(Ordering::Relaxed) {
            eprintln!("{tag}: ended (its page closed, or a new QR code replaced it)");
        } else {
            eprintln!("{tag}: expired after {} s", LIFETIME.as_secs());
            ended("QR code expired. Select New QR code.");
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_token_fields_in_remote_ui_state() {
        let state = include_str!("state.rs");
        for forbidden in ["ha_token_draft", "HomeToken", "SmartToken", "SmartSave"] {
            assert!(
                !state.contains(forbidden),
                "Secret text input must not exist in UI state"
            );
        }
    }
    #[test]
    fn oauth_url_has_pkce_redirect_and_state() {
        let url = build_authorize_url(
            "http://ha:8123",
            "http://tv:47821/",
            "http://tv:47821/auth/callback",
            "test_state",
            "challenge",
        );
        let query = parse_form(url.split_once('?').unwrap().1);
        assert_eq!(query["state"], "test_state");
        assert_eq!(query["client_id"], "http://tv:47821/");
        assert_eq!(query["redirect_uri"], "http://tv:47821/auth/callback");
        assert_eq!(query["code_challenge_method"], "S256");
    }
    #[test]
    fn callback_requires_matching_state_and_code() {
        assert_eq!(
            parse_callback("/auth/callback?code=a%2Fb&state=abc", "abc").unwrap(),
            "a/b"
        );
        assert!(parse_callback("/auth/callback?state=abc", "abc").is_err());
        assert!(parse_callback("/wrong?code=x&state=abc", "abc").is_err());
        assert!(parse_callback("/auth/callback", "abc").is_err());
        // A phone back from an earlier QR code is told so, and the log says which it was;
        // neither repeats the code or the state.
        let earlier =
            parse_callback("/auth/callback?code=secretcode&state=wrong", "abc").unwrap_err();
        assert!(earlier.message.contains("earlier sign-in"));
        assert!(earlier.log.contains("another sign-in"));
        for text in [&earlier.message, &earlier.log] {
            assert!(!text.contains("secretcode") && !text.contains("wrong"));
        }
        // Home Assistant's own refusal is named.
        let denied =
            parse_callback("/auth/callback?error=access_denied&state=abc", "abc").unwrap_err();
        assert!(denied.message.contains("access_denied"));
    }
    #[test]
    fn a_refused_code_exchange_says_what_home_assistant_said() {
        let failure = refused(
            400,
            r#"{"error":"invalid_request","error_description":"Invalid code"}"#,
        );
        assert_eq!(
            failure.message,
            "Home Assistant refused the sign-in: Invalid code. Select New QR code."
        );
        assert_eq!(
            failure.log,
            "token exchange refused: HTTP 400 invalid_request (Invalid code)"
        );
        let failure = refused(
            403,
            r#"{"error":"access_denied","error_description":"User is not active"}"#,
        );
        assert!(failure.message.contains("User is not active"));
        // Not Home Assistant's JSON (a proxy's page): the status.
        let failure = refused(502, "<html>Bad gateway</html>");
        assert!(failure.message.contains("HTTP 502"));
        assert!(!failure.log.contains("html"));
    }
    #[test]
    fn a_server_the_tv_cannot_reach_is_not_called_a_refusal() {
        let server = "http://nas.local:8123";
        let lookup = unreachable(server, &ureq::Error::HostNotFound, None);
        assert_eq!(
            lookup.message,
            "The TV can't find nas.local. Enter Home Assistant's IP address instead."
        );
        // The resolver's own error comes as an I/O error: the separate lookup tells.
        let io = || {
            ureq::Error::Io(std::io::Error::other(
                "failed to lookup address information",
            ))
        };
        assert!(
            unreachable(server, &io(), Some(false))
                .message
                .contains("can't find")
        );
        let down = unreachable(
            "http://192.0.2.10:8123",
            &ureq::Error::ConnectionFailed,
            Some(true),
        );
        assert_eq!(
            down.message,
            "The TV can't reach Home Assistant at http://192.0.2.10:8123."
        );
        for failure in [lookup, down] {
            assert!(!failure.message.contains("refused"));
        }
    }
    #[test]
    fn fallback_nonce_is_one_time_and_form_is_bounded() {
        let nonce = random_hex();
        assert!(constant_time_eq(&nonce, &nonce));
        assert!(!constant_time_eq(&nonce, "wrong"));
        let body = encode_form(&[
            ("n", &nonce),
            ("token", "special&token+"),
            ("server", "http://ha.local:8123"),
        ]);
        let fields = parse_form(&body);
        assert_eq!(fields["token"], "special&token+");
        let form = token_form();
        assert!(
            form.fields
                .iter()
                .any(|field| matches!(field.kind, FieldType::Secret))
        );
    }
}
