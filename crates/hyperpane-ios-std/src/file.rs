use objc2_foundation::{NSData, NSDataBase64EncodingOptions};
use objc2_uniform_type_identifiers::UTType;
use serde::Serialize;

/// A file the person picked, as the page receives it: its bytes travel as
/// base64 in the bridge's JSON, which the page turns into a `Blob`, or into a
/// `data:` URL by prefixing `data:<type>;base64,`.
#[derive(Serialize)]
pub(crate) struct PickedFile {
    name: Option<String>,
    /// The MIME type, when iOS knows the file's type.
    #[serde(rename = "type")]
    mime_type: Option<String>,
    data: String,
}

impl PickedFile {
    pub(crate) fn new(name: Option<String>, mime_type: Option<String>, data: &NSData) -> Self {
        Self {
            name,
            mime_type,
            data: data
                .base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty())
                .to_string(),
        }
    }
}

pub(crate) fn mime_type(content_type: &UTType) -> Option<String> {
    content_type
        .preferredMIMEType()
        .map(|mime_type| mime_type.to_string())
}
