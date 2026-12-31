import SwiftUI
import UIKit

/// Design tokens matching PLAN section 7.2 across light and dark appearances.
enum ZooslickTheme {
    static let sidebarColorOptions: [(id: String, name: String, hex: String)] = [
        ("aubergine", "Aubergine", "#3F0E40"),
        ("midnight", "Midnight", "#19171D"),
        ("ocean", "Ocean", "#143A52"),
        ("forest", "Forest", "#163B2B"),
        ("slate", "Slate", "#28323C"),
        ("crimson", "Crimson", "#4A1525"),
        ("indigo", "Indigo", "#232552"),
        ("espresso", "Espresso", "#3A2618"),
    ]

    static func sidebarBackground(_ scheme: ColorScheme, customHex: String? = nil) -> Color {
        if let hex = customHex, !hex.isEmpty {
            return Color(hex: hex)
        }
        return scheme == .dark ? Color(hex: "#19171D") : Color(hex: "#3F0E40")
    }

    static func contentBackground(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#1A1D21") : Color(hex: "#FFFFFF")
    }

    static func secondaryBackground(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#222529") : Color(hex: "#F8F8F8")
    }

    static func textPrimary(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#D1D2D3") : Color(hex: "#1D1C1D")
    }

    static func textMuted(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#ABABAD") : Color(hex: "#616061")
    }

    static func border(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#35373B") : Color(hex: "#DDDDDD")
    }

    static func accent(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#1D9BD1") : Color(hex: "#1264A3")
    }

    static let badge = Color(hex: "#E01E5A")

    /// The badge colour as text: the badge itself is too dark to read on a dark background.
    static func danger(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#F2738F") : badge
    }

    /// On top of `accent`, where white is not readable in the dark.
    static func onAccent(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#1A1D21") : .white
    }

    static func mentionHighlight(_ scheme: ColorScheme) -> Color {
        // darker than on the desktop: links on it have to stay readable
        scheme == .dark ? Color(hex: "#3A3115") : Color(hex: "#FCF4DA")
    }

    /// A name in a message, on a tint of `accent`.
    static func mentionText(_ scheme: ColorScheme) -> Color {
        scheme == .dark ? Color(hex: "#5CB9E9") : accent(scheme)
    }

    static let avatarSize: CGFloat = 36
    static let compactAvatarSize: CGFloat = 28
    static let cornerRadius: CGFloat = 6
    static let spacing: CGFloat = 4
}

extension Color {
    init(hex: String) {
        let cleaned = hex.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "#", with: "")
        var rgb: UInt64 = 0
        Scanner(string: cleaned).scanHexInt64(&rgb)
        let r, g, b: Double
        if cleaned.count == 3 {
            r = Double((rgb >> 8) & 0xF) / 15.0
            g = Double((rgb >> 4) & 0xF) / 15.0
            b = Double(rgb & 0xF) / 15.0
        } else {
            r = Double((rgb >> 16) & 0xFF) / 255.0
            g = Double((rgb >> 8) & 0xFF) / 255.0
            b = Double(rgb & 0xFF) / 255.0
        }
        self.init(red: r, green: g, blue: b)
    }
}
