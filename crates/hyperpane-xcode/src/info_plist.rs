use crate::{
    App, IosDeclaration, MINIMUM_IOS, Platform,
    bundle::LAUNCH_BACKGROUND,
    plist::{PlistValue, escape_xml, fill, plist_entries, plist_value},
    sdk::Sdk,
};
use hyperpane_core::{BACKGROUND_MODES, HOST_BINARY, REMOTE_NOTIFICATION_MODE};

pub(crate) const INFO_PLIST_FILE: &str = "Info.plist";
pub(crate) const APP_VERSION: &str = "1.0";
pub(crate) const BUILD_NUMBER: &str = "1";
const INFO_PLIST: &str = include_str!("Info.plist");

pub(crate) fn info_plist(app: &App, platform: &Platform, sdk: &Sdk) -> String {
    let name = escape_xml(&app.name);
    let launch_screen = plist_value(&launch_screen(&app.ios), 1);
    let declared = plist_entries(&declared_keys(&app.ios), 1);
    let values = [
        ("{{bundle_id}}", app.bundle_id.as_str()),
        ("{{executable}}", HOST_BINARY),
        ("{{name}}", &name),
        ("{{app_version}}", APP_VERSION),
        ("{{build_number}}", BUILD_NUMBER),
        ("{{minimum_ios}}", MINIMUM_IOS),
        ("{{supported_platform}}", platform.supported_platform()),
        ("{{sdk}}", platform.sdk()),
        ("{{sdk_version}}", &sdk.version),
        ("{{sdk_build}}", &sdk.build),
        ("{{xcode}}", &sdk.xcode),
        ("{{xcode_build}}", &sdk.xcode_build),
        ("{{launch_screen}}", &launch_screen),
        ("{{declared}}", &declared),
    ];
    fill(INFO_PLIST, &values)
}

/// `UILaunchScreen` must be present, even empty, or iOS shows the app in a
/// 320 by 480 point compatibility window. Empty, it shows the system
/// background.
fn launch_screen(ios: &IosDeclaration) -> PlistValue {
    let color = ios.launch_background.as_ref().map(|_| {
        let name = PlistValue::String(LAUNCH_BACKGROUND.into());
        ("UIColorName", name)
    });
    PlistValue::Dict(color.into_iter().collect())
}

/// The URL schemes, background push and usage descriptions from
/// `[package.metadata.hyperpane.ios]`.
fn declared_keys(ios: &IosDeclaration) -> Vec<(&'static str, PlistValue)> {
    let mut keys = Vec::new();
    if !ios.url_schemes.is_empty() {
        let schemes = ios.url_schemes.iter().cloned().map(PlistValue::String);
        let url_type = PlistValue::Dict(vec![(
            "CFBundleURLSchemes",
            PlistValue::Array(schemes.collect()),
        )]);
        keys.push(("CFBundleURLTypes", PlistValue::Array(vec![url_type])));
    }
    if ios.push.as_ref().is_some_and(|push| push.background) {
        let mode = PlistValue::String(REMOTE_NOTIFICATION_MODE.into());
        keys.push((BACKGROUND_MODES, PlistValue::Array(vec![mode])));
    }
    let descriptions = ios
        .usage
        .iter()
        .map(|(usage, description)| (usage.info_key(), PlistValue::String(description.clone())));
    keys.extend(descriptions);
    keys
}

#[cfg(test)]
pub(crate) mod tests {
    use super::{declared_keys, info_plist};
    use crate::{
        App, IosDeclaration, Platform, Signing, bundle::run_config, plist::plist_entries, sdk::Sdk,
    };
    use hyperpane_core::Source;
    use serde_json::json;

    pub(crate) fn orders_app(ios: IosDeclaration) -> App {
        App {
            name: "Orders".into(),
            bundle_id: "com.example.orders".into(),
            scripts: Vec::new(),
            ios,
        }
    }

    #[test]
    fn declarations_map_to_bundle_keys() {
        let category = json!({ "id": "order", "actions": [{ "id": "track", "title": "Track" }] });
        let orders = json!({
            "capabilities": ["push"],
            "url-schemes": ["orders"],
            "remote-origins": ["https://hub.example.com"],
            "usage": { "location": "Shows the stores near you.", "camera": "Scans receipts." },
            "push": { "background": true, "categories": [category] },
        });
        let orders_keys = concat!(
            "  <key>CFBundleURLTypes</key>\n",
            "  <array>\n",
            "    <dict>\n",
            "      <key>CFBundleURLSchemes</key>\n",
            "      <array>\n",
            "        <string>orders</string>\n",
            "      </array>\n",
            "    </dict>\n",
            "  </array>\n",
            "  <key>UIBackgroundModes</key>\n",
            "  <array>\n",
            "    <string>remote-notification</string>\n",
            "  </array>\n",
            "  <key>NSCameraUsageDescription</key>\n",
            "  <string>Scans receipts.</string>\n",
            "  <key>NSLocationWhenInUseUsageDescription</key>\n",
            "  <string>Shows the stores near you.</string>\n",
        );
        let order_category = json!([{
            "id": "order",
            "actions": [{
                "id": "track",
                "title": "Track",
                "foreground": false,
                "destructive": false,
                "input": null,
            }],
        }]);
        for (ios, keys, capabilities, categories, origins) in [
            (Default::default(), "", json!([]), json!([]), json!([])),
            (
                serde_json::from_value(orders).unwrap(),
                orders_keys,
                json!(["push"]),
                order_category,
                json!(["https://hub.example.com"]),
            ),
        ] {
            let app = orders_app(ios);
            let config = serde_json::to_value(
                run_config(&Source::Publication("dist".into()), &app).unwrap(),
            )
            .unwrap();
            let bundle = (
                plist_entries(&declared_keys(&app.ios), 1),
                config["capabilities"].clone(),
                config["notification_categories"].clone(),
                config["remote_origins"].clone(),
            );
            assert_eq!(bundle, (keys.to_owned(), capabilities, categories, origins));
        }
    }

    #[test]
    fn bundle_loads_the_copied_publication_or_the_dev_server() {
        let device = json!({ "capabilities": ["device"] });
        let app = orders_app(serde_json::from_value(device).unwrap());
        for (source, expected) in [
            (
                Source::Publication("/orders/dist".into()),
                json!({ "publication": "publication" }),
            ),
            (
                Source::Url("http://localhost:4173/".into()),
                json!({ "url": "http://localhost:4173/" }),
            ),
        ] {
            let config = serde_json::to_value(run_config(&source, &app).unwrap()).unwrap();
            let bundled = (config["source"].clone(), config["capabilities"].clone());
            assert_eq!(bundled, (expected, json!(["device"])));
        }
    }

    #[test]
    fn device_info_plist_carries_the_sdk_keys() {
        let sdk = Sdk::read(
            "27.1\n",
            "24A94232\n",
            "Xcode 27.1\nBuild version 27A9275\n",
        )
        .unwrap();
        let app = orders_app(IosDeclaration::default());
        let device = Platform::Device(Signing {
            identity: "-".into(),
            profile: None,
        });
        for (platform, name, supported) in [
            (Platform::Simulator, "iphonesimulator", "iPhoneSimulator"),
            (device, "iphoneos", "iPhoneOS"),
        ] {
            let expected = [
                format!(
                    "  <key>CFBundleSupportedPlatforms</key>\
                    <array><string>{supported}</string></array>"
                ),
                format!("  <key>DTPlatformName</key><string>{name}</string>"),
                "  <key>DTPlatformVersion</key><string>27.1</string>".into(),
                "  <key>DTPlatformBuild</key><string>24A94232</string>".into(),
                format!("  <key>DTSDKName</key><string>{name}27.1</string>"),
                "  <key>DTSDKBuild</key><string>24A94232</string>".into(),
                "  <key>DTXcode</key><string>2710</string>".into(),
                "  <key>DTXcodeBuild</key><string>27A9275</string>".into(),
            ];
            let plist = info_plist(&app, &platform, &sdk);
            let keys: Vec<_> = plist
                .lines()
                .filter(|line| line.contains("<key>DT") || line.contains("SupportedPlatforms"))
                .collect();
            assert_eq!(keys, expected);
        }
    }
}
