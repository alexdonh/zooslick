import Foundation
import Security

/// Keychain-backed SecretStore using App Group `group.com.zooslack.app` when entitled,
/// falling back cleanly on simulator-unsigned builds while keeping secrets out of SQLite/logs.
final class KeychainStore: SecretStoreCallback, @unchecked Sendable {
    static let appGroup = "group.com.zooslack.app"
    private let service: String
    private let accessGroup: String?
    private let lock = NSLock()

    init(service: String = "com.zooslack.app.secrets", accessGroup: String? = KeychainStore.appGroup) {
        self.service = service
        self.accessGroup = accessGroup
    }

    func get(key: String) throws -> Data? {
        lock.lock()
        defer { lock.unlock() }

        let (status, data) = readKeychain(key: key, useGroup: accessGroup != nil)
        if status == errSecSuccess {
            return data
        }
        if status == errSecItemNotFound {
            return nil
        }
        if status == errSecMissingEntitlement {
            let (fallbackStatus, fallbackData) = readKeychain(key: key, useGroup: false)
            if fallbackStatus == errSecSuccess {
                return fallbackData
            }
            if fallbackStatus == errSecItemNotFound {
                return nil
            }
            #if targetEnvironment(simulator)
            if fallbackStatus == errSecMissingEntitlement {
                return readSimulatorFallback(key: key)
            }
            #endif
            throw FfiError.Core(message: "Keychain read failed (\(fallbackStatus)).")
        }
        throw FfiError.Core(message: "Keychain read failed (\(status)).")
    }

    func set(key: String, value: Data) throws {
        lock.lock()
        defer { lock.unlock() }

        let status = writeKeychain(key: key, value: value, useGroup: accessGroup != nil)
        if status == errSecSuccess {
            return
        }
        if status == errSecMissingEntitlement {
            let fallbackStatus = writeKeychain(key: key, value: value, useGroup: false)
            if fallbackStatus == errSecSuccess {
                return
            }
            #if targetEnvironment(simulator)
            if fallbackStatus == errSecMissingEntitlement {
                try writeSimulatorFallback(key: key, value: value)
                return
            }
            #endif
            throw FfiError.Core(message: "Keychain write failed (\(fallbackStatus)).")
        }
        throw FfiError.Core(message: "Keychain write failed (\(status)).")
    }

    func delete(key: String) throws {
        lock.lock()
        defer { lock.unlock() }

        let status = deleteKeychain(key: key, useGroup: accessGroup != nil)
        if status == errSecSuccess || status == errSecItemNotFound {
            return
        }
        if status == errSecMissingEntitlement {
            let fallbackStatus = deleteKeychain(key: key, useGroup: false)
            if fallbackStatus == errSecSuccess || fallbackStatus == errSecItemNotFound {
                return
            }
            #if targetEnvironment(simulator)
            if fallbackStatus == errSecMissingEntitlement {
                deleteSimulatorFallback(key: key)
                return
            }
            #endif
            throw FfiError.Core(message: "Keychain delete failed (\(fallbackStatus)).")
        }
        throw FfiError.Core(message: "Keychain delete failed (\(status)).")
    }

    private func baseQuery(key: String, useGroup: Bool) -> [String: Any] {
        var q: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: key,
        ]
        if useGroup, let group = accessGroup {
            q[kSecAttrAccessGroup as String] = group
        }
        return q
    }

    private func readKeychain(key: String, useGroup: Bool) -> (OSStatus, Data?) {
        var query = baseQuery(key: key, useGroup: useGroup)
        query[kSecReturnData as String] = kCFBooleanTrue
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        let status = SecItemCopyMatching(query as CFDictionary, &item)
        return (status, item as? Data)
    }

    private func writeKeychain(key: String, value: Data, useGroup: Bool) -> OSStatus {
        let query = baseQuery(key: key, useGroup: useGroup)
        let attrs: [String: Any] = [
            kSecValueData as String: value,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlock,
        ]
        let updateStatus = SecItemUpdate(query as CFDictionary, attrs as CFDictionary)
        if updateStatus == errSecSuccess {
            return errSecSuccess
        }
        if updateStatus == errSecItemNotFound {
            var add = query
            add[kSecValueData as String] = value
            add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlock
            return SecItemAdd(add as CFDictionary, nil)
        }
        return updateStatus
    }

    private func deleteKeychain(key: String, useGroup: Bool) -> OSStatus {
        let query = baseQuery(key: key, useGroup: useGroup)
        return SecItemDelete(query as CFDictionary)
    }

    #if targetEnvironment(simulator)
    private var simulatorStoreURL: URL {
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let dir = base.appendingPathComponent("ZooslackSimulatorSecrets", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir.appendingPathComponent("\(service).plist")
    }

    private func readSimulatorFallback(key: String) -> Data? {
        guard let raw = try? Data(contentsOf: simulatorStoreURL),
              let dict = try? PropertyListSerialization.propertyList(from: raw, format: nil) as? [String: Data]
        else { return nil }
        return dict[key]
    }

    private func writeSimulatorFallback(key: String, value: Data) throws {
        var dict: [String: Data] = [:]
        if let raw = try? Data(contentsOf: simulatorStoreURL),
           let existing = try? PropertyListSerialization.propertyList(from: raw, format: nil) as? [String: Data] {
            dict = existing
        }
        dict[key] = value
        let encoded = try PropertyListSerialization.data(fromPropertyList: dict, format: .binary, options: 0)
        try encoded.write(to: simulatorStoreURL, options: [.atomic, .completeFileProtection])
    }

    private func deleteSimulatorFallback(key: String) {
        guard let raw = try? Data(contentsOf: simulatorStoreURL),
              var dict = try? PropertyListSerialization.propertyList(from: raw, format: nil) as? [String: Data]
        else { return }
        dict.removeValue(forKey: key)
        if let encoded = try? PropertyListSerialization.data(fromPropertyList: dict, format: .binary, options: 0) {
            try? encoded.write(to: simulatorStoreURL, options: [.atomic, .completeFileProtection])
        }
    }
    #endif
}
