use hyperpane_core::{
    Error, ErrorKind,
    bridge::{self, NativeCall},
};
use objc2_core_foundation::{CFBoolean, CFData, CFDictionary, CFRetained, CFString, CFType};
use objc2_foundation::{NSData, NSDataBase64EncodingOptions};
use objc2_security::{
    SecItemAdd, SecItemCopyMatching, SecItemDelete, SecItemUpdate, SecRandomCopyBytes,
    errSecItemNotFound, errSecSuccess, kSecAttrAccessible,
    kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly, kSecAttrAccount, kSecAttrService, kSecClass,
    kSecClassGenericPassword, kSecMatchLimit, kSecMatchLimitOne, kSecRandomDefault, kSecReturnData,
    kSecValueData,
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
/// The item of the key sealed notifications open with, apart from the
/// page's: the notification service extension reads it by these names
/// (`bundle/notification_service/NotificationService.swift` in
/// hyperpane-xcode).
const SEALING_SERVICE: &str = "hyperpane.push";
const SEALING_ACCOUNT: &str = "sealing-key";
const SEALING_KEY_BYTES: usize = 32;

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

    fn sealing() -> Self {
        Self {
            service: CFString::from_str(SEALING_SERVICE),
            account: CFString::from_str(SEALING_ACCOUNT),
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
    read(&Item::new(key), "keychain.get")
}

/// The text `item` holds, read for the call `call`.
fn read(item: &Item, call: &str) -> Result<Option<String>, Error> {
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let return_data = unsafe { kSecReturnData };
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let match_limit = unsafe { kSecMatchLimit };
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let one = unsafe { kSecMatchLimitOne };
    let query = item.query(&[(return_data, CFBoolean::new(true)), (match_limit, one)]);
    let mut result: *const CFType = ptr::null();
    // SAFETY: the query maps CFString keys to CFType values, and `result` is a
    // valid place for the one item's data.
    let status = unsafe { SecItemCopyMatching(query.as_opaque(), &mut result) };
    if status == errSecItemNotFound {
        return Ok(None);
    }
    checked(call, status)?;
    let not_text = || {
        Error::new(
            ErrorKind::Capability,
            format!("the keychain item {} does not hold text", item.account),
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

/// The key the notification service extension opens sealed notifications
/// with, made once: 32 random bytes, in base64. It is readable after the
/// phone's first unlock, as notifications arrive while it is locked, and
/// never leaves the phone.
pub(crate) fn sealing_key() -> Result<String, Error> {
    let item = Item::sealing();
    if let Some(key) = read(&item, "push.sealingKey")? {
        return Ok(key);
    }
    let mut bytes = [0_u8; SEALING_KEY_BYTES];
    let start = NonNull::from(&mut bytes).cast();
    // SAFETY: `start` points at SEALING_KEY_BYTES writable bytes.
    let status = unsafe { SecRandomCopyBytes(kSecRandomDefault, SEALING_KEY_BYTES, start) };
    checked("push.sealingKey", status)?;
    let key = NSData::with_bytes(&bytes)
        .base64EncodedStringWithOptions(NSDataBase64EncodingOptions::empty())
        .to_string();
    let data = CFData::from_bytes(key.as_bytes());
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let value = unsafe { kSecValueData };
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let accessible = unsafe { kSecAttrAccessible };
    // SAFETY: Security exports its constants as immutable CFStrings for the process's life.
    let after_first_unlock = unsafe { kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly };
    let attributes = item.query(&[(value, &data), (accessible, after_first_unlock)]);
    // SAFETY: the attributes map CFString keys to CFType values, and a null
    // result asks for none.
    let status = unsafe { SecItemAdd(attributes.as_opaque(), ptr::null_mut()) };
    checked("push.sealingKey", status)?;
    Ok(key)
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
