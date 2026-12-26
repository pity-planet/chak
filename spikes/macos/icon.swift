// Draws the original app and tray icons: a dial of ticks with one lit position.
import AppKit
func draw(_ px: Int, tray: Bool, _ path: String) {
    let rep = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: px, pixelsHigh: px, bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
    NSGraphicsContext.saveGraphicsState(); NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: rep)
    let s = CGFloat(px)
    if !tray {
        NSColor(srgbRed: 0.09, green: 0.094, blue: 0.106, alpha: 1).setFill()
        NSBezierPath(roundedRect: NSRect(x: s*0.1, y: s*0.1, width: s*0.8, height: s*0.8), xRadius: s*0.18, yRadius: s*0.18).fill()
    }
    let n = tray ? 12 : 24, r1 = s*(tray ? 0.46 : 0.29), r0 = s*(tray ? 0.30 : 0.225)
    for i in 0..<n {
        let a = CGFloat(i) / CGFloat(n) * 2 * .pi + .pi/2
        let p = NSBezierPath(); p.lineWidth = s*(tray ? 0.075 : 0.017); p.lineCapStyle = .round
        p.move(to: NSPoint(x: s/2 + cos(a)*r0, y: s/2 + sin(a)*r0)); p.line(to: NSPoint(x: s/2 + cos(a)*r1, y: s/2 + sin(a)*r1))
        (tray ? NSColor.black : NSColor(white: 0.95, alpha: 0.85)).setStroke(); p.stroke()
    }
    let a = CGFloat.pi/2 - .pi/4, d = s*(tray ? 0.18 : 0.085), c = tray ? 0 : s*0.115
    (tray ? NSColor.black : NSColor(srgbRed: 0.784, green: 0.925, blue: 0.455, alpha: 1)).setFill()
    NSBezierPath(ovalIn: NSRect(x: s/2 + cos(a)*c - d/2, y: s/2 + sin(a)*c - d/2, width: d, height: d)).fill()
    NSGraphicsContext.restoreGraphicsState()
    try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: path))
}
draw(1024, tray: false, CommandLine.arguments[1]); draw(44, tray: true, CommandLine.arguments[2])
