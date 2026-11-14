use super::{Bundle, OUT_REMEDY, cannot_write, write_scratch};
use crate::{
    MINIMUM_IOS, Platform,
    entitlements::entitlements_plist,
    info_plist::{APP_VERSION, BUILD_NUMBER, INFO_PLIST_FILE},
    link,
    plist::{PlistValue, escape_xml, fill, plist_value},
    sign,
};
use hyperpane_core::Error;
use std::{fs, path::Path};

const INFO_PLIST: &str = include_str!("extension/Info.plist");
/// Where an app keeps its extensions.
const PLUGINS: &str = "PlugIns";
/// An extension starts in ExtensionFoundation's `main`, not in its own: with
/// `@main` alone, the widget traps at launch.
const EXTENSION_ENTRY: [&str; 4] = ["-Xlinker", "-e", "-Xlinker", "_NSExtensionMain"];

/// An app extension in the bundle's `PlugIns`, compiled from one Swift
/// source.
pub(super) struct Extension<'a> {
    /// Its directory in `PlugIns`, such as `OrdersWidget.appex`.
    pub(super) directory: String,
    /// Its executable and its Swift module.
    pub(super) executable: &'static str,
    /// What its bundle identifier adds to the app's, such as `.widget`.
    pub(super) bundle_id_suffix: &'static str,
    /// `CFBundleName` and `CFBundleDisplayName`.
    pub(super) name: &'a str,
    /// The `NSExtension` dictionary of its `Info.plist`.
    pub(super) attributes: PlistValue,
    pub(super) source: String,
    pub(super) entitlements: Vec<(&'static str, PlistValue)>,
}

impl Bundle<'_> {
    /// Writes `extension` into `PlugIns`, compiles and links it, and for a
    /// device signs it, before the app is signed.
    pub(super) fn build_extension(&self, extension: &Extension) -> Result<(), Error> {
        let appex = self.path.join(PLUGINS).join(&extension.directory);
        self.write_extension_info(&appex, extension)?;
        let executable = extension.executable;
        let scratch = self.scratch.path();
        let source = write_scratch(scratch, &format!("{executable}.swift"), &extension.source)?;
        let entitlements = write_scratch(
            scratch,
            &format!("{executable}-entitlements.plist"),
            &entitlements_plist(&extension.entitlements),
        )?;
        let mut swiftc = link::swiftc(self.platform);
        swiftc
            .args(["-parse-as-library", "-application-extension"])
            .args(["-module-name", executable])
            .arg(source)
            .args(EXTENSION_ENTRY);
        link::link(
            &mut swiftc,
            self.platform,
            &entitlements,
            &appex.join(executable),
        )?;
        if let Platform::Device(signing) = self.platform {
            sign::codesign(&appex, &signing.identity, &entitlements)?;
        }
        Ok(())
    }

    fn write_extension_info(&self, appex: &Path, extension: &Extension) -> Result<(), Error> {
        let info = fill(
            INFO_PLIST,
            &[
                (
                    "{{bundle_id}}",
                    &format!("{}{}", self.app.bundle_id, extension.bundle_id_suffix),
                ),
                ("{{executable}}", extension.executable),
                ("{{name}}", &escape_xml(extension.name)),
                ("{{app_version}}", APP_VERSION),
                ("{{build_number}}", BUILD_NUMBER),
                ("{{minimum_ios}}", MINIMUM_IOS),
                ("{{extension}}", &plist_value(&extension.attributes, 1)),
            ],
        );
        fs::create_dir_all(appex)
            .and_then(|()| fs::write(appex.join(INFO_PLIST_FILE), info))
            .map_err(|error| cannot_write(appex, &error, OUT_REMEDY))
    }
}

#[cfg(test)]
mod tests {
    use crate::{App, Bundle, Platform, entitlements::entitlements, info_plist::tests::orders_app};
    use hyperpane_core::Source;
    use serde_json::json;
    use std::{
        fs,
        path::{Path, PathBuf},
        process::Command,
    };

    const WIDGET_KEYS: [&str; 5] = [
        "<key>CFBundleIdentifier</key><string>com.example.orders.widget</string>",
        "<key>CFBundleExecutable</key><string>HyperpaneWidget</string>",
        "<key>CFBundleDisplayName</key><string>Open orders</string>",
        "<key>CFBundlePackageType</key><string>XPC!</string>",
        "<key>NSExtensionPointIdentifier</key><string>com.apple.widgetkit-extension</string>",
    ];
    const SERVICE_KEYS: [&str; 4] = [
        "<key>CFBundleIdentifier</key><string>com.example.orders.notification-service</string>",
        "<key>CFBundlePackageType</key><string>XPC!</string>",
        "<key>NSExtensionPointIdentifier</key><string>com.apple.usernotifications.service</string>",
        "<key>NSExtensionPrincipalClass</key>\
            <string>HyperpaneNotificationService.NotificationService</string>",
    ];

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
    /// simulator reads.
    fn linked_entitlements(executable: &Path, scratch: &Path) -> String {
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

    /// Builds the extensions `app` declares into its bundle in `out`, and
    /// returns the bundle's path.
    fn build_extensions(app: &App, out: &Path) -> PathBuf {
        let dist = tempfile::tempdir().unwrap();
        fs::write(
            dist.path().join(".fusor-output.json"),
            r#"{"version":1,"generation":"g-1","base_path":"/"}"#,
        )
        .unwrap();
        let source = Source::Publication(dist.path().to_path_buf());
        let bundle = Bundle::new(&source, app, &Platform::Simulator, out).unwrap();
        fs::create_dir_all(bundle.path()).unwrap();
        bundle.build_widget().unwrap();
        bundle.build_notification_service().unwrap();
        bundle.path().to_path_buf()
    }

    #[test]
    fn extensions_bundle_layout() {
        let group = concat!(
            "  <key>com.apple.security.application-groups</key>\n",
            "  <array>\n",
            "    <string>group.com.example.orders</string>\n",
            "  </array>\n",
        );
        let widget = json!({ "widget": { "name": "Open orders" } });
        let service = json!({ "capabilities": ["push"], "push": { "service-extension": true } });
        for (ios, files, keys, entitled) in [
            (json!({}), &[][..], &[][..], [false, false]),
            (
                widget,
                &[
                    "PlugIns/OrdersWidget.appex/HyperpaneWidget",
                    "PlugIns/OrdersWidget.appex/Info.plist",
                ][..],
                &WIDGET_KEYS[..],
                [true, true],
            ),
            (
                service,
                &[
                    "PlugIns/OrdersNotificationService.appex/HyperpaneNotificationService",
                    "PlugIns/OrdersNotificationService.appex/Info.plist",
                ][..],
                &SERVICE_KEYS[..],
                [false, false],
            ),
        ] {
            let app = orders_app(serde_json::from_value(ios).unwrap());
            let out = tempfile::tempdir().unwrap();
            let scratch = tempfile::tempdir().unwrap();
            let bundle = build_extensions(&app, out.path());
            assert_eq!(files_under(&bundle), files);
            let file = |info: bool| {
                let found = files
                    .iter()
                    .find(|file| file.ends_with("Info.plist") == info);
                found.map(|file| bundle.join(file))
            };
            let info: String = file(true)
                .map(|info| fs::read_to_string(info).unwrap())
                .unwrap_or_default()
                .lines()
                .map(str::trim)
                .collect();
            let missing: Vec<_> = keys.iter().filter(|key| !info.contains(*key)).collect();
            assert!(missing.is_empty(), "{missing:?} not in {info}");
            let app_entitlements = entitlements(&app.bundle_id, &app.ios.declared_capabilities());
            let appex_entitlements = file(false)
                .map(|executable| linked_entitlements(&executable, scratch.path()))
                .unwrap_or_default();
            let carried = [app_entitlements, appex_entitlements].map(|plist| plist.contains(group));
            assert_eq!(carried, entitled, "{files:?}");
        }
    }
}
