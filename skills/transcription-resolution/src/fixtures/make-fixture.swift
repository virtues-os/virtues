import AVFoundation
// Writes synthetic audio (two tones and noise) the way the recorder does,
// copies the file before the writer closes (unfinished.m4a), then closes it (good.m4a).
let secs = Double(CommandLine.arguments[1])!
let out = URL(fileURLWithPath: CommandLine.arguments[2])
let unfinished = URL(fileURLWithPath: CommandLine.arguments[3])
let settings: [String: Any] = [
  AVFormatIDKey: Int(kAudioFormatMPEG4AAC), AVSampleRateKey: 16000.0,
  AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 24000,
]
try? FileManager.default.removeItem(at: out)
try? FileManager.default.removeItem(at: unfinished)
var file: AVAudioFile? = try AVAudioFile(forWriting: out, settings: settings, commonFormat: .pcmFormatFloat32, interleaved: false)
let fmt = file!.processingFormat
var seed: UInt32 = 12345
var t = 0
let total = Int(secs * 16000)
while t < total {
  let n = min(1600, total - t)
  let buf = AVAudioPCMBuffer(pcmFormat: fmt, frameCapacity: AVAudioFrameCount(n))!
  buf.frameLength = AVAudioFrameCount(n)
  let p = buf.floatChannelData![0]
  for i in 0..<n {
    let x = Double(t + i) / 16000.0
    seed = seed &* 1664525 &+ 1013904223
    let noise = (Double(seed >> 8) / Double(1 << 24) - 0.5) * 0.1
    let gate = Int(x * 2) % 3 == 2 ? 0.0 : 1.0   // some silence between bursts
    p[i] = Float(gate * (0.3 * sin(2 * .pi * 440 * x) + 0.2 * sin(2 * .pi * (700 + 300 * x) * x) + noise))
  }
  try file!.write(from: buf)
  t += n
}
try FileManager.default.copyItem(at: out, to: unfinished)
file = nil
