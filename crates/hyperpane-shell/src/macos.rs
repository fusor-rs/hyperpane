use crate::{Error, ErrorKind, host::Host};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop},
    window::{Window, WindowBuilder},
};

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
    host.show(&window, None)?;
    Ok(window)
}
