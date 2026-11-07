use super::{
    APP_VERSION, App, BUILD_NUMBER, INFO_PLIST_FILE, IosPlatform, OUT_REMEDY,
    app_group_entitlement, entitlements_plist, escape_xml, fill, link, sign, write_scratch,
};
use crate::{host::MINIMUM_IOS, project::Widget};
use hyperpane_shell::{Error, ErrorKind, WIDGET_DOCUMENT_KEY, app_group};
use std::{fs, path::Path, process::Command};

const WIDGET_SOURCE: &str = include_str!("widget/Widget.swift");
const RELOAD_SOURCE: &str = include_str!("widget/Reload.swift");
const INFO_PLIST: &str = include_str!("widget/Info.plist");
const WIDGET_FILE: &str = "Widget.swift";
const RELOAD_FILE: &str = "Reload.swift";
const ENTITLEMENTS_FILE: &str = "widget-entitlements.plist";
/// Where an app keeps its extensions.
const PLUGINS: &str = "PlugIns";
/// The extension's executable and its Swift module.
const EXECUTABLE: &str = "HyperpaneWidget";
/// The extension's bundle identifier is the app's with this suffix.
const BUNDLE_ID_SUFFIX: &str = ".widget";
/// An extension starts in ExtensionFoundation's `main`, not in its own: with
/// `@main` alone, the widget traps at launch.
const EXTENSION_ENTRY: [&str; 4] = ["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"];

/// Builds `PlugIns/<name>Widget.appex` in `bundle` for the widget that `app`
/// declares, if any, and for a device signs it, before the app is signed.
pub(super) fn build(
    bundle: &Path,
    app: &App,
    platform: &IosPlatform,
    scratch: &Path,
) -> Result<(), Error> {
    let Some(widget) = &app.ios.widget else {
        return Ok(());
    };
    let appex = bundle
        .join(PLUGINS)
        .join(format!("{}Widget.appex", app.name));
    write_info_plist(&appex, app, widget)?;
    let source = fill(
        WIDGET_SOURCE,
        &[
            ("{{app_group}}", &app_group(&app.bundle_id)),
            ("{{document_key}}", WIDGET_DOCUMENT_KEY),
        ],
    );
    let source = write_scratch(scratch, WIDGET_FILE, &source)?;
    let entitlements = write_scratch(
        scratch,
        ENTITLEMENTS_FILE,
        &entitlements_plist(&[app_group_entitlement(&app.bundle_id)]),
    )?;
    let mut swiftc = link::swiftc(platform);
    swiftc
        .args(["-parse-as-library", "-application-extension"])
        .args(["-module-name", EXECUTABLE])
        .arg(source)
        .args(EXTENSION_ENTRY);
    link::link(
        &mut swiftc,
        platform,
        &entitlements,
        &appex.join(EXECUTABLE),
    )?;
    if let IosPlatform::Device(signing) = platform {
        sign::codesign(&appex, &signing.identity, &entitlements)?;
    }
    Ok(())
}

fn write_info_plist(appex: &Path, app: &App, widget: &Widget) -> Result<(), Error> {
    let info = fill(
        INFO_PLIST,
        &[
            (
                "{{bundle_id}}",
                &format!("{}{BUNDLE_ID_SUFFIX}", app.bundle_id),
            ),
            ("{{executable}}", EXECUTABLE),
            ("{{name}}", &escape_xml(&widget.name)),
            ("{{app_version}}", APP_VERSION),
            ("{{build_number}}", BUILD_NUMBER),
            ("{{minimum_ios}}", MINIMUM_IOS),
        ],
    );
    fs::create_dir_all(appex)
        .and_then(|()| fs::write(appex.join(INFO_PLIST_FILE), info))
        .map_err(|error| {
            Error::new(
                ErrorKind::Bundle,
                format!("cannot write {}: {error}", appex.display()),
                OUT_REMEDY,
            )
        })
}

/// Adds `Reload.swift`, which the host calls to reload the widget, to the
/// host's link when `app` declares a widget.
pub(super) fn link_reload(swiftc: &mut Command, app: &App, scratch: &Path) -> Result<(), Error> {
    if app.ios.widget.is_none() {
        return Ok(());
    }
    let reload = write_scratch(scratch, RELOAD_FILE, RELOAD_SOURCE)?;
    // Without it, swiftc compiles the file as a script whose `main` replaces the host's.
    swiftc.arg("-parse-as-library").arg(reload);
    Ok(())
}
