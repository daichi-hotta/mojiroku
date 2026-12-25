// TEMPORARY (never merge): lose the sound on purpose, try one remedy inside the same process, and
// say whether the sound comes back. Usage: heal <remedy> <noise.wav>
import AVFoundation
import CoreAudio
import Foundation
import ScreenCaptureKit

setvbuf(stdout, nil, _IOLBF, 0)
let remedy = CommandLine.arguments[1], noise = CommandLine.arguments[2]
func now() -> Double { CMTimeGetSeconds(CMClockGetTime(CMClockGetHostTimeClock())) }

final class Out: NSObject, SCStreamOutput, SCStreamDelegate {
    var blocks: [(at: Double, frames: Int, zeros: Int, rate: Double)] = []
    let lock = NSLock()
    func stream(_ s: SCStream, didStopWithError error: Error) { print("  stopped: \(error)") }
    func stream(_ s: SCStream, didOutputSampleBuffer b: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio else { return }
        let n = CMSampleBufferGetNumSamples(b)
        let rate = b.formatDescription?.audioStreamBasicDescription?.mSampleRate ?? 48000
        var zeros = 0
        try? b.withAudioBufferList { list, _ in
            guard let first = list.first, let data = first.mData else { return }
            let ch = Int(max(1, first.mNumberChannels))
            let p = data.assumingMemoryBound(to: Float.self)
            for i in 0..<min(n, Int(first.mDataByteSize) / 4 / ch) where p[i * ch] == 0 { zeros += 1 }
        }
        lock.lock()
        blocks.append((CMTimeGetSeconds(CMSampleBufferGetPresentationTimeStamp(b)), n, zeros, rate))
        lock.unlock()
    }
    func share(_ from: Double, _ to: Double) -> String {
        lock.lock(); defer { lock.unlock() }
        let part = blocks.filter { $0.at >= from && $0.at < to }
        let frames = part.reduce(0) { $0 + $1.frames }
        return frames == 0 ? "no blocks" : "\(part.reduce(0) { $0 + $1.zeros } * 100 / frames)%"
    }
    func firstSound(after t: Double) -> Double? {
        lock.lock(); defer { lock.unlock() }
        return blocks.first { $0.at >= t && $0.zeros * 2 < $0.frames }?.at
    }
}

func config(_ change: (SCStreamConfiguration) -> Void = { _ in }) -> SCStreamConfiguration {
    let c = SCStreamConfiguration()
    c.width = 2; c.height = 2
    c.capturesAudio = true
    c.sampleRate = 48000
    c.channelCount = 2
    c.excludesCurrentProcessAudio = remedy != "second, both with own sound"
    change(c)
    return c
}

func open(_ filter: SCContentFilter, _ c: SCStreamConfiguration) async throws -> (SCStream, Out) {
    let out = Out()
    let s = SCStream(filter: filter, configuration: c, delegate: out)
    try s.addStreamOutput(out, type: .audio, sampleHandlerQueue: DispatchQueue(label: "a", qos: .userInteractive))
    try s.addStreamOutput(out, type: .screen, sampleHandlerQueue: DispatchQueue(label: "v"))
    try await s.startCapture()
    return (s, out)
}

/// Keep the default input running, as the app's microphone recording does.
func openMicrophone() {
    var id = AudioDeviceID(0)
    var size = UInt32(MemoryLayout<AudioDeviceID>.size)
    var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDefaultInputDevice,
                                             mScope: kAudioObjectPropertyScopeGlobal,
                                             mElement: kAudioObjectPropertyElementMain)
    AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &id)
    var proc: AudioDeviceIOProcID?
    let made = AudioDeviceCreateIOProcIDWithBlock(&proc, id, DispatchQueue(label: "mic", qos: .userInteractive)) { _, _, _, _, _ in }
    print("  microphone \(id): \(made) \(AudioDeviceStart(id, proc))")
}

func sleep(_ secs: Double) async { try? await Task.sleep(nanoseconds: UInt64(secs * 1e9)) }

Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let filter = SCContentFilter(display: content.displays[0], excludingWindows: [])
        let (a, outA) = try await open(filter, config())
        if remedy.contains("mic") { openMicrophone() }
        let player = Process()
        player.executableURL = URL(fileURLWithPath: "/usr/bin/afplay")
        player.arguments = [noise]
        try player.run()
        await sleep(3)
        kill(player.processIdentifier, SIGSTOP)
        usleep(100_000)
        kill(player.processIdentifier, SIGCONT)
        await sleep(remedy.contains("soon") ? 0.6 : 2)
        let t = now()
        let damaged = outA.share(t - (remedy.contains("soon") ? 0.4 : 1.2), t - 0.1)
        var outB: Out?
        var keep: [SCStream] = [a]
        switch remedy {
        case "none": break
        case "second", "second, both with own sound", "second soon", "second, mic", "second soon, mic":
            let (s, o) = try await open(filter, config()); keep.append(s); outB = o
        case "second, first stopped", "second soon, first stopped, mic":
            let (s, o) = try await open(filter, config()); keep.append(s); outB = o
            try await a.stopCapture()
        case "second at 44.1 kHz":
            let (s, o) = try await open(filter, config { $0.sampleRate = 44100 }); keep.append(s); outB = o
        case "second in mono":
            let (s, o) = try await open(filter, config { $0.channelCount = 1 }); keep.append(s); outB = o
        case "second with own sound":
            let (s, o) = try await open(filter, config { $0.excludesCurrentProcessAudio = false }); keep.append(s); outB = o
        case "second without one app":
            let other = content.applications.first { $0.bundleIdentifier != Bundle.main.bundleIdentifier }
            print("  left out: \(other?.bundleIdentifier ?? "-")")
            let f = SCContentFilter(display: content.displays[0], excludingApplications: other.map { [$0] } ?? [], exceptingWindows: [])
            let (s, o) = try await open(f, config()); keep.append(s); outB = o
        case "stop, then a new stream":
            try await a.stopCapture()
            let (s, o) = try await open(filter, config()); keep.append(s); outB = o
        case "stop and start the same":
            try await a.stopCapture()
            try await a.startCapture()
        case "update the filter":
            try await a.updateContentFilter(SCContentFilter(display: content.displays[0], excludingWindows: []))
        case "sound off and on":
            try await a.updateConfiguration(config { $0.capturesAudio = false })
            try await a.updateConfiguration(config())
        case "own sound in and out":
            try await a.updateConfiguration(config { $0.excludesCurrentProcessAudio = false })
            try await a.updateConfiguration(config())
        case "rate up and down":
            try await a.updateConfiguration(config { $0.sampleRate = 44100 })
            try await a.updateConfiguration(config())
        default: print("unknown remedy"); exit(2)
        }
        let took = now() - t
        await sleep(3)
        let end = now()
        let watch = outB ?? outA
        let sound = watch.firstSound(after: t).map { String(format: "%.2f s", $0 - t) } ?? "never"
        print("DIAG \(remedy) | before: \(damaged) zeros | call took \(String(format: "%.2f", took)) s, sound again after \(sound)"
              + " | then: old \(outA.share(end - 1.5, end)), new \(outB?.share(end - 1.5, end) ?? "-") zeros")
        player.terminate()
        for s in keep { try? await s.stopCapture() }
        exit(0)
    } catch {
        print("DIAG \(remedy) | failed: \(error)")
        exit(1)
    }
}
RunLoop.main.run()
