use super::{Bundle, extension::Extension, write_scratch};
use crate::{
    entitlements::app_group_entitlement,
    plist::{PlistValue, fill},
};
use hyperpane_core::{Error, WIDGET_DOCUMENT_KEY, app_group};
use std::process::Command;

const WIDGET_SOURCE: &str = include_str!("widget/Widget.swift");
const RELOAD_SOURCE: &str = include_str!("widget/Reload.swift");
const RELOAD_FILE: &str = "Reload.swift";
const EXTENSION_POINT: &str = "com.apple.widgetkit-extension";

impl Bundle<'_> {
    /// Builds `PlugIns/<name>Widget.appex` for the widget the app declares,
    /// if any.
    pub(super) fn build_widget(&self) -> Result<(), Error> {
        let Some(widget) = &self.app.ios.widget else {
            return Ok(());
        };
        let source = fill(
            WIDGET_SOURCE,
            &[
                ("{{app_group}}", &app_group(&self.app.bundle_id)),
                ("{{document_key}}", WIDGET_DOCUMENT_KEY),
            ],
        );
        self.build_extension(&Extension {
            directory: format!("{}Widget.appex", self.app.name),
            executable: "HyperpaneWidget",
            bundle_id_suffix: ".widget",
            name: &widget.name,
            attributes: PlistValue::Dict(vec![(
                "NSExtensionPointIdentifier",
                PlistValue::String(EXTENSION_POINT.into()),
            )]),
            source,
            entitlements: vec![app_group_entitlement(&self.app.bundle_id)],
        })
    }

    /// Adds `Reload.swift`, which the host calls to reload the widget, to the
    /// host's link when the app declares a widget.
    pub(super) fn link_reload(&self, swiftc: &mut Command) -> Result<(), Error> {
        if self.app.ios.widget.is_none() {
            return Ok(());
        }
        let reload = write_scratch(self.scratch.path(), RELOAD_FILE, RELOAD_SOURCE)?;
        // Without it, swiftc compiles the file as a script whose `main` replaces the host's.
        swiftc.arg("-parse-as-library").arg(reload);
        Ok(())
    }
}
