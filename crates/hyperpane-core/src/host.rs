use crate::{
    Error,
    config::{RunConfig, Source},
    loopback,
    origin::{AppOrigins, url_origin},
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

    fn origin(&self) -> &str {
        self.served.origin()
    }

    /// The served origin and the remote origins the app declares.
    pub fn origins(&self) -> AppOrigins {
        AppOrigins::new(self.origin().to_owned(), self.config.remote_origins.clone())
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
