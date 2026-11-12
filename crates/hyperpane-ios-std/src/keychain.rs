use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, NativeCall},
};
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType};
use objc2_security::{
    SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate, errSecItemNotFound,
    errSecSuccess, kSecAttrAccount, kSecAttrService, kSecClass, kSecClassGenericPassword,
    kSecMatchLimit, kSecMatchLimitOne, kSecReturnData, kSecValueData,
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::ptr::{self, NonNull};

const CALLS_REMEDY: &str =
    "use the calls and arguments docs/capabilities.md lists under \"Keychain\"";
const FAILURE_REMEDY: &str = "bundle the app with hyperpane, which gives it the \
    keychain-access-groups entitlement; look up the OSStatus in Security's SecBase.h";
/// The service of the app's items, which the keychain keeps apart from other
/// apps' by the app's keychain access group.
const SERVICE: &str = "hyperpane";

#[derive(Deserialize)]
struct Key {
    key: String,
}

#[derive(Deserialize)]
struct Entry {
    key: String,
    value: String,
}

/// Runs a `keychain.*` call, which answers at once.
pub(crate) fn call(call: &NativeCall) {
    let result = match call.name.as_str() {
        "keychain.get" => call
            .arguments(CALLS_REMEDY)
            .and_then(|Key { key }| get(&key))
            .map(|value| json!({ "value": value })),
        "keychain.set" => call
            .arguments(CALLS_REMEDY)
            .and_then(|entry: Entry| set(&entry))
            .map(|()| Value::Null),
        "keychain.delete" => call
            .arguments(CALLS_REMEDY)
            .and_then(|Key { key }| delete(&key))
            .map(|()| Value::Null),
        _ => Err(call.unknown(CALLS_REMEDY)),
    };
    bridge::answer(call.id, result);
}

/// The generic password of [`SERVICE`] whose account is `key`.
struct Item {
    service: CFRetained<CFString>,
    account: CFRetained<CFString>,
}

impl Item {
    fn new(key: &str) -> Self {
        Self {
            service: CFString::from_str(SERVICE),
            account: CFString::from_str(key),
        }
    }

    /// A query for the item, with `extra` entries.
    fn query(&self, extra: &[(&CFString, &CFType)]) -> CFRetained<CFDictionary<CFString, CFType>> {
        // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
        let class = unsafe { kSecClass };
        // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
        let generic_password = unsafe { kSecClassGenericPassword };
        // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
        let service = unsafe { kSecAttrService };
        // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
        let account = unsafe { kSecAttrAccount };
        let mut entries = vec![
            (class, &**generic_password),
            (service, &*self.service),
            (account, &*self.account),
        ];
        entries.extend_from_slice(extra);
        let (keys, values): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        CFDictionary::from_slices(&keys, &values)
    }
}

fn get(key: &str) -> Result<Option<String>, Error> {
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let return_data = unsafe { kSecReturnData };
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let match_limit = unsafe { kSecMatchLimit };
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let one = unsafe { kSecMatchLimitOne };
    let query = Item::new(key).query(&[(return_data, CFBoolean::new(true)), (match_limit, one)]);
    let mut result: *const CFType = ptr::null();
    // SAFETY: the query maps CFString keys to CFType values, and `result` is a
    // valid place for the one item's data.
    let status = unsafe { SecItemCopyMatching(query.as_opaque(), &mut result) };
    if status == errSecItemNotFound {
        return Ok(None);
    }
    checked("keychain.get", status)?;
    let not_text = || {
        Error::new(
            ErrorKind::Capability,
            format!("the keychain item {key:?} does not hold text"),
            "store values with keychain.set",
        )
    };
    let data = NonNull::new(result.cast_mut()).ok_or_else(not_text)?;
    // SAFETY: SecItemCopyMatching succeeded and gave a +1 reference to the item's data.
    let data = unsafe { CFRetained::from_raw(data) };
    let bytes = data.downcast::<CFData>().map_err(|_| not_text())?.to_vec();
    String::from_utf8(bytes).map(Some).map_err(|_| not_text())
}

/// Updates the item, or adds it when there is none.
fn set(entry: &Entry) -> Result<(), Error> {
    let item = Item::new(&entry.key);
    let data = CFData::from_bytes(entry.value.as_bytes());
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let value = unsafe { kSecValueData };
    let update = CFDictionary::<CFString, CFType>::from_slices(&[value], &[&data]);
    // SAFETY: both dictionaries map CFString keys to CFType values.
    let status = unsafe { SecItemUpdate(item.query(&[]).as_opaque(), update.as_opaque()) };
    if status != errSecItemNotFound {
        return checked("keychain.set", status);
    }
    let attributes = item.query(&[(value, &data)]);
    // SAFETY: the attributes map CFString keys to CFType values, and a null
    // result asks for none.
    let status = unsafe { SecItemAdd(attributes.as_opaque(), ptr::null_mut()) };
    checked("keychain.set", status)
}

/// Deleting an item that is not there succeeds.
fn delete(key: &str) -> Result<(), Error> {
    // SAFETY: the query maps CFString keys to CFType values.
    let status = unsafe { SecItemDelete(Item::new(key).query(&[]).as_opaque()) };
    if status == errSecItemNotFound {
        return Ok(());
    }
    checked("keychain.delete", status)
}

fn checked(call: &str, status: i32) -> Result<(), Error> {
    if status == errSecSuccess {
        return Ok(());
    }
    Err(failure(call, status))
}

fn failure(call: &str, status: i32) -> Error {
    Error::new(
        ErrorKind::Capability,
        format!("{call} failed with OSStatus {status}"),
        FAILURE_REMEDY,
    )
}
