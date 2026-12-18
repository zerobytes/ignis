import AppKit
import CoreText

let base = URL(fileURLWithPath: FileManager.default.currentDirectoryPath)
let folder = base.appendingPathComponent("artifacts/marketing")
try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
let assets = base.appendingPathComponent("website/dist/assets")
let symbol = NSImage(contentsOf: assets.appendingPathComponent("symbol.png"))!
let fontURL = assets.appendingPathComponent("space-grotesk.ttf")
CTFontManagerRegisterFontsForURL(fontURL as CFURL, .process, nil)
let custom = (CTFontManagerCreateFontDescriptorsFromURL(fontURL as CFURL) as? [CTFontDescriptor])?
  .first
func color(_ n: Int) -> NSColor {
  NSColor(
    srgbRed: CGFloat(n >> 16) / 255, green: CGFloat((n >> 8) & 255) / 255,
    blue: CGFloat(n & 255) / 255, alpha: 1)
}
func draw(_ name: String, _ w: Int, _ h: Int, _ content: (CGFloat, CGFloat) -> Void) {
  let b = NSBitmapImageRep(
    bitmapDataPlanes: nil, pixelsWide: w, pixelsHigh: h, bitsPerSample: 8, samplesPerPixel: 4,
    hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
  NSGraphicsContext.saveGraphicsState()
  NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: b)!
  NSGraphicsContext.current!.imageInterpolation = .high
  content(CGFloat(w), CGFloat(h))
  NSGraphicsContext.restoreGraphicsState()
  try! b.representation(using: .png, properties: [:])!.write(
    to: folder.appendingPathComponent(name + ".png"), options: .atomic)
}
func label(
  _ string: String, _ size: CGFloat, _ bold: Bool, _ kern: CGFloat, _ x: CGFloat, _ y: CGFloat,
  _ ink: Int
) {
  var font = NSFont.systemFont(ofSize: size, weight: bold ? .bold : .regular)
  if let d = custom {
    let weight = bold ? 700 : 480
    // OpenType wght axis.
    let axis = [NSNumber(value: 0x7767_6874): NSNumber(value: weight)] as CFDictionary
    font =
      CTFontCreateWithFontDescriptor(
        CTFontDescriptorCreateCopyWithAttributes(
          d, [kCTFontVariationAttribute: axis] as CFDictionary), size, nil) as NSFont
  }
  let a = NSAttributedString(
    string: string, attributes: [.font: font, .kern: kern, .foregroundColor: color(ink)])
  a.draw(at: NSPoint(x: x, y: y - a.size().height / 2))
}
let ink = 0x101313
draw("ignis-avatar", 1024, 1024) { w, h in
  color(ink).setFill()
  NSRect(x: 0, y: 0, width: w, height: h).fill()
  symbol.draw(in: NSRect(x: 84, y: 84, width: 856, height: 856))
}
func cover(
  _ file: String, _ width: Int, _ height: Int, _ size: CGFloat, _ start: CGFloat, _ horizon: CGFloat
) {
  draw(file, width, height) { w, h in
    let unit = min(h, w / 3)
    let sky = NSGradient(colors: [
      color(0xffb46d), color(0xfb6935), color(0x963e2a), color(0x251e21), color(ink),
    ])!
    let sun = NSPoint(x: 0.785 * w, y: horizon * h + unit * 0.15)
    sky.draw(
      fromCenter: sun, radius: 0, toCenter: sun, radius: w * 0.43,
      options: .drawsAfterEndingLocation)
    color(0xffebbd).setFill()
    let r = unit * 0.11
    NSBezierPath(ovalIn: NSRect(x: sun.x - r, y: sun.y - r, width: 2 * r, height: 2 * r)).fill()
    // Keep the skyline and pine silhouettes repeatable at each output size.
    var seed: UInt64 = 76
    func rand() -> CGFloat {
      seed = seed &* 6_364_136_223_846_793_005 &+ 1
      return CGFloat(seed >> 32) / 4_294_967_296
    }
    let mountains = [0xb74f33, 0x873b2e, 0x542b27, 0x2c2221, 0x191a1a, ink]
    for (j, c) in mountains.enumerated() {
      let layer = CGFloat(j)
      let p = NSBezierPath()
      p.move(to: .zero)
      let step = max(1.0, w / 1700)
      var jitter: CGFloat = 0
      for x in stride(from: CGFloat(0), through: w + step, by: step) {
        let u = x / w
        jitter = jitter * 0.94 + (rand() - 0.5) * 0.014
        let crags =
          sin(31 * u + layer * 3.7) * 0.029 + sin(74 * u + layer) * 0.012 + sin(
            126 * u + layer * 3.4) * 0.006
        let arc = 0.16 * cos(16 * u + layer * 1.8) + 0.075 * cos(29 * u - layer)
        let offset = 0.065 - layer * 0.112 + arc + crags + jitter
        let y = h * horizon + unit * offset
        p.line(to: NSPoint(x: x, y: y))
        if j >= 3 && rand() < 0.36 {
          let height = (0.018 + rand() * 0.086) * unit * (layer - 2) / 3
          for k in 0...3 {
            let t = CGFloat(k)
            let v = y + height * t * 0.2
            let breadth = height * (0.16 - t * 0.031)
            p.line(to: NSPoint(x: x - breadth, y: v))
            p.line(to: NSPoint(x: x, y: v + height * 0.39))
            p.line(to: NSPoint(x: x + breadth, y: v))
          }
          p.line(to: NSPoint(x: x, y: y))
        }
      }
      p.line(to: NSPoint(x: w + step, y: 0))
      p.close()
      color(c).setFill()
      p.fill()
    }
    NSGradient(colors: [
      color(ink), color(ink), color(ink).withAlphaComponent(0.80), color(ink).withAlphaComponent(0),
    ])!.draw(in: NSRect(x: 0, y: 0, width: w * 0.77, height: h), angle: 0)
    let x = start * w
    let y = h / 2
    symbol.draw(
      in: NSRect(x: x - size * 0.22, y: y - size * 0.87, width: size * 1.74, height: size * 1.74))
    label("IGNIS", size, true, size * 0.034, x + size * 1.56, y + size * 0.21, 0xfff7e9)
    label(
      "Build worlds that live.", size * 0.315, false, 0, x + size * 1.60, y - size * 0.51, 0xf9ceab)
  }
}
cover("linkedin", 1512, 256, 86, 0.285, 0.44)
cover("x-bluesky", 1500, 500, 108, 0.233, 0.42)
cover("youtube", 2560, 1440, 164, 0.317, 0.455)
