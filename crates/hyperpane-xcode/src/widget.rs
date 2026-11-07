use crate::{
    App, MINIMUM_IOS, Platform,
    bundle::{OUT_REMEDY, cannot_write, write_scratch},
    declaration::Widget,
    entitlements::{app_group_entitlement, entitlements_plist},
    info_plist::{APP_VERSION, BUILD_NUMBER, INFO_PLIST_FILE},
    link,
    plist::{escape_xml, fill},
    sign,
};
use hyperpane_core::{Error, WIDGET_DOCUMENT_KEY, app_group};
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
pub(crate) fn build(
    bundle: &Path,
    app: &App,
    platform: &Platform,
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
    if let Platform::Device(signing) = platform {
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
        .map_err(|error| cannot_write(appex, &error, OUT_REMEDY))
}

/// Adds `Reload.swift`, which the host calls to reload the widget, to the
/// host's link when `app` declares a widget.
pub(crate) fn link_reload(swiftc: &mut Command, app: &App, scratch: &Path) -> Result<(), Error> {
    if app.ios.widget.is_none() {
        return Ok(());
    }
    let reload = write_scratch(scratch, RELOAD_FILE, RELOAD_SOURCE)?;
    // Without it, swiftc compiles the file as a script whose `main` replaces the host's.
    swiftc.arg("-parse-as-library").arg(reload);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::build;
    use crate::{
        IosDeclaration, Platform, declaration::Widget, entitlements::entitlements,
        info_plist::tests::orders_app,
    };
    use std::{fs, path::Path, process::Command};

    /// The files under `dir`, relative to it.
    fn files_under(dir: &Path) -> Vec<String> {
        let mut files = Vec::new();
        let mut pending = vec![dir.to_path_buf()];
        while let Some(directory) = pending.pop() {
            for entry in fs::read_dir(directory).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    files.push(path.strip_prefix(dir).unwrap().display().to_string());
                }
            }
        }
        files.sort();
        files
    }

    /// The `__TEXT,__entitlements` section of `executable`, which the
    /// simulator reads; empty when there is no executable.
    fn linked_entitlements(executable: &Path, scratch: &Path) -> String {
        if !executable.is_file() {
            return String::new();
        }
        let section = scratch.join("section.plist");
        let extract = Command::new("segedit")
            .arg(executable)
            .args(["-extract", "__TEXT", "__entitlements"])
            .arg(&section)
            .status()
            .unwrap();
        assert!(extract.success());
        fs::read_to_string(section).unwrap()
    }

    #[test]
    fn widget_bundle_layout() {
        let group = concat!(
            "  <key>com.apple.security.application-groups</key>\n",
            "  <array>\n",
            "    <string>group.com.example.orders</string>\n",
            "  </array>\n",
        );
        let appex_keys = [
            "<key>CFBundleIdentifier</key><string>com.example.orders.widget</string>",
            "<key>CFBundleExecutable</key><string>HyperpaneWidget</string>",
            "<key>CFBundleDisplayName</key><string>Open orders</string>",
            "<key>CFBundlePackageType</key><string>XPC!</string>",
            "<key>NSExtensionPointIdentifier</key><string>com.apple.widgetkit-extension</string>",
        ];
        let appex_files = [
            "PlugIns/OrdersWidget.appex/HyperpaneWidget",
            "PlugIns/OrdersWidget.appex/Info.plist",
        ];
        for (widget, files, keys, entitled) in [
            (None, &[][..], &[][..], [false, false]),
            (
                Some("Open orders"),
                &appex_files[..],
                &appex_keys[..],
                [true, true],
            ),
        ] {
            let app = orders_app(IosDeclaration {
                widget: widget.map(|name| Widget { name: name.into() }),
                ..IosDeclaration::default()
            });
            let bundle = tempfile::tempdir().unwrap();
            let scratch = tempfile::tempdir().unwrap();
            build(bundle.path(), &app, &Platform::Simulator, scratch.path()).unwrap();
            assert_eq!(files_under(bundle.path()), files, "{widget:?}");
            let appex = bundle.path().join("PlugIns/OrdersWidget.appex");
            let info = appex.join("Info.plist");
            let info = if info.is_file() {
                fs::read_to_string(info).unwrap()
            } else {
                String::new()
            };
            let present: Vec<_> = appex_keys
                .into_iter()
                .filter(|key| info.lines().any(|line| line.trim() == *key))
                .collect();
            assert_eq!(present, keys, "{widget:?}");
            let app_entitlements = entitlements(&app.bundle_id, &app.ios.declared_capabilities());
            let appex_entitlements =
                linked_entitlements(&appex.join("HyperpaneWidget"), scratch.path());
            let carried = [app_entitlements, appex_entitlements].map(|plist| plist.contains(group));
            assert_eq!(carried, entitled, "{widget:?}");
        }
    }
}
