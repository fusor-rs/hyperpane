use crate::{
    Error, ErrorKind, HostEvent,
    config::{RunConfig, Source},
    emit, loopback,
    origin::{AppOrigins, url_origin},
    publication::{Origin, Publication},
};
use std::{
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};

/// The custom URL scheme that serves a publication to the web view.
pub const SCHEME: &str = "hyperpane";
const SCHEME_ORIGIN: &str = "hyperpane://localhost";
/// Shown in place of a development server that does not answer; it opens the
/// server once it does.
const UNREACHABLE_PAGE: &str = include_str!("unreachable.html");
const UNREACHABLE_URL: &str = "__URL__";
const HTTP_PORT: u16 = 80;
const HTTPS_PORT: u16 = 443;
/// Long enough for a server on the network; a closed port on this machine
/// refuses at once.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);

pub enum FirstPage {
    Url(String),
    Html(String),
}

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

    /// The app's first page, or, when the development server it loads does
    /// not answer, a page that says so, after reporting it.
    pub fn first_page(&self) -> FirstPage {
        match &self.served {
            Served::Url(url) if !answers(url) => {
                emit(&HostEvent::Error(Error::new(
                    ErrorKind::Host,
                    format!("the development server at {url} does not answer"),
                    "start it; the app opens it as soon as it answers",
                )));
                FirstPage::Html(unreachable_page(url))
            }
            Served::Url(url) => FirstPage::Url(url.clone()),
            Served::Scheme(_) | Served::Loopback { .. } => {
                FirstPage::Url(format!("{}/", self.origin()))
            }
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

/// Whether a server accepts connections at `url`'s host and port, or its
/// scheme's default port.
fn answers(url: &str) -> bool {
    let Some((scheme, authority)) = url_origin(url).split_once("://") else {
        return false;
    };
    let has_port = authority
        .rsplit_once(':')
        .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
    let address = if has_port {
        authority.to_owned()
    } else {
        let port = if scheme == "https" {
            HTTPS_PORT
        } else {
            HTTP_PORT
        };
        format!("{authority}:{port}")
    };
    // A name that does not resolve is a server that does not answer.
    address.to_socket_addrs().is_ok_and(|mut addresses| {
        addresses.any(|address| TcpStream::connect_timeout(&address, CONNECT_TIMEOUT).is_ok())
    })
}

fn unreachable_page(url: &str) -> String {
    let literal = serde_json::to_string(url).expect("a string serializes to JSON");
    UNREACHABLE_PAGE.replace(UNREACHABLE_URL, &literal)
}

#[cfg(test)]
mod tests {
    use super::{FirstPage, Host};
    use crate::{RunConfig, Source};
    use std::net::{Ipv4Addr, TcpListener};

    fn first_page(url: &str) -> FirstPage {
        let source = Source::Url(url.to_owned());
        let config = RunConfig::new(source, "Dev".into(), &[], Vec::new(), Vec::new()).unwrap();
        Host::new(config).unwrap().first_page()
    }

    fn served_url(listener: &TcpListener) -> String {
        format!("http://{}/", listener.local_addr().unwrap())
    }

    #[test]
    fn a_development_server_that_does_not_answer_gets_a_page_that_opens_it() {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let answering = served_url(&listener);
        let closed = served_url(&TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap());

        assert!(matches!(first_page(&answering), FirstPage::Url(url) if url == answering));
        let FirstPage::Html(page) = first_page(&closed) else {
            panic!("{closed} was served although nothing listens there");
        };
        assert!(
            page.contains(&format!("const url = \"{closed}\";")),
            "{page}"
        );
    }
}
