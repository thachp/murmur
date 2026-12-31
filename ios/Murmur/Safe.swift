import Foundation
import Security

/// What Crowdhum keeps between runs, once there's a passphrase: one encrypted file,
/// and a secret in the phone's own safe without which the file is useless.
enum Safe {
    private static let query: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "murmur", kSecAttrAccount: "file"]
    private static let folder = URL.libraryDirectory.appending(path: "kept", directoryHint: .isDirectory)

    static let keep: Keep? = {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var f = folder, v = URLResourceValues()
        v.isExcludedFromBackup = true
        try? f.setResourceValues(v)
        guard let s = secret() else { return nil }
        return Keep(path: folder.appending(path: "murmur").path, secret: s)
    }()

    private static func secret() -> Data? {
        var found: CFTypeRef?
        let ask = query.merging([kSecReturnData: true]) { a, _ in a }
        if SecItemCopyMatching(ask as CFDictionary, &found) == errSecSuccess { return found as? Data }
        var new = Data(count: 32)
        guard new.withUnsafeMutableBytes({ SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }) == errSecSuccess else { return nil }
        // Never leaves this phone, not even in a backup.
        let add = query.merging([kSecValueData: new, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly]) { a, _ in a }
        return SecItemAdd(add as CFDictionary, nil) == errSecSuccess ? new : nil
    }
    /// Without the secret, any leftover of the file can never be read again.
    static func destroy() { SecItemDelete(query as CFDictionary) }
}
