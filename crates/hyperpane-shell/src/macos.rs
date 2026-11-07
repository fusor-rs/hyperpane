use crate::{
    Error, ErrorKind,
    host::{self, Host},
};
use tao::{
    event::{Event, WindowEvent},
    event_loop::{ControlFlow, EventLoop, EventLoopBuilder},
    window::{Window, WindowBuilder},
};
use wry::WebView;

enum Command {
    Reload,
}

/// Opens the window and runs the event loop until the window closes. Returns
/// only when the window or its web view cannot be created.
pub(crate) fn run(host: Host) -> Error {
    let event_loop = EventLoopBuilder::with_user_event().build();
    let (_window, webview) = match open(host, &event_loop) {
        Ok(view) => view,
        Err(error) => return error,
    };
    event_loop.run(move |event, _, control_flow| {
        *control_flow = ControlFlow::Wait;
        match event {
            Event::UserEvent(Command::Reload) => host::reload(&webview),
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    })
}

fn open(host: Host, event_loop: &EventLoop<Command>) -> Result<(Window, WebView), Error> {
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
    let proxy = event_loop.create_proxy();
    let webview = host.web_view(&window, move || {
        // Fails only after the event loop has exited, when nothing is left to reload.
        let _ = proxy.send_event(Command::Reload);
    })?;
    Ok((window, webview))
}
