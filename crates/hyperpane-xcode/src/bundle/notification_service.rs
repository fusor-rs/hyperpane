use super::{Bundle, extension::Extension};
use crate::entitlements::keychain_group_entitlement;
use crate::plist::PlistValue;
use hyperpane_core::Error;

const SOURCE: &str = include_str!("notification_service/NotificationService.swift");
const EXECUTABLE: &str = "HyperpaneNotificationService";
const EXTENSION_POINT: &str = "com.apple.usernotifications.service";

impl Bundle<'_> {
    /// Builds `PlugIns/<name>NotificationService.appex` when the app's push
    /// declares a service extension.
    pub(super) fn build_notification_service(&self) -> Result<(), Error> {
        let declared = self.app.ios.push.as_ref();
        if !declared.is_some_and(|push| push.service_extension) {
            return Ok(());
        }
        let principal_class = format!("{EXECUTABLE}.NotificationService");
        self.build_extension(&Extension {
            directory: format!("{}NotificationService.appex", self.app.name),
            executable: EXECUTABLE,
            bundle_id_suffix: ".notification-service",
            name: &self.app.name,
            attributes: PlistValue::Dict(vec![
                (
                    "NSExtensionPointIdentifier",
                    PlistValue::String(EXTENSION_POINT.into()),
                ),
                (
                    "NSExtensionPrincipalClass",
                    PlistValue::String(principal_class),
                ),
            ]),
            source: SOURCE.to_owned(),
            entitlements: vec![keychain_group_entitlement(&self.app.bundle_id)],
        })
    }
}
