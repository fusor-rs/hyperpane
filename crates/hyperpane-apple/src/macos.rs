use crate::webview;
use clap::Parser;
use hyperpane_core::{
    DEFAULT_NAME, Error, ErrorKind, Host, RunConfig, Source,
    bridge::{self, Capabilities, NativeCall},
    read_script,
};
use std::{path::PathBuf, rc::Rc};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::{Window, WindowBuilder},
};

#[derive(Parser)]
#[command(
    name = "hyperpane-host",
    version,
    about = "Show a fusor application in a window"
)]
struct Arguments {
    /// The directory that `fusor build` wrote
    #[arg(required_unless_present = "url", conflicts_with = "url")]
    directory: Option<PathBuf>,
    /// Open this development server instead
    #[arg(long)]
    url: Option<String>,
    /// The window title
    #[arg(long, default_value = DEFAULT_NAME)]
    name: String,
    /// A JavaScript file to inject into every page; repeatable
    #[arg(long = "script")]
    scripts: Vec<PathBuf>,
}

/// The macOS host has no native capabilities yet.
struct MacCapabilities;

impl Capabilities for MacCapabilities {
    fn call(&self, call: NativeCall) {
        let error = Error::new(
            ErrorKind::Capability,
            format!("{} has no implementation in the macOS host", call.name),
            format!("{} is available on iOS for now", call.name),
        );
        bridge::answer(call.id, Err(error));
    }
}

pub(crate) fn load() -> Result<RunConfig, Error> {
    let arguments = Arguments::parse();
    let source = arguments
        .url
        .map(Source::Url)
        .or(arguments.directory.map(Source::Publication))
        .ok_or_else(|| {
            Error::new(
                ErrorKind::Configuration,
                "nothing to show",
                "pass the directory that `fusor build` wrote, or --url <address>",
            )
        })?;
    let scripts = arguments
        .scripts
        .iter()
        .map(|path| read_script(path))
        .collect::<Result<_, _>>()?;
    Ok(RunConfig {
        source,
        name: arguments.name,
        scripts,
        capabilities: Vec::new(),
    })
}

/// Opens the window and runs the event loop until the window closes. Returns
/// only when the window or its web view cannot be created.
pub(crate) fn run(host: Host) -> Error {
    let event_loop = EventLoop::new();
    let _window = match open(host, &event_loop) {
        Ok(window) => window,
        Err(error) => return error,
    };
    event_loop.run(|event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        if let Event::WindowEvent {
            event: WindowEvent::CloseRequested,
            ..
        } = event
        {
            *control_flow = ControlFlow::Exit;
        }
    })
}

fn open(host: Host, event_loop: &EventLoop<()>) -> Result<Window, Error> {
    let window = WindowBuilder::new()
        .with_title(&host.config.name)
        .build(event_loop)
        .map_err(|error| {
            Error::new(
                ErrorKind::WebView,
                format!("cannot open a window: {error}"),
                "run the host from a logged-in desktop session",
            )
        })?;
    webview::show(host, &window, None, Rc::new(MacCapabilities))?;
    Ok(window)
}
