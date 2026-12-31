import ImageIO
import SwiftUI

/// Decodes all pictures of an animation, which `UIImage` alone does not.
func decodeImage(_ data: Data) -> UIImage? {
    guard let source = CGImageSourceCreateWithData(data as CFData, nil), CGImageSourceGetCount(source) > 1,
          !UIAccessibility.isReduceMotionEnabled
    else { return UIImage(data: data) }
    let count = CGImageSourceGetCount(source)
    var frames: [UIImage] = []
    var delays: [Double] = []
    var bytes = 0
    for index in 0..<count {
        guard let frame = CGImageSourceCreateImageAtIndex(source, index, nil) else { continue }
        bytes += frame.bytesPerRow * frame.height
        // ponytail: a long animation stops being one; decode while it plays if people miss that
        if bytes > 80 << 20 { return UIImage(data: data) }
        frames.append(UIImage(cgImage: frame))
        delays.append(delay(source, index))
    }
    guard frames.count > 1 else { return UIImage(data: data) }
    // UIKit gives every picture the same time, so slow ones are repeated
    let total = delays.reduce(0, +)
    let step = max(delays.min() ?? 0.1, total / 400)
    let repeated = zip(frames, delays).flatMap { frame, delay in
        Array(repeating: frame, count: max(Int((delay / step).rounded()), 1))
    }
    return UIImage.animatedImage(with: repeated, duration: total)
}

private func delay(_ source: CGImageSource, _ index: Int) -> Double {
    let all = CGImageSourceCopyPropertiesAtIndex(source, index, nil) as? [CFString: Any] ?? [:]
    let kinds: [(CFString, CFString, CFString)] = [
        (kCGImagePropertyGIFDictionary, kCGImagePropertyGIFUnclampedDelayTime, kCGImagePropertyGIFDelayTime),
        (kCGImagePropertyPNGDictionary, kCGImagePropertyAPNGUnclampedDelayTime, kCGImagePropertyAPNGDelayTime),
        (kCGImagePropertyWebPDictionary, kCGImagePropertyWebPUnclampedDelayTime, kCGImagePropertyWebPDelayTime),
    ]
    for (kind, unclamped, clamped) in kinds {
        if let values = all[kind] as? [CFString: Any],
           let delay = (values[unclamped] ?? values[clamped]) as? Double {
            // browsers do the same with animations that give no time
            return delay < 0.011 ? 0.1 : delay
        }
    }
    return 0.1
}

/// Shows a picture that can move.
struct PictureView: View {
    let image: UIImage
    var contentMode: ContentMode = .fill

    var body: some View {
        if image.images != nil {
            AnimatedPicture(image: image, contentMode: contentMode)
                // or a button around it gets no taps
                .allowsHitTesting(false)
        } else {
            Image(uiImage: image).resizable().aspectRatio(contentMode: contentMode)
        }
    }
}

private struct AnimatedPicture: UIViewRepresentable {
    let image: UIImage
    let contentMode: ContentMode

    func makeUIView(context: Context) -> UIImageView {
        let view = UIImageView()
        view.clipsToBounds = true
        return view
    }

    func updateUIView(_ view: UIImageView, context: Context) {
        view.contentMode = contentMode == .fill ? .scaleAspectFill : .scaleAspectFit
        if view.image !== image {
            view.image = image
        }
    }

    func sizeThatFits(_ proposal: ProposedViewSize, uiView: UIImageView, context: Context) -> CGSize? {
        let size = image.size
        guard size.width > 0, size.height > 0 else { return nil }
        let width = proposal.width ?? size.width
        let height = proposal.height ?? size.height
        guard width.isFinite, height.isFinite else { return size }
        if contentMode == .fill { return CGSize(width: width, height: height) }
        let scale = min(width / size.width, height / size.height)
        return CGSize(width: size.width * scale, height: size.height * scale)
    }
}
