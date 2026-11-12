import UniformTypeIdentifiers
import UserNotifications

/// Attaches the image whose URL a notification's payload holds under `image`
/// before iOS shows it. iOS hands it the notifications whose `aps` holds
/// `"mutable-content": 1`; without an image, or when the download fails, the
/// notification shows as it came.
class NotificationService: UNNotificationServiceExtension {
    private var contentHandler: ((UNNotificationContent) -> Void)?
    private var content: UNMutableNotificationContent?

    override func didReceive(
        _ request: UNNotificationRequest,
        withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void
    ) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent,
            let address = content.userInfo["image"] as? String,
            let url = URL(string: address)
        else {
            contentHandler(request.content)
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
