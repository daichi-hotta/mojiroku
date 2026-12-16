// Temporary probe for Issue #175: what a GitHub-hosted macOS runner allows.
import AVFoundation
import CoreGraphics
import Foundation
import ScreenCaptureKit

func log(_ s: String) { print(s); fflush(stdout) }

func wait(_ seconds: Double, _ body: (@escaping () -> Void) -> Void) -> Bool {
    let sem = DispatchSemaphore(value: 0)
    body { sem.signal() }
    let deadline = Date().addingTimeInterval(seconds)
    while Date() < deadline {
        if sem.wait(timeout: .now()) == .success { return true }
        RunLoop.main.run(until: Date().addingTimeInterval(0.05))
    }
    return false
}

// 0 notDetermined, 1 restricted, 2 denied, 3 authorized
log("mic authorizationStatus: \(AVCaptureDevice.authorizationStatus(for: .audio).rawValue)")
if !wait(10, { done in AVCaptureDevice.requestAccess(for: .audio) { ok in log("mic requestAccess: \(ok)"); done() } }) {
    log("mic requestAccess: timed out")
}
let devices = AVCaptureDevice.DiscoverySession(
    deviceTypes: [.microphone, .external], mediaType: .audio, position: .unspecified
).devices
log("audio inputs: \(devices.map { $0.localizedName })")

let engine = AVAudioEngine()
let input = engine.inputNode
let format = input.outputFormat(forBus: 0)
log("default input format: \(format)")
var peak: Float = 0
var frames = 0
if format.channelCount > 0 {
    input.installTap(onBus: 0, bufferSize: 4096, format: format) { buffer, _ in
        guard let data = buffer.floatChannelData else { return }
        for i in 0..<Int(buffer.frameLength) { peak = max(peak, abs(data[0][i])) }
        frames += Int(buffer.frameLength)
    }
    do {
        try engine.start()
        let player = Process()
        player.executableURL = URL(fileURLWithPath: "/usr/bin/afplay")
        player.arguments = ["/System/Library/Sounds/Glass.aiff"]
        try player.run()
        RunLoop.main.run(until: Date().addingTimeInterval(3))
        engine.stop()
        log("recorded frames: \(frames), peak: \(peak)")
    } catch {
        log("engine start failed: \(error)")
    }
}

log("CGPreflightScreenCaptureAccess: \(CGPreflightScreenCaptureAccess())")
if !wait(15, { done in
    SCShareableContent.getExcludingDesktopWindows(false, onScreenWindowsOnly: true) { content, error in
        if let error { log("SCShareableContent error: \(error)") }
        if let content { log("SCShareableContent displays: \(content.displays.count), apps: \(content.applications.count)") }
        done()
    }
}) { log("SCShareableContent: timed out") }
