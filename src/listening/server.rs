//! Where the Sonora Sessions server is: the official one, or one the listener runs, whose address
//! is read leniently.

use anyhow::{Context as _, Result};
use reqwest::Url;

/// The official server.
pub const OFFICIAL: &str = "wss://sessions.sonorahq.org/ws";
/// Points the app at another server whatever the settings say, as one run locally while working
/// on it.
pub const VARIABLE: &str = "SONORA_SESSION_SERVER";

/// The WebSocket address `typed` stands for. A bare host or an http address is taken to mean the
/// server's WebSocket on the same host, and an address without a path gets the server's `/ws`.
pub fn socket(typed: &str) -> Option<Url> {
    let mut url = Url::parse(&written(typed.trim())?).ok()?;
    url.host_str()?;
    if url.path().is_empty() || url.path() == "/" {
        url.set_path("/ws");
    }
    Some(url)
}

/// The server sessions go through: the one `SONORA_SESSION_SERVER` names,
/// else the listener's own where its address reads, else the official one.
pub fn address(configured: &str) -> String {
    if let Ok(forced) = std::env::var(VARIABLE) {
        return forced;
    }
    socket(configured).map_or_else(|| OFFICIAL.to_owned(), |url| url.to_string())
}

/// `typed` with a WebSocket scheme: its own, the one its HTTP scheme
/// stands for, or the secure one where it has none.
fn written(typed: &str) -> Option<String> {
    match typed.split_once("://") {
        _ if typed.is_empty() => None,
        Some(("ws" | "wss", _)) => Some(typed.to_owned()),
        Some(("http", rest)) => Some(format!("ws://{rest}")),
        Some(("https", rest)) => Some(format!("wss://{rest}")),
        Some(_) => None,
        None => Some(format!("wss://{typed}")),
    }
}

/// The HTTP address a WebSocket one is opened at.
pub fn over_http(mut socket: Url) -> Result<Url> {
    let scheme = match socket.scheme() {
        "ws" => "http",
        _ => "https",
    };
    let set = socket.set_scheme(scheme).ok();
    set.context("cannot make an HTTP address")?;
    Ok(socket)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_as_it_is_typed() {
        let read = |typed| socket(typed).map(|url| url.to_string());
        for (typed, url) in [
            ("my.server", "wss://my.server/ws"),
            (" ws://10.0.0.2:8080 ", "ws://10.0.0.2:8080/ws"),
            ("http://10.0.0.2:8080/", "ws://10.0.0.2:8080/ws"),
            ("https://my.server/jam", "wss://my.server/jam"),
        ] {
            assert_eq!(read(typed).as_deref(), Some(url), "{typed}");
        }
        for typed in ["", "  ", "ftp://my.server", "wss://"] {
            assert_eq!(read(typed), None, "{typed}");
        }
    }
}
