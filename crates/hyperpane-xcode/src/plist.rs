const PLIST_INDENT: &str = "  ";

/// A value in the part of a plist that hyperpane generates.
pub(crate) enum PlistValue {
    String(String),
    Array(Vec<PlistValue>),
    Dict(Vec<(&'static str, PlistValue)>),
}

/// One line per element, indented by `depth`.
pub(crate) fn plist_entries(entries: &[(&str, PlistValue)], depth: usize) -> String {
    let indent = PLIST_INDENT.repeat(depth);
    entries
        .iter()
        .map(|(key, value)| format!("{indent}<key>{key}</key>\n{}", plist_value(value, depth)))
        .collect()
}

pub(crate) fn plist_value(value: &PlistValue, depth: usize) -> String {
    let indent = PLIST_INDENT.repeat(depth);
    match value {
        PlistValue::String(text) => format!("{indent}<string>{}</string>\n", escape_xml(text)),
        PlistValue::Array(items) => {
            let items: String = items
                .iter()
                .map(|item| plist_value(item, depth + 1))
                .collect();
            format!("{indent}<array>\n{items}{indent}</array>\n")
        }
        PlistValue::Dict(entries) => {
            let entries = plist_entries(entries, depth + 1);
            format!("{indent}<dict>\n{entries}{indent}</dict>\n")
        }
    }
}

pub(crate) fn escape_xml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// `template` with each placeholder replaced by its value.
pub(crate) fn fill(template: &str, values: &[(&str, &str)]) -> String {
    values
        .iter()
        .fold(template.to_owned(), |filled, (placeholder, value)| {
            filled.replace(placeholder, value)
        })
}
