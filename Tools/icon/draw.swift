// Draws the app icon's layers:  swiftc Tools/icon/draw.swift -o build/draw-icon && build/draw-icon
// (Apps/MacGba/Resources/AppIcon.icon/icon.json puts them together.)
import AppKit

let out = URL(fileURLWithPath: "Apps/MacGba/Resources/AppIcon.icon/Assets")
let size = 1024.0
func layer(_ name: String, _ draw: (CGContext) -> Void) {
    let c = CGContext(data: nil, width: Int(size), height: Int(size), bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)!
    draw(c)
    try! NSBitmapImageRep(cgImage: c.makeImage()!).representation(using: .png, properties: [:])!.write(to: out.appendingPathComponent(name + ".png"))
}
func colour(_ r: Double, _ g: Double, _ b: Double, _ a: Double = 1) -> CGColor { CGColor(srgbRed: r, green: g, blue: b, alpha: a) }
let middle = CGPoint(x: size / 2, y: size / 2)

func circle(_ c: CGContext, _ p: CGPoint, _ r: Double) { c.addEllipse(in: CGRect(x: p.x - r, y: p.y - r, width: r * 2, height: r * 2)) }
func shade(_ c: CGContext, _ a: CGColor, _ b: CGColor, from: CGPoint, to: CGPoint) {
    c.drawLinearGradient(CGGradient(colorsSpace: CGColorSpace(name: CGColorSpace.sRGB)!, colors: [a, b] as CFArray, locations: [0, 1])!, start: from, end: to, options: [.drawsBeforeStartLocation, .drawsAfterEndLocation])
}

/// So far along and up, of the picture's 60 dots by 40.
let screen = CGRect(x: 262, y: 345, width: 500, height: 1000.0 / 3)
let body = CGPath(roundedRect: CGRect(x: 72, y: 232, width: 880, height: 560), cornerWidth: 215, cornerHeight: 215, transform: nil)

// Its case: see-through, with the tracks inside just showing, and what there is to press at either end.
layer("case") { c in
    c.addPath(body); c.clip()
    shade(c, colour(0.62, 0.58, 1, 0.80), colour(0.30, 0.24, 0.74, 0.86), from: CGPoint(x: 400, y: 792), to: CGPoint(x: 620, y: 232))
    var seed: UInt64 = 7
    func next() -> Double { seed = seed &* 6364136223846793005 &+ 1442695040888963407; return Double(seed >> 40) / Double(1 << 24) }
    c.setLineWidth(8); c.setLineJoin(.round)
    for _ in 0..<46 {
        var p = CGPoint(x: 80 + (next() * 36).rounded() * 24, y: 240 + (next() * 22).rounded() * 24)
        let from = p
        c.move(to: p)
        for _ in 0..<3 {
            let d = 24 * (1 + (next() * 4).rounded()), way = min(7, Int(next() * 8))
            p = CGPoint(x: p.x + d * [1, 1, 0, -1, -1, -1, 0, 1][way], y: p.y + d * [0, 1, 1, 1, 0, -1, -1, -1][way])
            c.addLine(to: p)
        }
        c.setStrokeColor(colour(0.62, 0.95, 0.86, 0.24)); c.strokePath()
        for e in [from, p] { circle(c, e, 11); c.setFillColor(colour(1, 0.84, 0.55, 0.38)); c.fillPath() }
    }
    // The light along its top edge.
    c.addPath(body); c.setLineWidth(20)
    c.replacePathWithStrokedPath(); c.clip()
    shade(c, colour(1, 1, 1, 0.75), colour(1, 1, 1, 0.05), from: CGPoint(x: 512, y: 792), to: CGPoint(x: 512, y: 420))
}

layer("buttons") { c in
    // A cross on the left,
    let cross = CGPoint(x: 166, y: 512)
    for r in [CGRect(x: cross.x - 72, y: cross.y - 25, width: 144, height: 50), CGRect(x: cross.x - 25, y: cross.y - 72, width: 50, height: 144)] {
        c.addPath(CGPath(roundedRect: r, cornerWidth: 12, cornerHeight: 12, transform: nil))
    }
    c.setFillColor(colour(0.95, 0.95, 1)); c.fillPath()
    // and two round ones on the right.
    for p in [CGPoint(x: 840, y: 458), CGPoint(x: 890, y: 556)] {
        c.saveGState()
        circle(c, p, 42); c.clip()
        shade(c, colour(1, 0.80, 0.42), colour(0.95, 0.45, 0.38), from: CGPoint(x: p.x, y: p.y + 42), to: CGPoint(x: p.x, y: p.y - 42))
        c.restoreGState()
    }
}

// Its screen, with an evening in it: a sun, some hills, and a paper glider.
layer("screen") { c in
    let edge = screen.insetBy(dx: -26, dy: -26)
    c.addPath(CGPath(roundedRect: edge, cornerWidth: 40, cornerHeight: 40, transform: nil))
    c.setFillColor(colour(0.07, 0.06, 0.15)); c.fillPath()
    let dot = screen.width / 60
    func box(_ x: Int, _ y: Int, _ w: Int, _ h: Int, _ k: CGColor) {
        c.setFillColor(k)
        c.fill(CGRect(x: screen.minX + Double(x) * dot, y: screen.maxY - Double(y + h) * dot, width: Double(w) * dot + 0.5, height: Double(h) * dot + 0.5).intersection(screen))
    }
    for y in 0..<40 { let f = Double(y) / 40; box(0, y, 60, 1, colour(0.22 + f * 1.0, 0.20 + f * 0.62, 0.62 + f * 0.12)) }
    for (x, y) in [(5, 4), (13, 9), (24, 3), (51, 5), (36, 7), (56, 13)] { box(x, y, 1, 1, colour(1, 1, 1, 0.8)) }
    for y in -8...8 { let w = Int((72.0 - Double(y * y)).squareRoot().rounded()); if y < 2 || y % 3 != 0 { box(42 - w, 20 + y, w * 2, 1, colour(1, 0.90 - Double(y + 8) * 0.014, 0.60)) } }
    let hills: [(Double, Double, Double, CGColor, CGColor)] = [(28, 3.5, 0.2, colour(0.40, 0.30, 0.68), colour(0.55, 0.42, 0.80)), (33, 2.5, 2.1, colour(0.10, 0.40, 0.48), colour(0.32, 0.80, 0.64))]
    for (base, tall, from, dark, light) in hills {
        for x in 0..<60 {
            let y = Int((base - tall * sin(Double(x) / 8 + from) - tall * 0.4 * sin(Double(x) / 3.1 + from)).rounded())
            box(x, y, 1, 40 - y, dark); box(x, y, 1, 2, light)
        }
    }
    let (gx, gy) = (11, 13)
    for (x, y, w, k) in [(0, 0, 5, 1.0), (1, 1, 10, 1), (3, 2, 14, 0.96), (6, 3, 10, 0.82), (5, 4, 6, 0.66)] { box(gx + x, gy + y, w, 1, colour(k, k, min(1, k + 0.12))) }
    // The gaps between its dots, and the light on its glass.
    c.setFillColor(colour(0, 0, 0, 0.10))
    for x in 0...60 { c.fill(CGRect(x: screen.minX + Double(x) * dot - 0.7, y: screen.minY, width: 1.4, height: screen.height)) }
    for y in 0...40 { c.fill(CGRect(x: screen.minX, y: screen.minY + Double(y) * dot - 0.7, width: screen.width, height: 1.4)) }
    c.clip(to: screen)
    c.move(to: CGPoint(x: screen.minX, y: screen.maxY)); c.addLine(to: CGPoint(x: screen.minX + 230, y: screen.maxY)); c.addLine(to: CGPoint(x: screen.minX + 70, y: screen.minY)); c.addLine(to: CGPoint(x: screen.minX, y: screen.minY))
    c.setFillColor(colour(1, 1, 1, 0.09)); c.fillPath()
}
