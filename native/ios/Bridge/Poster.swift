// The image of a won Prediction to share (src/phone/share.rs): drawn here from the marks the server sends
// (src/lib/kalshi/poster.ts says what they are), as the web draws them, so it's only ever on this phone. The system's
// share sheet takes it from there.

import CoreText
import UIKit

private struct Poster: Decodable {
  struct Mark: Decodable {
    let kind: String, x: Double, y: Double, color: String
    let width: Double?, height: Double?, radius: Double?
    let text: String?, face: String?, weight: Double?, size: Double?, align: String?, middle: Bool?, tracking: Double?, maxWidth: Double?
    /// A shape by its corners (src/phone/poster.rs): filled, or a line this wide along them.
    let points: [[Double]]?, line: Double?
    /// Words straight after these, in another weight and color.
    let then: Then?
  }
  struct Then: Decodable { let text: String, weight: Double, color: String }
  let width: Int, height: Int, background: String, marks: [Mark]
}

/// The web's own faces, from Rust: Inter, Inter's accented letters, Space Mono, Doto. Set once, before any drawing.
nonisolated(unsafe) private var faces: [CTFontDescriptor] = []

@_cdecl("sportsline_poster_face")
public func posterFace(_ data: UnsafePointer<UInt8>, _ count: Int) {
  let all = CTFontManagerCreateFontDescriptorsFromData(Data(bytes: data, count: count) as CFData) as? [CTFontDescriptor]
  faces.append(all?.first ?? CTFontDescriptorCreateWithNameAndSize("Helvetica-Bold" as CFString, 0))
}

private func font(_ m: Poster.Mark, _ size: Double, weight own: Double? = nil) -> CTFont {
  func at(_ d: CTFontDescriptor, _ weight: Double) -> CTFontDescriptor {
    let wght = 0x7767_6874
    return CTFontDescriptorCreateCopyWithAttributes(d, [kCTFontVariationAttribute: [wght: weight]] as CFDictionary)
  }
  let d: CTFontDescriptor
  switch m.face {
  case "mono": d = faces[2]
  case "dots": d = faces[3]
  default:
    let weight = own ?? m.weight ?? 700
    // Neither file has the arrow: the system's bold does.
    let rest = [at(faces[1], weight), CTFontCopyFontDescriptor(UIFont.systemFont(ofSize: size, weight: .bold) as CTFont)]
    d = CTFontDescriptorCreateCopyWithAttributes(at(faces[0], weight), [kCTFontCascadeListAttribute: rest] as CFDictionary)
  }
  return CTFontCreateWithFontDescriptor(d, size, nil)
}

private func color(_ hex: String) -> CGColor {
  let n = UInt64(hex.dropFirst(), radix: 16) ?? 0, long = hex.count == 9
  let v = long ? n : n << 8 | 0xff
  func part(_ by: UInt64) -> Double { Double(v >> by & 0xff) / 255 }
  return CGColor(srgbRed: part(24), green: part(16), blue: part(8), alpha: part(0))
}

private func write(_ m: Poster.Mark, _ c: CGContext) {
  guard let text = m.text, !text.isEmpty, let full = m.size else { return }
  let spaced = m.tracking ?? 0
  func line(_ size: Double) -> (CTLine, Double) {
    func run(_ t: String, _ f: CTFont, _ hex: String) -> NSAttributedString {
      NSAttributedString(string: t, attributes: [
        .init(kCTFontAttributeName as String): f, .init(kCTForegroundColorAttributeName as String): color(hex),
        .init(kCTKernAttributeName as String): spaced * size,
      ])
    }
    let all = NSMutableAttributedString(attributedString: run(text, font(m, size), m.color))
    if let t = m.then { all.append(run(t.text, font(m, size, weight: t.weight), t.color)) }
    let l = CTLineCreateWithAttributedString(all)
    // The space after the last letter isn't part of it.
    return (l, CTLineGetTypographicBounds(l, nil, nil, nil) - spaced * size)
  }
  var size = full
  var (l, wide) = line(size)
  if let most = m.maxWidth, wide > most {
    size = (size * most / wide).rounded(.down)
    (l, wide) = line(size)
  }
  // Inter's capitals are 0.727 of its size.
  let y = m.middle == true ? m.y + 0.727 * size / 2 : m.y
  c.textPosition = CGPoint(x: m.align == "right" ? m.x - wide : m.x, y: y)
  CTLineDraw(l, c)
}

private func trace(_ m: Poster.Mark, _ c: CGContext) {
  guard let points = m.points, points.count > 1 else { return }
  c.addLines(between: points.map { CGPoint(x: $0[0], y: $0[1]) })
  if let wide = m.line {
    c.setStrokeColor(color(m.color))
    c.setLineWidth(wide)
    c.setLineCap(.round)
    c.setLineJoin(.round)
    c.strokePath()
  } else {
    c.setFillColor(color(m.color))
    c.closePath()
    c.fillPath()
  }
}

private func draw(_ p: Poster) -> CGImage? {
  guard faces.count == 4, let space = CGColorSpace(name: CGColorSpace.sRGB),
    let c = CGContext(data: nil, width: p.width, height: p.height, bitsPerComponent: 8, bytesPerRow: p.width * 4, space: space,
      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
  else { return nil }
  // From the top left, as the marks are.
  c.translateBy(x: 0, y: Double(p.height))
  c.scaleBy(x: 1, y: -1)
  c.textMatrix = CGAffineTransform(scaleX: 1, y: -1)
  c.setFillColor(color(p.background))
  c.fill(CGRect(x: 0, y: 0, width: p.width, height: p.height))
  for m in p.marks {
    if m.kind == "path" { trace(m, c); continue }
    guard m.kind == "box" else { write(m, c); continue }
    let r = CGRect(x: m.x, y: m.y, width: m.width ?? 0, height: m.height ?? 0)
    c.setFillColor(color(m.color))
    if (m.radius ?? 0) > 0 { c.fillEllipse(in: r) } else { c.fill(r) }
  }
  return c.makeImage()
}

/// `done` has the pixels (RGBA) and the PNG, both good only until it returns; nothing at all when it couldn't be drawn.
@_cdecl("sportsline_poster_draw")
public func posterDraw(_ json: UnsafePointer<UInt8>, _ count: Int, _ n: UInt64,
  _ done: @escaping @convention(c) (UInt64, UnsafePointer<UInt8>?, Int, Int, UnsafePointer<UInt8>?, Int) -> Void) {
  let json = Data(bytes: json, count: count)
  DispatchQueue.global(qos: .userInitiated).async {
    guard let p = try? JSONDecoder().decode(Poster.self, from: json), let image = draw(p), let pixels = image.dataProvider?.data as Data?,
      let png = UIImage(cgImage: image).pngData()
    else { return done(n, nil, 0, 0, nil, 0) }
    pixels.withUnsafeBytes { a in
      png.withUnsafeBytes { b in
        done(n, a.bindMemory(to: UInt8.self).baseAddress, p.width, p.height, b.bindMemory(to: UInt8.self).baseAddress, png.count)
      }
    }
  }
}

/// The system's share sheet, with the image as a file of its own for as long as it's up.
@_cdecl("sportsline_poster_share")
public func posterShare(_ png: UnsafePointer<UInt8>, _ count: Int) {
  let png = Data(bytes: png, count: count)
  Task { @MainActor in
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("Sportsline.png")
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    guard (try? png.write(to: file, options: [.atomic, .completeFileProtection])) != nil,
      var top = (windows.first(where: \.isKeyWindow) ?? windows.first)?.rootViewController
    else { return }
    while let over = top.presentedViewController { top = over }
    let sheet = UIActivityViewController(activityItems: [file], applicationActivities: nil)
    sheet.completionWithItemsHandler = { _, _, _, _ in try? FileManager.default.removeItem(at: file) }
    // Only an iPad needs somewhere to point.
    sheet.popoverPresentationController?.sourceView = top.view
    sheet.popoverPresentationController?.sourceRect = CGRect(x: top.view.bounds.midX, y: top.view.bounds.maxY - 80, width: 1, height: 1)
    top.present(sheet, animated: true)
  }
}
