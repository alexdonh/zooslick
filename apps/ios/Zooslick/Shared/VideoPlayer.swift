import AVKit

/// Shows a downloaded video in the player of the system, which has the speeds and all other
/// controls. False if it is no video, or of a kind that iOS cannot play.
@MainActor
func playVideo(_ file: URL) async -> Bool {
    let asset = AVURLAsset(url: file)
    guard let (isPlayable, tracks) = try? await (asset.load(.isPlayable), asset.loadTracks(withMediaType: .video)),
          isPlayable, !tracks.isEmpty,
          let scene = UIApplication.shared.connectedScenes.first(where: { $0.activationState == .foregroundActive }),
          var top = (scene as? UIWindowScene)?.keyWindow?.rootViewController
    else { return false }
    while let next = top.presentedViewController, !next.isBeingDismissed { top = next }
    // or the switch for silence takes the sound away
    try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
    let player = AVPlayer(playerItem: AVPlayerItem(asset: asset))
    let controller = AVPlayerViewController()
    controller.player = player
    top.present(controller, animated: true) { player.play() }
    return true
}
