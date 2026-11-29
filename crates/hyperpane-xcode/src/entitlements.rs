use crate::plist::{PlistValue, fill, plist_entries};
use hyperpane_core::{Capability, app_group};

const ENTITLEMENTS_PLIST: &str = include_str!("entitlements.plist");
/// The APNs environment an app without a provisioning profile registers with.
const APS_ENVIRONMENT: &str = "development";

/// What the simulator grants the app: the keys Xcode adds from the simulator
/// SDK's `Entitlements.plist` when there is no team, which the keychain
/// capability also uses, and those capabilities need.
pub(crate) fn entitlements(bundle_id: &str, capabilities: &[Capability]) -> String {
    let mut entries = vec![
        (
            "application-identifier",
            PlistValue::String(bundle_id.into()),
        ),
        keychain_group_entitlement(bundle_id),
    ];
    entries.extend(
        capabilities
            .iter()
            .filter_map(|capability| match capability {
                Capability::Push => Some((
                    "aps-environment",
                    PlistValue::String(APS_ENVIRONMENT.into()),
                )),
                Capability::Widget => Some(app_group_entitlement(bundle_id)),
                Capability::Clipboard
                | Capability::Haptics
                | Capability::Keychain
                | Capability::Device
                | Capability::Settings
                | Capability::Location
                | Capability::Biometrics
                | Capability::Share
                | Capability::Photos
                | Capability::Files
                | Capability::WebAuth
                | Capability::Proxy
                | Capability::SigningKey
                | Capability::Trust => None,
            }),
    );
    entitlements_plist(&entries)
}

/// The keychain access group of the app `bundle_id`, which its notification
/// service extension shares to read the key sealed notifications open with.
pub(crate) fn keychain_group_entitlement(bundle_id: &str) -> (&'static str, PlistValue) {
    let group = PlistValue::Array(vec![PlistValue::String(bundle_id.into())]);
    ("keychain-access-groups", group)
}

/// The App Group that the app `bundle_id` shares with its widget.
pub(crate) fn app_group_entitlement(bundle_id: &str) -> (&'static str, PlistValue) {
    let group = PlistValue::String(app_group(bundle_id));
    (
        "com.apple.security.application-groups",
        PlistValue::Array(vec![group]),
    )
}

pub(crate) fn entitlements_plist(entries: &[(&str, PlistValue)]) -> String {
    fill(
        ENTITLEMENTS_PLIST,
        &[("{{entitlements}}", &plist_entries(entries, 1))],
    )
}

#[cfg(test)]
mod tests {
    use super::entitlements;
    use hyperpane_core::Capability;

    #[test]
    fn entitlements_follow_declared_capabilities() {
        let base = concat!(
            "  <key>application-identifier</key>\n",
            "  <string>com.example.orders</string>\n",
            "  <key>keychain-access-groups</key>\n",
            "  <array>\n",
            "    <string>com.example.orders</string>\n",
            "  </array>\n",
        );
        let push = "  <key>aps-environment</key>\n  <string>development</string>\n";
        for (capabilities, entries) in [
            (vec![], base.to_owned()),
            (vec![Capability::Push], base.to_owned() + push),
        ] {
            let expected = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
                <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \
                \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
                <plist version=\"1.0\">\n<dict>\n{entries}</dict>\n</plist>\n"
            );
            assert_eq!(entitlements("com.example.orders", &capabilities), expected);
        }
    }
}
