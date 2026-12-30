import Foundation

/// Where the app keeps things. The share extension reads the database too.
enum Storage {
    static var database: URL {
        let files = FileManager.default
        let folder = files.containerURL(forSecurityApplicationGroupIdentifier: KeychainStore.appGroup)
            ?? URL.applicationSupportDirectory.appendingPathComponent("Zooslack", isDirectory: true)
        try? files.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder.appendingPathComponent("zooslack.sqlite")
    }

    static var images: URL {
        let folder = URL.cachesDirectory.appendingPathComponent("ZooslackImages", isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }
}

func describeError(_ error: Error) -> String {
    if let ffi = error as? FfiError {
        switch ffi {
        case .Core(let message): return message
        case .Cancelled: return "Cancelled."
        case .Internal(let message): return "Internal error: \(message)"
        }
    }
    return error.localizedDescription
}
