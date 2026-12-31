import Foundation
import LocalAuthentication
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
    static func destroy() { SecItemDelete(query as CFDictionary); dropKey() }

    // MARK: Unlocking with the phone's own lock
    // The core only knows passphrases. So we make up a long one nobody ever sees, and the phone's safe
    // gives it back only after Face ID, Touch ID or the phone's passcode.

    private static let unlock: [CFString: Any] = [kSecClass: kSecClassGenericPassword, kSecAttrService: "murmur", kSecAttrAccount: "unlock"]
    enum Answer { case key(String), no, /// The safe doesn't have it any more, as when the phone's passcode was turned off.
        gone }

    /// What this phone unlocks with, or nil if it has no passcode.
    static var phoneLock: String? {
        let c = LAContext()
        guard c.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else { return nil }
        guard c.canEvaluatePolicy(.deviceOwnerAuthenticationWithBiometrics, error: nil) else { return "your passcode" }
        return switch c.biometryType { case .faceID: "Face ID"; case .touchID: "Touch ID"; default: "your passcode" }
    }
    /// Whether there's a key, without asking for it.
    static var hasKey: Bool {
        let c = LAContext()
        c.interactionNotAllowed = true
        let s = SecItemCopyMatching(unlock.merging([kSecUseAuthenticationContext: c, kSecReturnData: true]) { a, _ in a } as CFDictionary, nil)
        return s == errSecSuccess || s == errSecInteractionNotAllowed
    }
    /// Makes a new key and reads it back the way unlocking will, so nobody locks themselves out.
    static func newKey() async -> String? {
        var new = Data(count: 32)
        guard new.withUnsafeMutableBytes({ SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }) == errSecSuccess,
              // Gone for good if the phone's passcode is turned off, and never in a backup.
              let rule = SecAccessControlCreateWithFlags(nil, kSecAttrAccessibleWhenPasscodeSetThisDeviceOnly, .userPresence, nil) else { return nil }
        dropKey()
        let text = new.map { String(format: "%02x", $0) }.joined()
        guard SecItemAdd(unlock.merging([kSecValueData: Data(text.utf8), kSecAttrAccessControl: rule]) { a, _ in a } as CFDictionary, nil) == errSecSuccess else { return nil }
        if case .key(let k) = await key("Lock Crowdhum"), k == text { return k }
        dropKey()
        return nil
    }
    static func key(_ why: String) async -> Answer {
        guard hasKey else { return .gone }
        let c = LAContext()
        guard (try? await c.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: why)) == true else { return .no }
        var found: CFTypeRef?
        let s = SecItemCopyMatching(unlock.merging([kSecReturnData: true, kSecUseAuthenticationContext: c]) { a, _ in a } as CFDictionary, &found)
        if s == errSecSuccess, let d = found as? Data, let k = String(data: d, encoding: .utf8) { return .key(k) }
        return s == errSecItemNotFound ? .gone : .no
    }
    static func dropKey() { SecItemDelete(unlock as CFDictionary) }
}
