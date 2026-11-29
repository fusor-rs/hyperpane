use serde::{Deserialize, Serialize};
use std::fmt;

const HTTPS: &str = "https://";
const WILDCARD: &str = "*";
const LOCAL_DOMAIN: &str = ".local";
/// WebKit leaves the default port out of a URL, so a pattern naming it would
/// match nothing.
const DEFAULT_PORT: u16 = 443;

/// An origin an app declares in `ios.remote-origins`, whose pages the web
/// view shows as the app's own: `https://` and a lowercase host, optionally
/// followed by `:port` other than 443. A leading `*` label matches exactly
/// one label, so `https://*.local` matches `https://kitchen.local` but neither
/// `https://a.kitchen.local` nor `https://kitchen.local:8443`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct RemoteOrigin(String);

impl RemoteOrigin {
    fn matches(&self, origin: &str) -> bool {
        match self.0.split_once(WILDCARD) {
            Some((scheme, rest)) => origin
                .strip_prefix(scheme)
                .and_then(|origin| origin.strip_suffix(rest))
                .is_some_and(is_label),
            None => origin == self.0,
        }
    }

    /// The domain a proxy for it matches: its host, or for a wildcard the
    /// domain under it.
    pub fn domain(&self) -> &str {
        let authority = &self.0[HTTPS.len()..];
        let host = authority
            .split_once(':')
            .map_or(authority, |(host, _)| host);
        // A host without a wildcard is its own domain.
        host.strip_prefix(WILDCARD)
            .and_then(|domain| domain.strip_prefix('.'))
            .unwrap_or(host)
    }

    /// Whether its host is a multicast DNS name, which iOS reaches on the
    /// local network.
    pub fn is_local(&self) -> bool {
        let authority = &self.0[HTTPS.len()..];
        let host = authority
            .split_once(':')
            .map_or(authority, |(host, _)| host);
        host.ends_with(LOCAL_DOMAIN)
    }
}

impl TryFrom<String> for RemoteOrigin {
    type Error = String;

    fn try_from(pattern: String) -> Result<Self, Self::Error> {
        let invalid = || {
            format!(
                "{pattern:?} is not a remote origin written https://<host> or \
                    https://<host>:<port> with a port other than 443, and a lowercase host \
                    whose first label may be *"
            )
        };
        let authority = pattern.strip_prefix(HTTPS).ok_or_else(invalid)?;
        let (host, port) = match authority.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (authority, None),
        };
        let port_valid = port.is_none_or(|port| {
            port.parse::<u16>()
                .is_ok_and(|port| port > 0 && port != DEFAULT_PORT)
        });
        let mut labels = host.split('.');
        let first_valid = labels
            .next()
            .is_some_and(|first| first == WILDCARD || is_label(first));
        let mut rest = labels.peekable();
        let wildcard_has_domain = !host.starts_with(WILDCARD) || rest.peek().is_some();
        if !(port_valid && first_valid && wildcard_has_domain && rest.all(is_label)) {
            return Err(invalid());
        }
        Ok(Self(pattern))
    }
}

impl fmt::Display for RemoteOrigin {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl From<RemoteOrigin> for String {
    fn from(origin: RemoteOrigin) -> Self {
        origin.0
    }
}

fn is_label(label: &str) -> bool {
    !label.is_empty()
        && label
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The origins whose pages are the app's: the one the host serves and the
/// remote origins the app declares. Their pages stay in the web view and may
/// call the bridge.
#[derive(Clone)]
pub struct AppOrigins {
    served: String,
    remote: Vec<RemoteOrigin>,
}

impl AppOrigins {
    pub(crate) fn new(served: String, remote: Vec<RemoteOrigin>) -> Self {
        Self { served, remote }
    }

    pub(crate) fn served(&self) -> &str {
        &self.served
    }

    /// Whether `origin`, such as `https://kitchen.local`, is one of them.
    pub fn contains(&self, origin: &str) -> bool {
        origin == self.served || self.remote.iter().any(|remote| remote.matches(origin))
    }

    /// Web links to other origins open in the system browser; everything
    /// else, including `about:` and `blob:` frames, stays in the web view.
    pub fn leaves_app(&self, url: &str) -> bool {
        let web = url.starts_with("http://") || url.starts_with(HTTPS);
        web && !self.contains(url_origin(url))
    }
}

pub(crate) fn url_origin(url: &str) -> &str {
    let authority = url.find("://").map_or(0, |index| index + "://".len());
    url[authority..]
        .find(['/', '?', '#'])
        .map_or(url, |end| &url[..authority + end])
}

#[cfg(test)]
mod tests {
    use super::{AppOrigins, RemoteOrigin, url_origin};

    const SCHEME_ORIGIN: &str = "hyperpane://localhost";

    #[test]
    fn only_web_links_to_other_origins_leave_the_app() {
        let loopback = "http://127.0.0.1:5000";
        let development = url_origin("http://127.0.0.1:4173/docs/?page=1");
        assert_eq!(development, "http://127.0.0.1:4173");
        for (url, served, leaves) in [
            ("hyperpane://localhost/details?tab=1", SCHEME_ORIGIN, false),
            ("about:blank", SCHEME_ORIGIN, false),
            ("blob:hyperpane://localhost/1d2e", SCHEME_ORIGIN, false),
            ("https://fusor.build/docs/", SCHEME_ORIGIN, true),
            ("https://kitchen.local/", SCHEME_ORIGIN, true),
            ("http://127.0.0.1:5000", loopback, false),
            ("http://127.0.0.1:5000/#top", loopback, false),
            ("http://127.0.0.1:50001/", loopback, true),
            ("http://127.0.0.1:4173/docs/routing", development, false),
            ("http://127.0.0.1:4174/", development, true),
        ] {
            let origins = AppOrigins::new(served.to_owned(), Vec::new());
            assert_eq!(origins.leaves_app(url), leaves, "{url} from {served}");
        }
    }

    #[test]
    fn links_to_declared_remote_origins_stay_in_the_app() {
        let remote = ["https://*.local", "https://hub.example.com:8443"]
            .map(|pattern| RemoteOrigin::try_from(pattern.to_owned()).unwrap());
        let origins = AppOrigins::new(SCHEME_ORIGIN.to_owned(), remote.to_vec());
        for (url, leaves) in [
            ("https://kitchen.local/", false),
            ("https://kitchen-2.local?next=1", false),
            ("https://hub.example.com:8443/sign-in", false),
            ("hyperpane://localhost/", false),
            ("http://kitchen.local/", true),
            ("https://kitchen.local:8443/", true),
            ("https://a.kitchen.local/", true),
            ("https://.local/", true),
            ("https://kitchen.local.example/", true),
            ("https://evil.example@kitchen.local/", true),
            ("https://hub.example.com/", true),
        ] {
            assert_eq!(origins.leaves_app(url), leaves, "{url}");
        }
    }

    #[test]
    fn remote_origins_are_https_hosts_with_an_optional_port() {
        for (pattern, local) in [
            ("https://*.local", Some(true)),
            ("https://kitchen.local:8443", Some(true)),
            ("https://hub.example.com", Some(false)),
            ("https://*.example.com:8443", Some(false)),
            ("https://*.example.com:443", None),
            ("http://*.local", None),
            ("https://*", None),
            ("https://*.local/", None),
            ("https://a.*.local", None),
            ("https://*kitchen.local", None),
            ("https://Kitchen.local", None),
            ("https://kitchen.local:0", None),
            ("https://kitchen.local:http", None),
            ("https://kitchen..local", None),
            ("https://", None),
        ] {
            let origin = RemoteOrigin::try_from(pattern.to_owned());
            assert_eq!(
                origin.map(|origin| origin.is_local()).ok(),
                local,
                "{pattern}"
            );
        }
    }
}
