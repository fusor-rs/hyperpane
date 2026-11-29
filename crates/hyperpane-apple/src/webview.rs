use hyperpane_core::{
    Error, ErrorKind, FirstPage, Host, HostEvent, SCHEME,
    bridge::{self, Capabilities, Launch, Page},
    emit,
};
use std::{error, rc::Rc};
use wry::{
    NewWindowResponse, PageLoadEvent, WebView, WebViewBuilder, WebViewBuilderExtDarwin,
    raw_window_handle::HasWindowHandle,
};

/// Removes the tap highlight and the long-press callout, which mark a page as
/// a website rather than an app.
const FEEL_SCRIPT: &str = include_str!("feel.js");
/// Turns links to a new window into navigations of this one, which the
/// navigation policy then keeps or sends to the system browser. wry 0.57
/// handles new-window requests on macOS only, so on iOS they do nothing.
const LINKS_SCRIPT: &str = include_str!("links.js");

struct WebPage(WebView);

impl Page for WebPage {
    fn evaluate_script(&self, script: &str) -> Result<(), Box<dyn error::Error>> {
        Ok(self.0.evaluate_script(script)?)
    }

    fn reload(&self) -> Result<(), Box<dyn error::Error>> {
        Ok(self.0.reload()?)
    }
}

/// Builds the web view into `window` and hands it to the bridge, with what
/// launched the app and the platform's capabilities.
pub(crate) fn show(
    host: Host,
    window: &impl HasWindowHandle,
    launch: Option<Launch>,
    capabilities: Rc<dyn Capabilities>,
) -> Result<(), Error> {
    let origins = host.origins();
    let webview = builder(host).build(window).map_err(|error| {
        Error::new(
            ErrorKind::WebView,
            format!("cannot create the web view: {error}"),
            "check that WebKit is available to this process",
        )
    })?;
    #[cfg(target_os = "ios")]
    crate::ios::answer_challenges(&webview, origins.clone());
    bridge::attach(Box::new(WebPage(webview)), origins, launch, capabilities);
    Ok(())
}

/// wry's iOS web view background is the system background color, which is
/// what an empty `UILaunchScreen` shows, so there is no flash before the
/// first paint. Setting a fixed color here would ignore dark mode.
fn builder(host: Host) -> WebViewBuilder<'static> {
    let origins = host.origins();
    let window_origins = origins.clone();
    let generation = host.generation().map(str::to_owned);
    let builder = match host.first_page() {
        FirstPage::Url(url) => WebViewBuilder::new().with_url(url),
        FirstPage::Html(page) => WebViewBuilder::new().with_html(page),
    };
    let mut builder = builder
        .with_initialization_script(bridge::SCRIPT)
        .with_initialization_script(FEEL_SCRIPT)
        .with_initialization_script(LINKS_SCRIPT)
        .with_allow_link_preview(false)
        .with_on_web_content_process_terminate_handler(bridge::terminated)
        .with_ipc_handler(|request| bridge::receive(&request))
        .with_on_page_load_handler(move |event, url| match event {
            PageLoadEvent::Started => bridge::load_started(),
            PageLoadEvent::Finished => emit(&HostEvent::Ready {
                url,
                generation: generation.clone(),
            }),
        })
        .with_navigation_handler(move |url| {
            let leaves = origins.leaves_app(&url);
            if leaves {
                open_in_browser(&url);
            }
            !leaves
        })
        .with_new_window_req_handler(move |url, _features| {
            if window_origins.leaves_app(&url) {
                open_in_browser(&url);
            }
            NewWindowResponse::Deny
        });
    for script in &host.config.scripts {
        builder = builder.with_initialization_script(script.as_str());
    }
    if let Some(publication) = host.into_scheme() {
        builder = builder.with_custom_protocol(SCHEME.into(), move |_, request| {
            publication.respond(&request)
        });
    }
    builder
}

fn open_in_browser(url: &str) {
    if let Err(error) = webbrowser::open(url) {
        emit(&HostEvent::Error(Error::new(
            ErrorKind::WebView,
            format!("cannot open {url} in the system browser: {error}"),
            "set a default web browser",
        )));
    }
}
