import UIKit
import UniformTypeIdentifiers

final class ShareViewController: UIViewController {
    private var started = false
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard !started else { return }
        started = true
        let providers = (extensionContext?.inputItems as? [NSExtensionItem] ?? []).flatMap { $0.attachments ?? [] }
        guard let item = providers.first(where: { $0.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) || $0.hasItemConformingToTypeIdentifier(UTType.url.identifier) }) else {
            finish("Choose text or a link to share.")
            return
        }
        let type = item.hasItemConformingToTypeIdentifier(UTType.plainText.identifier) ? UTType.plainText : UTType.url
        item.loadItem(forTypeIdentifier: type.identifier, options: nil) { value, _ in
            let text = (value as? String) ?? (value as? URL)?.absoluteString
            guard let text, !text.isEmpty, text.utf8.count <= 262144,
                  let dir = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: "group.io.stickclip.app") else {
                self.finish("Cannot share this item. Choose up to 256 KiB of text.")
                return
            }
            if text.trimmingCharacters(in: .whitespacesAndNewlines).hasPrefix("stick-invite:v1:") {
                self.finish("Use an invitation in the pairing screen.")
                return
            }
            do {
                try Data(text.utf8).write(to: dir.appendingPathComponent("shared-text"), options: [.atomic, .completeFileProtection])
                self.finish("Open Stick to send this text to online devices.")
            } catch { self.finish("Cannot save the shared text.") }
        }
    }
    private func finish(_ message: String) {
        DispatchQueue.main.async {
            let alert = UIAlertController(title: "Stick", message: message, preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: "Done", style: .default) { _ in
                self.extensionContext?.completeRequest(returningItems: nil)
            })
            self.present(alert, animated: true)
        }
    }
}
