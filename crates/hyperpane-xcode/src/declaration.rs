use hyperpane_core::{Capability, Error, ErrorKind, NotificationCategory};
use serde::Deserialize;
use std::{collections::BTreeMap, path::PathBuf};

/// `[package.metadata.hyperpane.ios]`
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub struct IosDeclaration {
    pub capabilities: Vec<Capability>,
    pub(crate) url_schemes: Vec<String>,
    pub(crate) usage: BTreeMap<Usage, String>,
    /// A 1024 by 1024 pixel PNG; relative to the application's directory in
    /// `Cargo.toml`, and resolved against it when read.
    pub icon: Option<PathBuf>,
    pub(crate) launch_background: Option<Color>,
    /// A WidgetKit widget, which also declares the widget capability.
    pub(crate) widget: Option<Widget>,
    /// Options of the push capability.
    pub(crate) push: Option<Push>,
}

impl IosDeclaration {
    /// `capabilities`, and the widget capability when `widget` declares one.
    pub(crate) fn declared_capabilities(&self) -> Vec<Capability> {
        let widget = self.widget.as_ref().map(|_| Capability::Widget);
        self.capabilities.iter().copied().chain(widget).collect()
    }

    /// Checks that `push` configures a declared push capability, and that
    /// each capability that asks the person for access has the usage
    /// description iOS shows them.
    pub fn validate(&self) -> Result<(), Error> {
        if self.push.is_some() && !self.capabilities.contains(&Capability::Push) {
            return Err(Error::new(
                ErrorKind::Configuration,
                "[package.metadata.hyperpane.ios.push] configures push, which the app does not \
                    declare",
                format!(
                    "declare {} in [package.metadata.hyperpane.ios]",
                    Capability::Push.declaration()
                ),
            ));
        }
        let missing = self.capabilities.iter().find_map(|&capability| {
            let usage = required_usage(capability)?;
            (!self.usage.contains_key(&usage)).then_some((capability, usage))
        });
        let Some((capability, usage)) = missing else {
            return Ok(());
        };
        Err(Error::new(
            ErrorKind::Configuration,
            format!(
                "the {} capability needs the usage description {}, which the app does not \
                    declare",
                capability.name(),
                usage.info_key()
            ),
            format!(
                "add {} = \"<why the app asks>\" to [package.metadata.hyperpane.ios.usage]",
                usage.key()
            ),
        ))
    }

    /// The notification categories `push` declares.
    pub(crate) fn notification_categories(&self) -> Vec<NotificationCategory> {
        self.push
            .as_ref()
            .map(|push| push.categories.clone())
            .unwrap_or_default()
    }
}

/// `[package.metadata.hyperpane.ios.push]`
#[derive(Default, Deserialize)]
#[serde(default, rename_all = "kebab-case", deny_unknown_fields)]
pub(crate) struct Push {
    /// Notifications with `content-available` wake the app:
    /// `UIBackgroundModes` holds `remote-notification`.
    pub(crate) background: bool,
    /// A notification service extension, which attaches the image a
    /// notification's payload names.
    pub(crate) service_extension: bool,
    pub(crate) categories: Vec<NotificationCategory>,
}

/// `[package.metadata.hyperpane.ios] widget`
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Widget {
    /// What the widget gallery calls the widget.
    pub(crate) name: String,
}

/// A color written `#RRGGBB`.
#[derive(Deserialize)]
#[serde(try_from = "String")]
pub(crate) struct Color {
    pub(crate) red: u8,
    pub(crate) green: u8,
    pub(crate) blue: u8,
}

impl TryFrom<String> for Color {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        let digits = text.strip_prefix('#').filter(|digits| {
            digits.len() == 6 && digits.chars().all(|digit| digit.is_ascii_hexdigit())
        });
        let Some(digits) = digits else {
            return Err(format!("{text:?} is not a color written #RRGGBB"));
        };
        let value = u32::from_str_radix(digits, 16).expect("six hexadecimal digits fit in a u32");
        let [_, red, green, blue] = value.to_be_bytes();
        Ok(Self { red, green, blue })
    }
}

/// A key of `[package.metadata.hyperpane.ios.usage]`: why the app uses a
/// protected resource, which iOS shows when it asks the person.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Usage {
    Camera,
    Microphone,
    Location,
    FaceId,
    PhotoLibraryAdd,
}

impl Usage {
    /// Its key in `[package.metadata.hyperpane.ios.usage]`.
    fn key(self) -> &'static str {
        match self {
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::FaceId => "face-id",
            Self::PhotoLibraryAdd => "photo-library-add",
        }
    }

    /// The Info.plist key that carries the description.
    pub(crate) fn info_key(self) -> &'static str {
        match self {
            Self::Camera => "NSCameraUsageDescription",
            Self::Microphone => "NSMicrophoneUsageDescription",
            Self::Location => "NSLocationWhenInUseUsageDescription",
            Self::FaceId => "NSFaceIDUsageDescription",
            Self::PhotoLibraryAdd => "NSPhotoLibraryAddUsageDescription",
        }
    }
}

/// The usage description iOS shows when `capability` asks the person for
/// access; without it, iOS refuses the request.
fn required_usage(capability: Capability) -> Option<Usage> {
    match capability {
        Capability::Location => Some(Usage::Location),
        Capability::Biometrics => Some(Usage::FaceId),
        Capability::Push
        | Capability::Widget
        | Capability::Clipboard
        | Capability::Haptics
        | Capability::Keychain
        | Capability::Device
        | Capability::Settings
        | Capability::Share
        | Capability::Photos
        | Capability::Files => None,
    }
}

#[cfg(test)]
mod tests {
    use super::IosDeclaration;
    use hyperpane_core::{Error, ErrorKind};
    use serde_json::json;

    #[test]
    fn capabilities_get_what_they_need_from_the_declaration() {
        let undeclared_push = Error::new(
            ErrorKind::Configuration,
            "[package.metadata.hyperpane.ios.push] configures push, which the app does not declare",
            "declare capabilities = [\"push\"] in [package.metadata.hyperpane.ios]",
        );
        let no_face_id = Error::new(
            ErrorKind::Configuration,
            "the biometrics capability needs the usage description NSFaceIDUsageDescription, \
                which the app does not declare",
            "add face-id = \"<why the app asks>\" to [package.metadata.hyperpane.ios.usage]",
        );
        let located =
            json!({ "capabilities": ["location"], "usage": { "location": "Finds stores." } });
        for (ios, expected) in [
            (
                json!({ "capabilities": ["push"], "push": { "background": true } }),
                Ok(()),
            ),
            (
                json!({ "push": { "background": true } }),
                Err(undeclared_push),
            ),
            (json!({ "capabilities": ["biometrics"] }), Err(no_face_id)),
            (located, Ok(())),
        ] {
            let declaration: IosDeclaration = serde_json::from_value(ios).unwrap();
            assert_eq!(declaration.validate(), expected);
        }
    }
}
