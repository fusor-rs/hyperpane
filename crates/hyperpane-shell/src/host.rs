use crate::{
    Error, ErrorKind,
    bridge::{self, HostEvent},
    config::{RunConfig, Source},
    loopback,
    publication::{Origin, Publication},
};
use wry::{
    NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder, WebViewBuilderExtDarwin,
    raw_window_handle::HasWindowHandle,
};

const SCHEME: &str = "hyperpane";
const SCHEME_ORIGIN: &str = "hyperpane://localhost";
/// Removes the tap highlight and the long-press callout, which mark a page as
/// a website rather than an app.
const FEEL_SCRIPT: &str = include_str!("feel.js");
/// Turns links to a new window into navigations of this one, which the
/// navigation policy then keeps or sends to the system browser. wry 0.57
/// handles new-window requests on macOS only, so on iOS they do nothing.
const LINKS_SCRIPT: &str = include_str!("links.js");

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

    fn start_url(&self) -> String {
        match self {
            Self::Url(url) => url.clone(),
            Self::Scheme(_) | Self::Loopback { .. } => format!("{}/", self.origin()),
        }
    }

    fn generation(&self) -> Option<&str> {
        match self {
            Self::Scheme(publication) => Some(publication.generation()),
            Self::Loopback { generation, .. } => Some(generation),
            Self::Url(_) => None,
        }
    }
}

/// What the host shows, opened before the platform's application starts.
pub(crate) struct Host {
    served: Served,
    pub(crate) config: RunConfig,
}

impl Host {
    pub(crate) fn new(config: RunConfig) -> Result<Self, Error> {
        Ok(Self {
            served: Served::open(&config.source)?,
            config,
        })
    }

    /// Builds the web view into `window`. `on_terminate` runs after WebKit
    /// terminated the page's process.
    pub(crate) fn web_view(
        self,
        window: &impl HasWindowHandle,
        on_terminate: impl Fn() + 'static,
    ) -> Result<WebView, Error> {
        builder(self.served, self.config, on_terminate)
            .build(window)
            .map_err(|error| {
                Error::new(
                    ErrorKind::WebView,
                    format!("cannot create the web view: {error}"),
                    "check that WebKit is available to this process",
                )
            })
    }
}

/// Reloads after WebKit terminated the page's process, which iOS does to
/// background apps; the history fallback brings back the current route.
pub(crate) fn reload(webview: &WebView) {
    if let Err(error) = webview.reload() {
        bridge::emit(&HostEvent::Error(Error::new(
            ErrorKind::WebView,
            format!("cannot reload the page: {error}"),
            "restart the app",
        )));
    }
}

/// wry's iOS web view background is the system background color, which is
/// what an empty `UILaunchScreen` shows, so there is no flash before the
/// first paint. Setting a fixed color here would ignore dark mode.
fn builder(
    served: Served,
    config: RunConfig,
    on_terminate: impl Fn() + 'static,
) -> WebViewBuilder<'static> {
    let origin = served.origin().to_owned();
    let window_origin = origin.clone();
    let generation = served.generation().map(str::to_owned);
    let mut builder = WebViewBuilder::new()
        .with_url(served.start_url())
        .with_initialization_script(FEEL_SCRIPT)
        .with_initialization_script(LINKS_SCRIPT)
        .with_allow_link_preview(false)
        .with_on_web_content_process_terminate_handler(on_terminate)
        .with_ipc_handler(|request| bridge::receive(request.body()))
        .with_on_page_load_handler(move |event, url| {
            if matches!(event, PageLoadEvent::Finished) {
                bridge::emit(&HostEvent::Ready {
                    url,
                    generation: generation.clone(),
                });
            }
        })
        .with_navigation_handler(move |url| {
            let leaves = leaves_app(&url, &origin);
            if leaves {
                open_in_browser(&url);
            }
            !leaves
        })
        .with_new_window_req_handler(move |url, _features| {
            if leaves_app(&url, &window_origin) {
                open_in_browser(&url);
            }
            NewWindowResponse::Deny
        });
    for script in config.scripts {
        builder = builder.with_initialization_script(script);
    }
    if let Served::Scheme(publication) = served {
        builder = builder.with_custom_protocol(SCHEME.into(), move |_, request| {
            publication.respond(&request)
        });
    }
    builder
}

/// Web links to other origins open in the system browser; everything else,
/// including `about:` and `blob:` frames, stays in the web view.
fn leaves_app(url: &str, origin: &str) -> bool {
    let same_origin = url
        .strip_prefix(origin)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with(['/', '?', '#']));
    let web = url.starts_with("http://") || url.starts_with("https://");
    web && !same_origin
}

fn open_in_browser(url: &str) {
    if let Err(error) = webbrowser::open(url) {
        bridge::emit(&HostEvent::Error(Error::new(
            ErrorKind::WebView,
            format!("cannot open {url} in the system browser: {error}"),
            "set a default web browser",
        )));
    }
}

fn url_origin(url: &str) -> &str {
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
