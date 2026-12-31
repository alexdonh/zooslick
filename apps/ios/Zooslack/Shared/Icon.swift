import SwiftUI

/// A Tabler icon from `Icons.xcassets`, which grows with the text. `scripts/icons.py` adds new ones.
/// Without a label it is only decoration.
struct Icon: View {
    private let name: String
    private let label: String?
    @ScaledMetric private var size: CGFloat

    init(_ name: String, size: CGFloat = 22, label: String? = nil) {
        assert(UIImage(named: "tabler-\(name)") != nil, "no icon \(name)")
        self.name = name
        self.label = label
        _size = ScaledMetric(wrappedValue: size)
    }

    var body: some View {
        image.resizable().scaledToFit().frame(width: size, height: size)
    }

    private var image: Image {
        if let label { Image("tabler-\(name)", label: Text(label)) } else { Image(decorative: "tabler-\(name)") }
    }
}

extension Label where Title == Text, Icon == Image {
    init(_ title: String, icon: String) {
        assert(UIImage(named: "tabler-\(icon)") != nil, "no icon \(icon)")
        // a decorative image would hide the whole item of a menu from VoiceOver
        self.init(title, image: "tabler-\(icon)")
    }
}

extension ContentUnavailableView where Label == SwiftUI.Label<Text, Image>, Description == Text?, Actions == EmptyView {
    init(_ title: String, icon: String, description: Text? = nil) {
        self.init { SwiftUI.Label(title, icon: icon) } description: { description }
    }
}
