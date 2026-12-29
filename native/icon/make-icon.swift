// Draws the macOS app icon's 1024px master: the web app's icon (scripts/icons.ts: the dot S in
// heavy aluminum dots on black, one dot lit orange, on a faint 5x7 grid of unlit dots) on Apple's
// macOS icon shape: an 824px rounded square (radius 185.4) centred on the 1024 canvas, with
// the system's soft drop shadow, the rest transparent.
//
//   swift native/icon/make-icon.swift native/icon/AppIcon-1024.png
//
// With --ios, the iPhone's: the same tile filling the whole square, opaque (iOS rounds the corners
// itself, and App Store Connect refuses an icon with transparency):
//
//   swift native/icon/make-icon.swift --ios native/ios/Assets.xcassets/AppIcon.appiconset/AppIcon.png
//
// MARK_ROWS and the colours are src/components/signal/Logo.tsx's and scripts/icons.ts's; keep
// them in step.

import AppKit
import CoreGraphics

let markRows = [".####", "#....", "#....", ".###o", "....#", "....#", "####."]
let black = NSColor(srgbRed: 0x12 / 255, green: 0x12 / 255, blue: 0x12 / 255, alpha: 1)
let lit = NSColor(srgbRed: 0xF2 / 255, green: 0xF1 / 255, blue: 0xEC / 255, alpha: 1)
let signal = NSColor(srgbRed: 1, green: 0x4F / 255, blue: 0, alpha: 1)
let unlit = NSColor(srgbRed: 0x24 / 255, green: 0x24 / 255, blue: 0x24 / 255, alpha: 1)

let canvas: CGFloat = 1024
let ios = CommandLine.arguments.contains("--ios")
let body = ios ? CGRect(x: 0, y: 0, width: 1024, height: 1024) : CGRect(x: 100, y: 100, width: 824, height: 824)
let radius: CGFloat = 185.4
// As the web's icon: the mark spans 66% of the tile.
let scale: CGFloat = 0.66

let paths = CommandLine.arguments.dropFirst().filter { $0 != "--ios" }
guard paths.count == 1 else {
    FileHandle.standardError.write("usage: make-icon.swift [--ios] OUT.png\n".data(using: .utf8)!)
    exit(2)
}
let out = URL(fileURLWithPath: paths[0])

let space = CGColorSpace(name: CGColorSpace.sRGB)!
guard let ctx = CGContext(data: nil, width: Int(canvas), height: Int(canvas), bitsPerComponent: 8, bytesPerRow: 0,
                          space: space, bitmapInfo: (ios ? CGImageAlphaInfo.noneSkipLast : .premultipliedLast).rawValue) else { exit(1) }

if ios {
    ctx.setFillColor(black.cgColor)
    ctx.fill(body)
} else {
// The tile, with macOS's icon shadow (down 10px, 28px blur, 30% black).
let tile = CGPath(roundedRect: body, cornerWidth: radius, cornerHeight: radius, transform: nil)
ctx.saveGState()
ctx.setShadow(offset: CGSize(width: 0, height: -10), blur: 28, color: NSColor.black.withAlphaComponent(0.3).cgColor)
ctx.addPath(tile)
ctx.setFillColor(black.cgColor)
ctx.fillPath()
ctx.restoreGState()

// A hairline of light at the top edge, as on the web's cards.
ctx.saveGState()
ctx.addPath(tile)
ctx.clip()
ctx.setStrokeColor(NSColor.white.withAlphaComponent(0.08).cgColor)
ctx.setLineWidth(3)
ctx.addPath(CGPath(roundedRect: body.insetBy(dx: 1.5, dy: 1.5), cornerWidth: radius - 1.5, cornerHeight: radius - 1.5, transform: nil))
ctx.strokePath()
ctx.restoreGState()
}

// The dots: nearly touching, so the mark reads as a bold S.
let pitch = body.width * scale / 7
let r = pitch * 0.46
let ox = body.minX + (body.width - pitch * 5) / 2
let oyTop = body.maxY - (body.height - pitch * 7) / 2
for (y, row) in markRows.enumerated() {
    for (x, c) in row.enumerated() {
        let color: NSColor = c == "o" ? signal : c == "#" ? lit : unlit
        let cx = ox + CGFloat(x) * pitch + pitch / 2
        let cy = oyTop - CGFloat(y) * pitch - pitch / 2
        ctx.setFillColor(color.cgColor)
        ctx.fillEllipse(in: CGRect(x: cx - r, y: cy - r, width: 2 * r, height: 2 * r))
    }
}

guard let image = ctx.makeImage(),
      let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else { exit(1) }
try png.write(to: out)
