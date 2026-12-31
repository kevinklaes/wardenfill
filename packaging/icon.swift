// Draws the app icon: a padlock whose keyhole is a text cursor.
//
//   swift packaging/icon.swift        # writes packaging/AppIcon.icns
//
// Only needed after changing the drawing; the result is committed, and
// scripts/bundle-app.sh copies it into the app.

import AppKit

// The drawing is 1024 x 1024 with the origin at the bottom left. The tile is
// 824 wide with a margin of 100, the size of Apple's icon template.
func draw(_ c: CGContext, pixels: Int) {
    let small = pixels <= 32
    let space = CGColorSpace(name: CGColorSpace.sRGB)!
    func color(_ hex: Int, _ alpha: CGFloat = 1) -> CGColor {
        let part = { (shift: Int) in CGFloat((hex >> shift) & 0xff) / 255 }
        return CGColor(colorSpace: space, components: [part(16), part(8), part(0), alpha])!
    }
    func rounded(_ r: CGRect, _ radius: CGFloat) -> CGPath {
        CGPath(roundedRect: r, cornerWidth: radius, cornerHeight: radius, transform: nil)
    }
    func gradient(_ top: Int, _ bottom: Int, from: CGFloat, to: CGFloat) {
        let g = CGGradient(colorsSpace: space, colors: [color(top), color(bottom)] as CFArray, locations: nil)!
        c.drawLinearGradient(g, start: CGPoint(x: 512, y: from), end: CGPoint(x: 512, y: to), options: [])
    }

    c.scaleBy(x: CGFloat(pixels) / 1024, y: CGFloat(pixels) / 1024)

    let tile = rounded(CGRect(x: 100, y: 100, width: 824, height: 824), 185)
    c.saveGState()
    c.setShadow(offset: CGSize(width: 0, height: -10 * CGFloat(pixels) / 1024),
                blur: 24 * CGFloat(pixels) / 1024, color: color(0x000000, 0.3))
    c.addPath(tile)
    c.setFillColor(color(0x0f5c63))
    c.fillPath()
    c.restoreGState()
    c.saveGState()
    c.addPath(tile)
    c.clip()
    gradient(0x23a094, 0x0b3f52, from: 924, to: 100)
    c.restoreGState()

    // The padlock, bigger and heavier where there are few pixels.
    c.saveGState()
    if small {
        c.translateBy(x: 512, y: 512)
        c.scaleBy(x: 1.16, y: 1.16)
        c.translateBy(x: -512, y: -512)
    }
    let shackle = CGMutablePath()
    shackle.move(to: CGPoint(x: 384, y: 520))
    shackle.addLine(to: CGPoint(x: 384, y: 634))
    shackle.addArc(center: CGPoint(x: 512, y: 634), radius: 128, startAngle: .pi, endAngle: 0, clockwise: true)
    shackle.addLine(to: CGPoint(x: 640, y: 520))
    c.addPath(shackle)
    c.setStrokeColor(color(0xd5ece8))
    c.setLineWidth(small ? 80 : 66)
    c.strokePath()

    let body = rounded(CGRect(x: 302, y: 244, width: 420, height: 326), 62)
    c.addPath(body)
    c.clip()
    gradient(0xffffff, 0xe2f1ee, from: 570, to: 244)
    c.resetClip()

    // The keyhole: a text cursor.
    c.setFillColor(color(0x0d4c5b))
    if small {
        c.fill(CGRect(x: 478, y: 312, width: 68, height: 190))
    } else {
        // The ends split to both sides, as those of the cursor over text do.
        let top: CGFloat = 508, bottom: CGFloat = 306, reach: CGFloat = 60, bend: CGFloat = 40
        let cursor = CGMutablePath()
        for side in [-reach, reach] {
            cursor.move(to: CGPoint(x: 512 + side, y: top))
            cursor.addQuadCurve(to: CGPoint(x: 512, y: top - bend), control: CGPoint(x: 512, y: top))
            cursor.addLine(to: CGPoint(x: 512, y: bottom + bend))
            cursor.addQuadCurve(to: CGPoint(x: 512 + side, y: bottom), control: CGPoint(x: 512, y: bottom))
        }
        c.addPath(cursor)
        c.setStrokeColor(color(0x0d4c5b))
        c.setLineWidth(28)
        c.setLineCap(.round)
        c.strokePath()
    }
    c.restoreGState()
}

func png(pixels: Int) -> Data {
    let c = CGContext(data: nil, width: pixels, height: pixels, bitsPerComponent: 8, bytesPerRow: 0,
                      space: CGColorSpace(name: CGColorSpace.sRGB)!,
                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    draw(c, pixels: pixels)
    return NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!
}

let here = URL(fileURLWithPath: #filePath).deletingLastPathComponent()
let files = FileManager.default
let work = files.temporaryDirectory.appendingPathComponent("wardenfill-icon-\(getpid())")
let set = work.appendingPathComponent("AppIcon.iconset")
try files.createDirectory(at: set, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    try png(pixels: size).write(to: set.appendingPathComponent("icon_\(size)x\(size).png"))
    try png(pixels: size * 2).write(to: set.appendingPathComponent("icon_\(size)x\(size)@2x.png"))
}
let icns = here.appendingPathComponent("AppIcon.icns")
let tool = Process()
tool.executableURL = URL(fileURLWithPath: "/usr/bin/iconutil")
tool.arguments = ["-c", "icns", "-o", icns.path, set.path]
try tool.run()
tool.waitUntilExit()
try files.removeItem(at: work)
guard tool.terminationStatus == 0 else { fatalError("iconutil failed") }
print("Wrote \(icns.path)")
