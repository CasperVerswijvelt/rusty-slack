// Makes the demo's clips beside this file: a video with a tone, its still frame, a short
// portrait video with its own, and a voice clip (syllable-like tones, no real speech). Prints the voice clip's waveform samples for
// `demo/clips.rs`. The mp3 is generated in Rust. macOS only:
//   swift crates/core/src/demo/clips/make-clips.swift crates/core/src/demo/clips
import AVFoundation
import AppKit

let out = URL(fileURLWithPath: CommandLine.arguments[1])
let (width, height, fps, videoSeconds, voiceSeconds) = (640, 360, 20, 10, 9)
let rate = 22050.0

func check(_ ok: Bool, _ what: String) {
    if !ok { fatalError(what) }
}

func fresh(_ name: String) -> URL {
    let url = out.appendingPathComponent(name)
    try? FileManager.default.removeItem(at: url)
    return url
}

/// One second of mono samples per buffer, `wave` giving -1 to 1 at a time in seconds.
func sound(second: Int, _ wave: (Double) -> Double) -> CMSampleBuffer {
    let n = Int(rate)
    let pcm = (0..<n).map { i in
        Int16(max(-1, min(1, wave(Double(second) + Double(i) / rate))) * 32767)
    }
    var format: CMAudioFormatDescription?
    var desc = AudioStreamBasicDescription(
        mSampleRate: rate, mFormatID: kAudioFormatLinearPCM,
        mFormatFlags: kAudioFormatFlagIsSignedInteger | kAudioFormatFlagIsPacked,
        mBytesPerPacket: 2, mFramesPerPacket: 1, mBytesPerFrame: 2, mChannelsPerFrame: 1,
        mBitsPerChannel: 16, mReserved: 0)
    CMAudioFormatDescriptionCreate(
        allocator: nil, asbd: &desc, layoutSize: 0, layout: nil, magicCookieSize: 0,
        magicCookie: nil, extensions: nil, formatDescriptionOut: &format)
    var block: CMBlockBuffer?
    CMBlockBufferCreateWithMemoryBlock(
        allocator: nil, memoryBlock: nil, blockLength: n * 2, blockAllocator: nil,
        customBlockSource: nil, offsetToData: 0, dataLength: n * 2,
        flags: kCMBlockBufferAssureMemoryNowFlag, blockBufferOut: &block)
    pcm.withUnsafeBytes {
        _ = CMBlockBufferReplaceDataBytes(
            with: $0.baseAddress!, blockBuffer: block!, offsetIntoDestination: 0,
            dataLength: n * 2)
    }
    var sample: CMSampleBuffer?
    CMAudioSampleBufferCreateReadyWithPacketDescriptions(
        allocator: nil, dataBuffer: block!, formatDescription: format!, sampleCount: n,
        presentationTimeStamp: CMTime(value: CMTimeValue(second * n), timescale: CMTimeScale(rate)),
        packetDescriptions: nil, sampleBufferOut: &sample)
    return sample!
}

func audioInput(bitRate: Int) -> AVAssetWriterInput {
    AVAssetWriterInput(
        mediaType: .audio,
        outputSettings: [
            AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: rate,
            AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: bitRate,
        ])
}

func finish(_ writer: AVAssetWriter) {
    let done = DispatchSemaphore(value: 0)
    writer.finishWriting { done.signal() }
    done.wait()
    check(writer.status == .completed, "\(String(describing: writer.error))")
}

/// A runner crossing a track, with a bar that fills as the clip plays.
func draw(_ c: CGContext, at t: Double) {
    let (w, h) = (Double(width), Double(height))
    let part = t / Double(videoSeconds)
    func fill(_ r: Double, _ g: Double, _ b: Double, _ rect: CGRect) {
        c.setFillColor(red: r, green: g, blue: b, alpha: 1)
        c.fill(rect)
    }
    fill(0.10, 0.14, 0.22, CGRect(x: 0, y: 0, width: w, height: h))
    fill(0.17, 0.24, 0.36, CGRect(x: 0, y: 0, width: w, height: 110))
    for lane in 0..<3 {
        fill(0.36, 0.45, 0.60, CGRect(x: 0, y: 28 + Double(lane) * 32, width: w, height: 3))
    }
    let x = 50 + part * (w - 100)
    let y = 130 + 70 * abs(sin(t * .pi * 1.5))
    c.setFillColor(red: 0.95, green: 0.72, blue: 0.24, alpha: 1)
    c.fillEllipse(in: CGRect(x: x - 26, y: y - 26, width: 52, height: 52))
    for i in 0..<5 {
        let bar = 30 + 40 * (0.5 + 0.5 * sin(t * 2 + Double(i)))
        fill(0.30, 0.66, 0.60, CGRect(x: 60 + Double(i) * 34, y: 250, width: 22, height: bar))
    }
    fill(0.86, 0.89, 0.94, CGRect(x: 0, y: h - 8, width: w * part, height: 8))
}

func context(
    _ data: UnsafeMutableRawPointer?, _ rowBytes: Int, _ width: Int = width,
    _ height: Int = height
) -> CGContext {
    CGContext(
        data: data, width: width, height: height, bitsPerComponent: 8, bytesPerRow: rowBytes,
        space: CGColorSpace(name: CGColorSpace.sRGB)!,
        bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
            | CGBitmapInfo.byteOrder32Little.rawValue)!
}

func makeVideo() throws {
    let writer = try AVAssetWriter(outputURL: fresh("bench-run.mp4"), fileType: .mp4)
    let video = AVAssetWriterInput(
        mediaType: .video,
        outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: width,
            AVVideoHeightKey: height,
            // The frames are drawn in sRGB: untagged, a decoder takes them for BT.709 and shows
            // them lighter than the poster.
            AVVideoColorPropertiesKey: [
                AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey: AVVideoTransferFunction_IEC_sRGB,
                AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
            ],
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: 40_000, AVVideoMaxKeyFrameIntervalKey: fps * 2,
            ],
        ])
    let pixels = AVAssetWriterInputPixelBufferAdaptor(
        assetWriterInput: video,
        sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String: width, kCVPixelBufferHeightKey as String: height,
        ])
    let audio = audioInput(bitRate: 16_000)
    writer.add(video)
    writer.add(audio)
    check(writer.startWriting(), "start")
    writer.startSession(atSourceTime: .zero)
    let group = DispatchGroup()
    var (frame, second) = (0, 0)
    group.enter()
    video.requestMediaDataWhenReady(on: DispatchQueue(label: "video")) {
        while video.isReadyForMoreMediaData {
            if frame == fps * videoSeconds {
                video.markAsFinished()
                return group.leave()
            }
            var buffer: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, pixels.pixelBufferPool!, &buffer)
            CVPixelBufferLockBaseAddress(buffer!, [])
            draw(
                context(
                    CVPixelBufferGetBaseAddress(buffer!), CVPixelBufferGetBytesPerRow(buffer!)),
                at: Double(frame) / Double(fps))
            CVPixelBufferUnlockBaseAddress(buffer!, [])
            let at = CMTime(value: CMTimeValue(frame), timescale: CMTimeScale(fps))
            check(pixels.append(buffer!, withPresentationTime: at), "frame")
            frame += 1
        }
    }
    group.enter()
    audio.requestMediaDataWhenReady(on: DispatchQueue(label: "audio")) {
        while audio.isReadyForMoreMediaData {
            if second == videoSeconds {
                audio.markAsFinished()
                return group.leave()
            }
            // A quiet rising tone, one step per second.
            let tone = sound(second: second) { t in
                0.08 * sin(2 * .pi * (220 + 22 * floor(t)) * t)
            }
            check(audio.append(tone), "tone")
            second += 1
        }
    }
    group.wait()
    finish(writer)
}

func makePoster() throws {
    let c = context(nil, width * 4)
    draw(c, at: 3.2)
    let jpeg = NSBitmapImageRep(cgImage: c.makeImage()!)
        .representation(using: .jpeg, properties: [.compressionFactor: 0.6])!
    try jpeg.write(to: fresh("bench-run.jpg"))
}

let (tall, high, tallSeconds) = (270, 480, 4)

/// A ball falling down a phone's picture, with no sound.
func drawPortrait(_ c: CGContext, at t: Double) {
    let part = t / Double(tallSeconds)
    c.setFillColor(red: 0.16, green: 0.20, blue: 0.18, alpha: 1)
    c.fill(CGRect(x: 0, y: 0, width: tall, height: high))
    c.setFillColor(red: 0.30, green: 0.66, blue: 0.60, alpha: 1)
    c.fill(CGRect(x: 40, y: 60, width: tall - 80, height: 24))
    c.setFillColor(red: 0.95, green: 0.72, blue: 0.24, alpha: 1)
    c.fillEllipse(in: CGRect(x: 105, y: 390 - part * 300, width: 60, height: 60))
}

func makePortrait() throws {
    let writer = try AVAssetWriter(outputURL: fresh("reseat.mp4"), fileType: .mp4)
    let video = AVAssetWriterInput(
        mediaType: .video,
        outputSettings: [
            AVVideoCodecKey: AVVideoCodecType.h264, AVVideoWidthKey: tall,
            AVVideoHeightKey: high,
            AVVideoColorPropertiesKey: [
                AVVideoColorPrimariesKey: AVVideoColorPrimaries_ITU_R_709_2,
                AVVideoTransferFunctionKey: AVVideoTransferFunction_IEC_sRGB,
                AVVideoYCbCrMatrixKey: AVVideoYCbCrMatrix_ITU_R_709_2,
            ],
            AVVideoCompressionPropertiesKey: [
                AVVideoAverageBitRateKey: 30_000, AVVideoMaxKeyFrameIntervalKey: fps * 2,
            ],
        ])
    let pixels = AVAssetWriterInputPixelBufferAdaptor(
        assetWriterInput: video,
        sourcePixelBufferAttributes: [
            kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
            kCVPixelBufferWidthKey as String: tall, kCVPixelBufferHeightKey as String: high,
        ])
    writer.add(video)
    check(writer.startWriting(), "start")
    writer.startSession(atSourceTime: .zero)
    let done = DispatchSemaphore(value: 0)
    var frame = 0
    video.requestMediaDataWhenReady(on: DispatchQueue(label: "portrait")) {
        while video.isReadyForMoreMediaData {
            if frame == fps * tallSeconds {
                video.markAsFinished()
                done.signal()
                return
            }
            var buffer: CVPixelBuffer?
            CVPixelBufferPoolCreatePixelBuffer(nil, pixels.pixelBufferPool!, &buffer)
            CVPixelBufferLockBaseAddress(buffer!, [])
            drawPortrait(
                context(
                    CVPixelBufferGetBaseAddress(buffer!), CVPixelBufferGetBytesPerRow(buffer!),
                    tall, high),
                at: Double(frame) / Double(fps))
            CVPixelBufferUnlockBaseAddress(buffer!, [])
            let at = CMTime(value: CMTimeValue(frame), timescale: CMTimeScale(fps))
            check(pixels.append(buffer!, withPresentationTime: at), "frame")
            frame += 1
        }
    }
    done.wait()
    finish(writer)
    let c = context(nil, tall * 4, tall, high)
    drawPortrait(c, at: 1)
    let jpeg = NSBitmapImageRep(cgImage: c.makeImage()!)
        .representation(using: .jpeg, properties: [.compressionFactor: 0.6])!
    try jpeg.write(to: fresh("reseat.jpg"))
}

/// Loudness of the voice clip at `t`: syllables of different lengths with pauses between phrases.
func loudness(_ t: Double) -> Double {
    if t.truncatingRemainder(dividingBy: 3.1) > 2.6 || t < 0.2 { return 0 }
    let syllable = pow(abs(sin(t * .pi * 2.3)), 1.5)
    return syllable * (0.55 + 0.45 * sin(t * 1.7) * cos(t * 0.6))
}

func makeVoice() throws {
    let writer = try AVAssetWriter(outputURL: fresh("voice.m4a"), fileType: .m4a)
    let audio = audioInput(bitRate: 24_000)
    writer.add(audio)
    check(writer.startWriting(), "start")
    writer.startSession(atSourceTime: .zero)
    let done = DispatchSemaphore(value: 0)
    var second = 0
    audio.requestMediaDataWhenReady(on: DispatchQueue(label: "voice")) {
        while audio.isReadyForMoreMediaData {
            if second == voiceSeconds {
                audio.markAsFinished()
                done.signal()
                return
            }
            let voice = sound(second: second) { t in
                let phase = 2 * .pi * 140 * t + 3 * sin(t * 2.1)
                let hum = sin(phase) + 0.5 * sin(2 * phase) + 0.3 * sin(5 * phase)
                return 0.2 * loudness(t) * hum
            }
            check(audio.append(voice), "voice")
            second += 1
        }
    }
    done.wait()
    finish(writer)
    let samples = (0..<100).map { i in
        let from = Double(i) * Double(voiceSeconds) / 100
        let peak = (0..<20).map { loudness(from + Double($0) * 0.0045) }.max()!
        return Int(peak * 100)
    }
    print(samples.map(String.init).joined(separator: ", "))
}

try makeVideo()
try makePoster()
try makePortrait()
try makeVoice()
