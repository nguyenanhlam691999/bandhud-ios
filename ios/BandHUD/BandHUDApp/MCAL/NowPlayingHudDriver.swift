import AVFoundation
import Foundation
import MediaPlayer
import UIKit

/// AUTOSAR BSW MCAL (iOS) — Apple Media Service (AMS) Realtime Music-Screen HUD Driver.
/// Publishes live navigation PDUs to `MPNowPlayingInfoCenter` with a 360x360 CoreGraphics AMOLED card
/// so Xiaomi Smart Band 10's built-in Music screen displays real-time turn-by-turn directions.
/// Also handles wrist remote buttons (`MPRemoteCommandCenter`) and optional Vietnamese TTS voice prompts.
final class NowPlayingHudDriver {
    private let audioEngine = AVAudioEngine()
    private let playerNode = AVAudioPlayerNode()
    private let speechSynthesizer = AVSpeechSynthesizer()
    private var isEngineConfigured = false
    private var isSilentLoopRunning = false
    private var remoteCommandsRegistered = false

    private(set) var isSessionActive: Bool = false
    private(set) var lastWristCommand: String?
    private(set) var txCount: Int = 0

    var onWristPlayPause: (() -> Void)?
    var onWristNext: (() -> Void)?
    var onWristPrevious: (() -> Void)?
    var onWristStop: (() -> Void)?
    var onLog: ((String, String) -> Void)?

    func isOtherMusicPlaying() -> Bool {
        AVAudioSession.sharedInstance().isOtherAudioPlaying
    }

    func updateHudFrame(
        pdu: HudFramePdu,
        config: HudConfigSignal,
        isPaused: Bool
    ) -> Bool {
        if config.yieldWhenMusicPlaying && isOtherMusicPlaying() {
            if isSessionActive {
                stopSession(yieldedToMusic: true)
            }
            return false
        }

        configureAudioSessionIfNeeded(keepAliveSilentAudio: config.silentAudioKeepalive)
        registerRemoteCommandsIfNeeded()

        let artworkImage = HudCardRenderer.renderMusicHudCard(
            pdu: pdu,
            preset: config.layoutPreset,
            highContrast: config.highContrastOled
        )
        let artwork = MPMediaItemArtwork(boundsSize: artworkImage.size) { _ in artworkImage }

        let progressPct: Double = {
            if pdu.progressPercent >= 0 && pdu.progressPercent <= 100 {
                return Double(pdu.progressPercent)
            }
            if pdu.distanceMeters > 0 && pdu.distanceMeters <= 1000 {
                return Double(max(0, min(100, (1000 - pdu.distanceMeters) / 10)))
            }
            return 0
        }()

        var info: [String: Any] = [
            MPMediaItemPropertyTitle: pdu.musicTitle,
            MPMediaItemPropertyArtist: pdu.musicArtist,
            MPMediaItemPropertyAlbumTitle: pdu.musicAlbum,
            MPMediaItemPropertyArtwork: artwork,
            MPMediaItemPropertyPlaybackDuration: 100.0,
            MPNowPlayingInfoPropertyElapsedPlaybackTime: progressPct,
            // Playback rate 0.0 keeps progress bar aligned with route progress without drifting
            MPNowPlayingInfoPropertyPlaybackRate: isPaused ? 0.0 : 0.0001
        ]
        if #available(iOS 10.0, *) {
            info[MPNowPlayingInfoPropertyMediaType] = MPNowPlayingInfoMediaType.audio.rawValue
            info[MPNowPlayingInfoPropertyIsLiveStream] = false
        }

        MPNowPlayingInfoCenter.default().nowPlayingInfo = info
        if #available(iOS 13.0, *) {
            MPNowPlayingInfoCenter.default().playbackState = isPaused ? .paused : .playing
        }

        let wasActive = isSessionActive
        isSessionActive = true
        txCount += 1
        if !wasActive {
            onLog?("AMS_HUD_ON", "Bật HUD màn hình Nhạc (AMS): \(pdu.musicTitle) | \(pdu.musicArtist)")
        }
        return true
    }

    func speakVietnamese(_ text: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        if speechSynthesizer.isSpeaking {
            speechSynthesizer.stopSpeaking(at: .immediate)
        }
        let utterance = AVSpeechUtterance(string: trimmed)
        utterance.voice = AVSpeechSynthesisVoice(language: "vi-VN")
        utterance.rate = AVSpeechUtteranceDefaultSpeechRate * 1.05
        speechSynthesizer.speak(utterance)
    }

    func stopSession(yieldedToMusic: Bool = false) {
        let wasActive = isSessionActive
        isSessionActive = false
        stopSilentLoop()
        if speechSynthesizer.isSpeaking {
            speechSynthesizer.stopSpeaking(at: .immediate)
        }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = nil
        if #available(iOS 13.0, *) {
            MPNowPlayingInfoCenter.default().playbackState = .stopped
        }
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
        if wasActive {
            onLog?(
                "AMS_HUD_OFF",
                yieldedToMusic
                    ? "Tạm nhường Apple Media Service vì đang có nhạc phát"
                    : "Đã tắt HUD màn hình Nhạc (trả quyền điều khiển nhạc)"
            )
        }
    }

    // MARK: - Private Audio Keep-Alive (Personal iOS Background AMS Ownership)

    private func configureAudioSessionIfNeeded(keepAliveSilentAudio: Bool) {
        let session = AVAudioSession.sharedInstance()
        do {
            // .playback + .mixWithOthers allows Google Maps voice guidance to coexist while keeping AMS alive
            let options: AVAudioSession.CategoryOptions = [.mixWithOthers, .duckOthers]
            try session.setCategory(.playback, mode: .spokenAudio, options: options)
            try session.setActive(true)
        } catch {
            onLog?("AUDIO_ERR", "AVAudioSession lỗi: \(error.localizedDescription)")
        }
        if keepAliveSilentAudio {
            startSilentLoopIfNeeded()
        } else {
            stopSilentLoop()
        }
    }

    private func startSilentLoopIfNeeded() {
        guard !isSilentLoopRunning else { return }
        let format = AVAudioFormat(standardFormatWithSampleRate: 8000, channels: 1)!
        guard let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 8000) else { return }
        buffer.frameLength = 8000
        if let channel = buffer.floatChannelData?[0] {
            for i in 0..<8000 {
                channel[i] = 0.0
            }
        }
        if !isEngineConfigured {
            audioEngine.attach(playerNode)
            audioEngine.connect(playerNode, to: audioEngine.mainMixerNode, format: format)
            audioEngine.mainMixerNode.outputVolume = 0.0
            isEngineConfigured = true
        }
        do {
            if !audioEngine.isRunning {
                try audioEngine.start()
            }
            playerNode.scheduleBuffer(buffer, at: nil, options: .loops)
            playerNode.play()
            isSilentLoopRunning = true
        } catch {
            onLog?("SILENT_ERR", "Không bật được silent audio keep-alive: \(error.localizedDescription)")
        }
    }

    private func stopSilentLoop() {
        guard isSilentLoopRunning else { return }
        playerNode.stop()
        audioEngine.stop()
        isSilentLoopRunning = false
    }

    private func registerRemoteCommandsIfNeeded() {
        guard !remoteCommandsRegistered else { return }
        remoteCommandsRegistered = true
        let center = MPRemoteCommandCenter.shared()

        center.playCommand.isEnabled = true
        center.playCommand.addTarget { [weak self] _ in
            self?.lastWristCommand = "Play · Làm mới HUD"
            self?.onLog?("WRIST_BTN", "Nhấn Play từ cổ tay Mi Band")
            self?.onWristPlayPause?()
            return .success
        }

        center.pauseCommand.isEnabled = true
        center.pauseCommand.addTarget { [weak self] _ in
            self?.lastWristCommand = "Pause · Làm mới HUD"
            self?.onLog?("WRIST_BTN", "Nhấn Pause từ cổ tay Mi Band")
            self?.onWristPlayPause?()
            return .success
        }

        center.togglePlayPauseCommand.isEnabled = true
        center.togglePlayPauseCommand.addTarget { [weak self] _ in
            self?.lastWristCommand = "Play/Pause · Làm mới HUD"
            self?.onWristPlayPause?()
            return .success
        }

        center.nextTrackCommand.isEnabled = true
        center.nextTrackCommand.addTarget { [weak self] _ in
            self?.lastWristCommand = "Next · Đổi bố cục HUD"
            self?.onLog?("WRIST_BTN", "Nhấn Next từ cổ tay Mi Band")
            self?.onWristNext?()
            return .success
        }

        center.previousTrackCommand.isEnabled = true
        center.previousTrackCommand.addTarget { [weak self] _ in
            self?.lastWristCommand = "Prev · Nhắc lại ngã rẽ"
            self?.onLog?("WRIST_BTN", "Nhấn Previous từ cổ tay Mi Band")
            self?.onWristPrevious?()
            return .success
        }

        center.stopCommand.isEnabled = true
        center.stopCommand.addTarget { [weak self] _ in
            self?.lastWristCommand = "Stop · Tắt HUD Nhạc"
            self?.onLog?("WRIST_BTN", "Nhấn Stop từ cổ tay Mi Band")
            self?.onWristStop?()
            return .success
        }
    }
}
