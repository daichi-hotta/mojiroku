// Probe: print the level of the ScreenCaptureKit system audio and of the default input,
// every 500 ms, for N seconds.  swiftc -O -parse-as-library levels.swift -o levels
import AVFoundation
import CoreMedia
import Foundation
import ScreenCaptureKit

final class Meter: @unchecked Sendable {
    private let lock = NSLock()
    private var sum: Double = 0
    private var count: Int = 0
    func add(_ samples: UnsafeBufferPointer<Float>) {
        var s = 0.0
        for x in samples { s += Double(x) * Double(x) }
        lock.lock(); sum += s; count += samples.count; lock.unlock()
    }
    func take() -> String {
        lock.lock(); defer { sum = 0; count = 0; lock.unlock() }
        guard count > 0 else { return "  none" }
        let ms = sum / Double(count)
        return String(format: "%6.1f", 10 * log10(max(ms, 1e-12)))
    }
}

final class Output: NSObject, SCStreamOutput {
    let meter: Meter
    init(_ meter: Meter) { self.meter = meter }
    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio else { return }
        try? buffer.withAudioBufferList { list, _ in
            for b in list {
                guard let data = b.mData else { continue }
                let n = Int(b.mDataByteSize) / MemoryLayout<Float>.size
                meter.add(UnsafeBufferPointer(start: data.assumingMemoryBound(to: Float.self), count: n))
            }
        }
    }
}

@main
struct Levels {
    static func main() async throws {
        let seconds = Double(CommandLine.arguments.dropFirst().first ?? "30") ?? 30
        let system = Meter(), mic = Meter()

        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: false)
        guard let display = content.displays.first else { print("no display"); exit(2) }
        let filter = SCContentFilter(display: display, excludingWindows: [])
        let config = SCStreamConfiguration()
        config.width = 2; config.height = 2
        config.capturesAudio = true
        config.sampleRate = 48000; config.channelCount = 1
        config.excludesCurrentProcessAudio = true
        let stream = SCStream(filter: filter, configuration: config, delegate: nil)
        let output = Output(system)
        try stream.addStreamOutput(output, type: .screen, sampleHandlerQueue: .global())
        try stream.addStreamOutput(output, type: .audio, sampleHandlerQueue: .global())
        try await stream.startCapture()

        let engine = AVAudioEngine()
        let input = engine.inputNode
        input.installTap(onBus: 0, bufferSize: 4800, format: input.outputFormat(forBus: 0)) { buf, _ in
            if let ch = buf.floatChannelData { mic.add(UnsafeBufferPointer(start: ch[0], count: Int(buf.frameLength))) }
        }
        try engine.start()

        print("   t  system  mic (dBFS)")
        let start = Date()
        while Date().timeIntervalSince(start) < seconds {
            try await Task.sleep(nanoseconds: 500_000_000)
            print(String(format: "%4.1f ", Date().timeIntervalSince(start)), system.take(), mic.take())
            fflush(stdout)
        }
        engine.stop()
        try await stream.stopCapture()
    }
}
