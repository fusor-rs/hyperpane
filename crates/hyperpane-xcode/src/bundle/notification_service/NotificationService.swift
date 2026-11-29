import CryptoKit
import Security
import UniformTypeIdentifiers
import UserNotifications

/// Opens the title and body a notification's payload holds sealed under
/// `sealed`, and attaches the image whose URL it holds under `image`, before
/// iOS shows it. iOS hands it the notifications whose `aps` holds
/// `"mutable-content": 1`; what it can't open or download shows as it came.
class NotificationService: UNNotificationServiceExtension {
    private var contentHandler: ((UNNotificationContent) -> Void)?
    private var content: UNMutableNotificationContent?

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent else {
            contentHandler(request.content)
            return
        }
        unseal(content)
        guard let address = content.userInfo["image"] as? String, let url = URL(string: address)
        else {
            contentHandler(content)
            return
        }
        self.contentHandler = contentHandler
        self.content = content
        URLSession.shared.downloadTask(with: url) { location, response, _ in
            if let location, let image = attachment(location, url, response?.mimeType) {
                content.attachments = [image]
            }
            contentHandler(content)
        }.resume()
    }

    /// iOS calls this when the download outlasts the extension's time; the
    /// notification then shows without the image.
    override func serviceExtensionTimeWillExpire() {
        if let contentHandler, let content {
            contentHandler(content)
        }
    }
}

/// The downloaded file as an attachment. It moves first, because the system
/// deletes `location` when the download's handler returns; the URL's extension
/// or the response's MIME type tells iOS what kind of image it is.
func attachment(_ location: URL, _ url: URL, _ mimeType: String?) -> UNNotificationAttachment? {
    let name = url.pathExtension.isEmpty ? UUID().uuidString : "\(UUID().uuidString).\(url.pathExtension)"
    let file = FileManager.default.temporaryDirectory.appendingPathComponent(name)
    guard (try? FileManager.default.moveItem(at: location, to: file)) != nil else {
        return nil
    }
    let type = mimeType.flatMap { UTType(mimeType: $0)?.identifier }
    let options = type.map { [UNNotificationAttachmentOptionsTypeHintKey: $0] }
    return try? UNNotificationAttachment(identifier: "image", url: file, options: options)
}

/// Replaces the title and body with those `sealed` holds: in base64, the
/// nonce, ciphertext and tag of JSON `{"title", "body"}`, sealed with
/// AES-256-GCM under the key `push.sealingKey` made.
func unseal(_ content: UNMutableNotificationContent) {
    guard let sealed = content.userInfo["sealed"] as? String,
        let combined = Data(base64Encoded: sealed),
        let key = sealingKey(),
        let box = try? AES.GCM.SealedBox(combined: combined),
        let opened = try? AES.GCM.open(box, using: key),
        let words = try? JSONSerialization.jsonObject(with: opened) as? [String: Any]
    else {
        return
    }
    if let title = words["title"] as? String {
        content.title = title
    }
    if let body = words["body"] as? String {
        content.body = body
    }
}

/// The key `push.sealingKey` keeps in the keychain group the extension shares
/// with its app (hyperpane-ios-std's keychain.rs names the item).
func sealingKey() -> SymmetricKey? {
    let query: [String: Any] = [
        kSecClass as String: kSecClassGenericPassword,
        kSecAttrService as String: "hyperpane.push",
        kSecAttrAccount as String: "sealing-key",
        kSecReturnData as String: true,
        kSecMatchLimit as String: kSecMatchLimitOne,
    ]
    var result: CFTypeRef?
    guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
        let data = result as? Data,
        let text = String(data: data, encoding: .utf8),
        let key = Data(base64Encoded: text)
    else {
        return nil
    }
    return SymmetricKey(data: key)
}
