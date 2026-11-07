use crate::{
    Error,
    config::{RunConfig, Source},
    loopback,
    publication::{Origin, Publication},
};

/// The custom URL scheme that serves a publication to the web view.
pub const SCHEME: &str = "hyperpane";
const SCHEME_ORIGIN: &str = "hyperpane://localhost";

/// Where the web view loads pages from.
enum Served {
    Scheme(Publication),
    Loopback { origin: String, generation: String },
    Url(String),
}

impl Served {
    fn open(source: &Source) -> Result<Self, Error> {
        let root = match source {
            Source::Url(url) => return Ok(Self::Url(url.clone())),
            Source::Publication(root) => root,
        };
        let publication = Publication::open(root)?;
        match publication.origin() {
            Origin::CustomScheme => Ok(Self::Scheme(publication)),
            Origin::Loopback => {
                let generation = publication.generation().to_owned();
                let address = loopback::start(publication)?;
                Ok(Self::Loopback {
                    origin: format!("http://{address}"),
                    generation,
                })
            }
        }
    }

    fn origin(&self) -> &str {
        match self {
            Self::Scheme(_) => SCHEME_ORIGIN,
            Self::Loopback { origin, .. } => origin,
            Self::Url(url) => url_origin(url),
        }
    }
}

/// What the host shows, opened before the platform's application starts.
pub struct Host {
    served: Served,
    pub config: RunConfig,
}

impl Host {
    pub fn new(config: RunConfig) -> Result<Self, Error> {
        Ok(Self {
            served: Served::open(&config.source)?,
            config,
        })
    }

    pub fn origin(&self) -> &str {
        self.served.origin()
    }

    pub fn start_url(&self) -> String {
        match &self.served {
            Served::Url(url) => url.clone(),
            Served::Scheme(_) | Served::Loopback { .. } => format!("{}/", self.origin()),
        }
    }

    /// The publication's generation, which `ready` events report.
    pub fn generation(&self) -> Option<&str> {
        match &self.served {
            Served::Scheme(publication) => Some(publication.generation()),
            Served::Loopback { generation, .. } => Some(generation),
            Served::Url(_) => None,
        }
    }

    /// The publication that [`SCHEME`] serves, when the pages come from it.
    pub fn into_scheme(self) -> Option<Publication> {
        match self.served {
            Served::Scheme(publication) => Some(publication),
            Served::Loopback { .. } | Served::Url(_) => None,
        }
    }
}

/// Web links to other origins open in the system browser; everything else,
/// including `about:` and `blob:` frames, stays in the web view.
pub fn leaves_app(url: &str, origin: &str) -> bool {
    let same_origin = url
        .strip_prefix(origin)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']));
    let web = url.starts_with("http://") || url.starts_with("https://");
    web && !same_origin
}

pub(crate) fn url_origin(url: &str) -> &str {
    let authority = url.find("://").map_or(0, |index| index + "://".len());
    url[authority..]
        .find(['/', '?', '#'])
        .map_or(url, |end| &url[..authority + end])
}

#[cfg(test)]
mod tests {
    use super::{SCHEME_ORIGIN, leaves_app, url_origin};

    #[test]
    fn only_web_links_to_other_origins_leave_the_app() {
        let loopback = "http://127.0.0.1:5000";
        let development = url_origin("http://127.0.0.1:4173/docs/?page=1");
        assert_eq!(development, "http://127.0.0.1:4173");
        for (url, origin, leaves) in [
            ("hyperpane://localhost/details?tab=1", SCHEME_ORIGIN, false),
            ("about:blank", SCHEME_ORIGIN, false),
            ("blob:hyperpane://localhost/1d2e", SCHEME_ORIGIN, false),
            ("https://fusor.build/docs/", SCHEME_ORIGIN, true),
            ("http://127.0.0.1:5000", loopback, false),
            ("http://127.0.0.1:5000/#top", loopback, false),
            ("http://127.0.0.1:50001/", loopback, true),
            ("http://127.0.0.1:4173/docs/routing", development, false),
            ("http://127.0.0.1:4174/", development, true),
        ] {
            assert_eq!(leaves_app(url, origin), leaves, "{url} from {origin}");
        }
    }
}
