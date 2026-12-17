// First Light — a 16-second cue for Ignis. No samples or third-party sounds.
import AVFoundation
import Foundation

let rate = 48000.0
let duration = 16.0
let count = Int(duration * rate)
let tau = Double.pi * 2
var left = [Double](repeating: 0, count: count)
var right = left
var seed: UInt64 = 794136
func noise() -> Double {
  seed = seed &* 6_364_136_223_846_793_005 &+ 1
  return Double(seed >> 32) / 2_147_483_648 - 1
}
func shape(_ t: Double, _ attack: Double) -> Double {
  let x = min(1, max(0, t / attack))
  return x * x * (3 - 2 * x)
}
func note(
  _ key: Int, _ start: Double, _ length: Double, _ level: Double, _ pan: Double, bell: Bool = false
) {
  let f = 440 * pow(2, Double(key - 69) / 12)
  let offset = Int(start * rate)
  let l = level * sqrt((1 - pan) * 0.5)
  let r = level * sqrt((1 + pan) * 0.5)
  for i in offset..<min(count, offset + Int(rate * length)) {
    let t = Double(i - offset) / rate
    let p = tau * f * t
    let x: Double
    if bell {
      let fundamental = sin(p + 0.13 * sin(2.003 * p) * exp(-5 * t))
      let partials = 0.27 * sin(p * 2.005) * exp(-2 * t) + 0.11 * sin(p * 4.012) * exp(-7 * t)
      x = (fundamental + partials) * shape(t, 0.009) * exp(-1.65 * t) * shape(length - t, 0.35)
    } else {
      let body = sin(p) + 0.42 * sin(p * 1.0021) + 0.26 * sin(p * 2.0005) + 0.08 * sin(p * 3.001)
      x = body * shape(t, 0.88) * shape(length - t, 1.35) * (0.9 + 0.1 * cos(1.8 * t))
    }
    left[i] += l * x
    right[i] += r * x
  }
}
// Stereo air, with a gust ahead of the reveal.
var wind = [0.0, 0.0]
var low = wind
for i in 0..<count {
  let t = Double(i) / rate
  let gust = 0.16 + 0.07 * sin(t * 2.23) + 0.34 * exp(-pow((t - 7.65) / 0.91, 2))
  for ch in 0...1 {
    wind[ch] += 0.088 * (noise() - wind[ch])
    low[ch] += 0.013 * (wind[ch] - low[ch])
  }
  left[i] = (wind[0] - low[0]) * gust
  right[i] = (wind[1] - low[1]) * gust
}
// D minor add9, Bb major 7, F add9, Csus2, D minor.
let pads = [
  [38, 45, 53, 64], [34, 41, 50, 57], [29, 41, 48, 55, 57], [36, 43, 50, 55], [38, 45, 53, 64],
]
let starts = [0.0, 3.9, 7.8, 10.8, 12.85]
for (bar, keys) in pads.enumerated() {
  for (j, key) in keys.enumerated() {
    let length = [5.2, 5.2, 4.2, 3.45, 3.1][bar]
    note(
      key, starts[bar], length, [0.29, 0.16, 0.103, 0.068, 0.06][j],
      [0, -0.24, 0.42, -0.61, 0.72][j])
  }
}
let melody: [(Double, Int, Double)] = [
  (0.06, 69, 0.35), (0.55, 76, 0.23), (1.3, 77, 0.24), (3.5, 72, 0.14),
  (4.0, 69, 0.33), (5.25, 65, 0.25), (6.5, 72, 0.21), (7.0, 74, 0.18),
  (8, 81, 0.39), (8.5, 79, 0.22), (9.25, 76, 0.21), (10, 72, 0.21),
  (11, 67, 0.22), (11.75, 74, 0.16), (13, 69, 0.30), (13.5, 76, 0.24), (14.25, 77, 0.30),
]
for (index, event) in melody.enumerated() {
  note(event.1, event.0, 3.7, event.2, index % 2 == 0 ? -0.20 : 0.26, bell: true)
}
for start in [0.0, 4, 6, 7, 8, 10, 11, 13] {
  let a = start == 8 ? 0.60 : 0.27
  let base = Int(start * rate)
  for i in base..<base + Int(rate) {
    let t = Double(i - base) / rate
    let body = sin(tau * (55 * t + 1.2 * (1 - exp(-42 * t))))
    let beat = a * body * shape(t, 0.006) * exp(-6.8 * t) * shape(1 - t, 0.1)
    left[i] += beat
    right[i] += beat
  }
}
// Crossed echoes and a diffuse tail.
for (ms, gain) in [(375, 0.16), (503, 0.12), (37, 0.095), (59, 0.075), (89, 0.062), (129, 0.06)] {
  let delay = ms * 48
  for i in delay..<count {
    left[i] += right[i - delay] * gain
    right[i] += left[i - delay] * gain
  }
}
var peak = 0.0
for i in 0..<count {
  let fade = shape(Double(i) / rate, 0.032) * shape(Double(count - i) / rate, 1.2)
  left[i] = tanh(left[i] * 1.55) * fade
  right[i] = tanh(right[i] * 1.55) * fade
  peak = max(peak, abs(left[i]), abs(right[i]))
}
let dir = URL(fileURLWithPath: FileManager.default.currentDirectoryPath).appendingPathComponent(
  "artifacts/marketing")
try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
let format = AVAudioFormat(standardFormatWithSampleRate: rate, channels: 2)!
let buffer = AVAudioPCMBuffer(pcmFormat: format, frameCapacity: AVAudioFrameCount(count))!
buffer.frameLength = buffer.frameCapacity
for i in 0..<count {
  buffer.floatChannelData![0][i] = Float(left[i] * 0.84 / peak)
  buffer.floatChannelData![1][i] = Float(right[i] * 0.84 / peak)
}
func writeCue() throws {
  let output = try AVAudioFile(
    forWriting: dir.appendingPathComponent("first-light.wav"),
    settings: [
      AVFormatIDKey: kAudioFormatLinearPCM, AVSampleRateKey: rate, AVNumberOfChannelsKey: 2,
      AVLinearPCMBitDepthKey: 24, AVLinearPCMIsFloatKey: false, AVLinearPCMIsBigEndianKey: false,
    ])
  try output.write(from: buffer)

}
try writeCue()
