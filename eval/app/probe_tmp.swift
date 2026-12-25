// TEMPORARY (never merge): records the system audio with its own ScreenCaptureKit stream and the
// loopback side of the output device, next to the app, to see where sound gets lost.
// Usage: probe <device name> <sck.raw> <device.raw> <stop file>
import AVFoundation
import CoreAudio
import Foundation
import ScreenCaptureKit

func say(_ s: String) { print(s); fflush(stdout) }

final class Raw {
    let handle: FileHandle
    init(_ path: String) {
        FileManager.default.createFile(atPath: path, contents: nil)
        handle = FileHandle(forWritingAtPath: path)!
    }
    let queue = DispatchQueue(label: "writer")
    func write(_ mono: [Float]) {
        queue.async { mono.withUnsafeBytes { self.handle.write(Data($0)) } }
    }
}

final class Out: NSObject, SCStreamOutput, SCStreamDelegate {
    let raw: Raw
    var frames = 0, callbacks = 0, gaps = 0
    var next = CMTime.invalid
    init(_ raw: Raw) { self.raw = raw }
    func stream(_ stream: SCStream, didStopWithError error: Error) { say("sck: stopped with \(error)") }
    func stream(_ stream: SCStream, didOutputSampleBuffer buffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .audio else { return }
        callbacks += 1
        let n = CMSampleBufferGetNumSamples(buffer)
        let pts = CMSampleBufferGetPresentationTimeStamp(buffer)
        if next.isValid {
            let gap = CMTimeGetSeconds(CMTimeSubtract(pts, next))
            if abs(gap) > 0.002 {
                gaps += 1
                if gaps <= 20 { say(String(format: "sck: gap of %.4f s at %.2f s", gap, Double(frames) / 48000)) }
            }
        }
        next = CMTimeAdd(pts, CMTime(value: CMTimeValue(n), timescale: 48000))
        frames += n
        try? buffer.withAudioBufferList { list, _ in
            var mono = [Float](repeating: 0, count: n)
            for b in list {
                let ch = Int(max(1, b.mNumberChannels))
                let p = b.mData!.assumingMemoryBound(to: Float.self)
                let count = min(n, Int(b.mDataByteSize) / 4 / ch)
                for i in 0..<count { mono[i] += p[i * ch] / Float(list.count) }
            }
            raw.write(mono)
        }
    }
}

func device(named name: String) -> AudioDeviceID? {
    var address = AudioObjectPropertyAddress(mSelector: kAudioHardwarePropertyDevices,
                                             mScope: kAudioObjectPropertyScopeGlobal,
                                             mElement: kAudioObjectPropertyElementMain)
    var size: UInt32 = 0
    AudioObjectGetPropertyDataSize(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size)
    var ids = [AudioDeviceID](repeating: 0, count: Int(size) / MemoryLayout<AudioDeviceID>.size)
    AudioObjectGetPropertyData(AudioObjectID(kAudioObjectSystemObject), &address, 0, nil, &size, &ids)
    for id in ids {
        var nameAddress = AudioObjectPropertyAddress(mSelector: kAudioObjectPropertyName,
                                                     mScope: kAudioObjectPropertyScopeGlobal,
                                                     mElement: kAudioObjectPropertyElementMain)
        var value: Unmanaged<CFString>?
        var valueSize = UInt32(MemoryLayout<Unmanaged<CFString>?>.size)
        if AudioObjectGetPropertyData(id, &nameAddress, 0, nil, &valueSize, &value) == noErr,
           let found = value?.takeRetainedValue() as String?, found == name { return id }
    }
    return nil
}

let args = CommandLine.arguments
let sckRaw = Raw(args[2]), deviceRaw = Raw(args[3])

// The device's input side: BlackHole gives back what was played into it.
var proc: AudioDeviceIOProcID?
var deviceCallbacks = 0, deviceFrames = 0
if let id = device(named: args[1]) {
    let ioQueue = DispatchQueue(label: "io", qos: .userInteractive)
    let status = AudioDeviceCreateIOProcIDWithBlock(&proc, id, ioQueue) { _, input, _, _, _ in
        let list = UnsafeMutableAudioBufferListPointer(UnsafeMutablePointer(mutating: input))
        guard let b = list.first, let data = b.mData else { return }
        let ch = Int(max(1, b.mNumberChannels))
        let n = Int(b.mDataByteSize) / 4 / ch
        let p = data.assumingMemoryBound(to: Float.self)
        var mono = [Float](repeating: 0, count: n)
        for i in 0..<n { mono[i] = p[i * ch] }
        deviceCallbacks += 1
        deviceFrames += n
        deviceRaw.write(mono)
    }
    var rate: Float64 = 0
    var size = UInt32(MemoryLayout<Float64>.size)
    var address = AudioObjectPropertyAddress(mSelector: kAudioDevicePropertyNominalSampleRate,
                                             mScope: kAudioObjectPropertyScopeGlobal,
                                             mElement: kAudioObjectPropertyElementMain)
    AudioObjectGetPropertyData(id, &address, 0, nil, &size, &rate)
    let started = AudioDeviceStart(id, proc)
    say("device: id \(id), rate \(rate), create \(status), start \(started)")
} else {
    say("device: \(args[1]) not found")
}

let out = Out(sckRaw)
var stream: SCStream?
Task {
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        let filter = SCContentFilter(display: content.displays[0], excludingWindows: [])
        let config = SCStreamConfiguration()
        config.width = 2
        config.height = 2
        config.capturesAudio = true
        config.sampleRate = 48000
        config.channelCount = 2
        let s = SCStream(filter: filter, configuration: config, delegate: out)
        try s.addStreamOutput(out, type: .audio, sampleHandlerQueue: DispatchQueue(label: "sck", qos: .userInteractive))
        try s.addStreamOutput(out, type: .screen, sampleHandlerQueue: DispatchQueue(label: "screen"))
        try await s.startCapture()
        stream = s
        say("ready")
    } catch {
        say("sck: failed to start: \(error)")
        say("ready")
    }
}
while !FileManager.default.fileExists(atPath: args[4]) { usleep(100_000) }
if let s = stream {
    let done = DispatchSemaphore(value: 0)
    s.stopCapture { _ in done.signal() }
    _ = done.wait(timeout: .now() + 10)
}
sckRaw.queue.sync {}
deviceRaw.queue.sync {}
say("sck: \(out.callbacks) callbacks, \(out.frames) frames, \(out.gaps) gaps; device: \(deviceCallbacks) callbacks, \(deviceFrames) frames")
exit(0)
