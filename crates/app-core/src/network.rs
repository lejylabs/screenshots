//! How uploads and update checks reach the internet.

use anyhow::{Context, Result, ensure};
use std::sync::RwLock;

/// Unset until the app has read its settings; commands without them connect directly.
static PROXY: RwLock<Option<NetworkProxy>> = RwLock::new(None);

/// Saved as text: empty follows the system, `direct` uses none, anything else is an address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NetworkProxy {
    System,
    Direct,
    Address(String),
}

impl NetworkProxy {
    pub fn parse(value: &str) -> Result<Self> {
        let value = value.trim();
        match value {
            "" => return Ok(Self::System),
            "direct" => return Ok(Self::Direct),
            _ => (),
        }
        ensure!(value.len() <= 256, "The proxy address is too long");
        let address = if value.contains("://") {
            value.to_owned()
        } else {
            format!("http://{value}")
        };
        let url = reqwest::Url::parse(&address).context("Enter a proxy like proxy.example:8080")?;
        ensure!(
            matches!(url.scheme(), "http" | "https") && url.host_str().is_some(),
            "Enter an HTTP proxy like proxy.example:8080"
        );
        // Settings are plain text and can be exported.
        ensure!(
            url.username().is_empty() && url.password().is_none(),
            "A proxy with a password is not supported"
        );
        ensure!(
            url.path() == "/" && url.query().is_none() && url.fragment().is_none(),
            "Enter only the name and port of the proxy"
        );
        Ok(Self::Address(url.to_string().trim_end_matches('/').into()))
    }

    pub fn as_setting(&self) -> &str {
        match self {
            Self::System => "",
            Self::Direct => "direct",
            Self::Address(address) => address,
        }
    }
}

/// Used by every connection that starts afterwards.
pub fn set_network_proxy(proxy: NetworkProxy) {
    *PROXY.write().unwrap_or_else(|error| error.into_inner()) = Some(proxy);
}

pub(crate) fn through_proxy(client: reqwest::ClientBuilder) -> Result<reqwest::ClientBuilder> {
    let chosen = PROXY.read().unwrap_or_else(|error| error.into_inner()).clone();
    apply(client, chosen.unwrap_or(NetworkProxy::Direct))
}

/// Updates always followed the system before there was a choice.
pub(crate) fn through_proxy_or_system(
    client: reqwest::ClientBuilder,
) -> Result<reqwest::ClientBuilder> {
    let chosen = PROXY.read().unwrap_or_else(|error| error.into_inner()).clone();
    apply(client, chosen.unwrap_or(NetworkProxy::System))
}

fn apply(client: reqwest::ClientBuilder, proxy: NetworkProxy) -> Result<reqwest::ClientBuilder> {
    Ok(match proxy {
        NetworkProxy::System => client,
        NetworkProxy::Direct => client.no_proxy(),
        NetworkProxy::Address(address) => {
            // A server on this computer is never behind the proxy.
            let own = reqwest::NoProxy::from_string("localhost,127.0.0.0/8,::1");
            client.proxy(
                reqwest::Proxy::all(address)
                    .context("The proxy address is invalid")?
                    .no_proxy(own),
            )
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_settings_are_checked_and_kept_without_passwords() {
        for (text, saved) in [
            ("", ""),
            (" direct ", "direct"),
            ("proxy.example:8080", "http://proxy.example:8080"),
            ("https://proxy.example:8443/", "https://proxy.example:8443"),
        ] {
            let proxy = NetworkProxy::parse(text).unwrap();
            assert_eq!(proxy.as_setting(), saved);
            assert_eq!(NetworkProxy::parse(saved).unwrap(), proxy);
            assert!(apply(reqwest::Client::builder(), proxy).unwrap().build().is_ok());
        }
        for text in ["ftp://a", "http://me:secret@a", "a/path", "a b", "http://"] {
            assert!(NetworkProxy::parse(text).is_err(), "{text}");
        }
    }
}
