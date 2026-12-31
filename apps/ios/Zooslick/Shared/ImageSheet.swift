import SwiftUI

/// The images of a message, one at a time. Pinch, double tap or the buttons zoom.
struct ImageSheet: View {
    @Environment(\.dismiss) private var dismiss
    let accountId: Int64
    let album: Album

    @State private var index: Int
    @StateObject private var zoomer = Zoomer()

    init(accountId: Int64, album: Album) {
        self.accountId = accountId
        self.album = album
        _index = State(initialValue: Int(album.index))
    }

    private var title: String { album.images[index].alt ?? "Image" }

    var body: some View {
        NavigationStack {
            TabView(selection: $index) {
                ForEach(Array(album.images.enumerated()), id: \.offset) { index, image in
                    ImagePage(accountId: accountId, image: image, index: index, zoomer: zoomer).tag(index)
                }
            }
            .tabViewStyle(.page(indexDisplayMode: .never))
            .ignoresSafeArea(edges: .horizontal)
            .onChange(of: index, initial: true) { zoomer.show(index) }
            .navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                if album.images.count > 1 {
                    ToolbarItem(placement: .cancellationAction) {
                        Text("\(index + 1) of \(album.images.count)").font(.footnote).monospacedDigit().fixedSize()
                    }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Done") { dismiss() }
                }
                ToolbarItemGroup(placement: .bottomBar) { buttons }
            }
        }
        .interactiveDismissDisabled(zoomer.isZoomed)
    }

    @ViewBuilder private var buttons: some View {
        if album.images.count > 1 {
            Button { withAnimation { index -= 1 } } label: { Icon("chevron-left", label: "Previous image") }
                .disabled(index == 0)
        }
        Spacer()
        Button { zoomer.zoom(by: 1 / 1.5) } label: { Icon("zoom-out", label: "Zoom out") }
            .disabled(!zoomer.isZoomed)
        Button { zoomer.zoom(by: 0) } label: { Icon("zoom-reset", label: "Fit to screen") }
            .disabled(!zoomer.isZoomed)
        Button { zoomer.zoom(by: 1.5) } label: { Icon("zoom-in", label: "Zoom in") }
        Spacer()
        if album.images.count > 1 {
            Button { withAnimation { index += 1 } } label: { Icon("chevron-right", label: "Next image") }
                .disabled(index == album.images.count - 1)
        }
    }
}

/// Lets the buttons reach the page that shows.
@MainActor
private final class Zoomer: ObservableObject {
    @Published private(set) var isZoomed = false
    private var index = 0
    private let views = NSMapTable<NSNumber, ZoomView>.strongToWeakObjects()

    func add(_ view: ZoomView, at index: Int) {
        views.setObject(view, forKey: index as NSNumber)
        view.onZoom = { [weak self, weak view] in
            guard let self, let view, index == self.index else { return }
            let isZoomed = view.zoomScale > view.minimumZoomScale * 1.01
            if isZoomed != self.isZoomed { self.isZoomed = isZoomed }
        }
    }

    func show(_ index: Int) {
        if index != self.index { view?.setZoomScale(1, animated: false) }
        self.index = index
        isZoomed = false
    }

    /// The scroll view keeps it between its limits.
    func zoom(by factor: CGFloat) {
        guard let view else { return }
        view.setZoomScale(view.zoomScale * factor, animated: true)
    }

    private var view: ZoomView? { views.object(forKey: index as NSNumber) }
}

private struct ImagePage: View {
    @EnvironmentObject private var app: AppModel
    let accountId: Int64
    let image: ContentImage
    let index: Int
    let zoomer: Zoomer

    @State private var loaded: UIImage?
    @State private var isBroken = false

    var body: some View {
        Group {
            if let picture = loaded ?? app.cachedImage(accountId: accountId, url: imageFullUrl(image: image)) {
                ZoomableImage(image: picture, label: image.alt ?? "Image", index: index, zoomer: zoomer)
            } else if isBroken {
                Icon("photo-off", size: 44, label: image.alt ?? "Image").foregroundStyle(.secondary)
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .task {
            loaded = await app.loadImage(accountId: accountId, url: imageFullUrl(image: image))
            isBroken = loaded == nil
        }
    }
}

private struct ZoomableImage: UIViewRepresentable {
    let image: UIImage
    let label: String
    let index: Int
    let zoomer: Zoomer

    func makeUIView(context: Context) -> ZoomView { ZoomView() }

    func updateUIView(_ view: ZoomView, context: Context) {
        view.picture.accessibilityLabel = label
        view.show(image)
        zoomer.add(view, at: index)
    }
}

/// While not zoomed it has nothing to scroll, so swipes turn the page or close the sheet.
final class ZoomView: UIScrollView, UIScrollViewDelegate {
    let picture = UIImageView()
    var onZoom: () -> Void = {}
    private var fitted = CGSize.zero

    init() {
        super.init(frame: .zero)
        delegate = self
        showsHorizontalScrollIndicator = false
        showsVerticalScrollIndicator = false
        contentInsetAdjustmentBehavior = .never
        picture.isAccessibilityElement = true
        picture.accessibilityTraits = .image
        addSubview(picture)
        let tap = UITapGestureRecognizer(target: self, action: #selector(doubleTap))
        tap.numberOfTapsRequired = 2
        addGestureRecognizer(tap)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) { fatalError("not from a file") }

    func show(_ image: UIImage) {
        guard picture.image !== image else { return }
        picture.image = image
        fitted = .zero
        setNeedsLayout()
    }

    override func layoutSubviews() {
        super.layoutSubviews()
        if fitted != bounds.size { fit() }
        // in the middle while there is room around it
        let x = max((bounds.width - contentSize.width) / 2, 0)
        let y = max((bounds.height - contentSize.height) / 2, 0)
        let inset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
        if contentInset != inset { contentInset = inset }
    }

    private func fit() {
        guard let size = picture.image?.size, size.width > 0, size.height > 0, bounds.width > 0, bounds.height > 0
        else { return }
        fitted = bounds.size
        zoomScale = 1
        let scale = min(bounds.width / size.width, bounds.height / size.height)
        picture.frame = CGRect(x: 0, y: 0, width: size.width * scale, height: size.height * scale)
        contentSize = picture.frame.size
        // enough to see each pixel of a large one
        maximumZoomScale = max(5, 2 / scale)
        onZoom()
    }

    @objc private func doubleTap(_ tap: UITapGestureRecognizer) {
        if zoomScale > 1 { return setZoomScale(1, animated: true) }
        let middle = tap.location(in: picture)
        let size = CGSize(width: bounds.width / 2.5, height: bounds.height / 2.5)
        let origin = CGPoint(x: middle.x - size.width / 2, y: middle.y - size.height / 2)
        zoom(to: CGRect(origin: origin, size: size), animated: true)
    }

    func viewForZooming(in scrollView: UIScrollView) -> UIView? { picture }

    func scrollViewDidZoom(_ scrollView: UIScrollView) {
        setNeedsLayout()
        onZoom()
    }
}
