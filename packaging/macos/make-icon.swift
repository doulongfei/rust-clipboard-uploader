// Draw a resolution-independent clipboard/upload icon using system AppKit only.
import AppKit

let output = CommandLine.arguments[1]
try FileManager.default.createDirectory(atPath: output, withIntermediateDirectories: true)
for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = size * scale
        let bitmap = NSBitmapImageRep(bitmapDataPlanes: nil, pixelsWide: pixels, pixelsHigh: pixels,
                                      bitsPerSample: 8, samplesPerPixel: 4, hasAlpha: true,
                                      isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0)!
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = NSGraphicsContext(bitmapImageRep: bitmap)
        let transform = NSAffineTransform()
        transform.scale(by: CGFloat(pixels) / 1024)
        transform.concat()
        let background = NSBezierPath(roundedRect: NSRect(x: 80, y: 80, width: 864, height: 864), xRadius: 190, yRadius: 190)
        NSGradient(starting: NSColor(calibratedRed: 0.59, green: 0.55, blue: 1, alpha: 1),
                   ending: NSColor(calibratedRed: 0.33, green: 0.26, blue: 0.85, alpha: 1))!.draw(in: background, angle: -62)

        // Match the two rotated sheets and upright arrow in web/icons.js.
        func sheet(_ x: CGFloat, _ height: CGFloat, _ degrees: CGFloat, _ opacity: CGFloat) {
            NSGraphicsContext.saveGraphicsState()
            let rotation = NSAffineTransform()
            rotation.translateX(by: x, yBy: 512)
            rotation.rotate(byDegrees: degrees)
            rotation.concat()
            NSColor.white.withAlphaComponent(opacity).setFill()
            NSBezierPath(roundedRect: NSRect(x: -226, y: 247 - height, width: 452, height: height),
                         xRadius: 103, yRadius: 103).fill()
            NSGraphicsContext.restoreGraphicsState()
        }
        sheet(450, 494, 12, 0.46)
        sheet(553, 514, -6, 1)
        NSColor(calibratedRed: 0.416, green: 0.345, blue: 0.914, alpha: 1).setStroke()
        let arrow = NSBezierPath()
        arrow.move(to: NSPoint(x: 553, y: 389))
        arrow.line(to: NSPoint(x: 553, y: 615))
        arrow.move(to: NSPoint(x: 471, y: 533))
        arrow.line(to: NSPoint(x: 553, y: 615))
        arrow.line(to: NSPoint(x: 635, y: 533))
        arrow.lineWidth = 54
        arrow.lineCapStyle = .round
        arrow.lineJoinStyle = .round
        arrow.stroke()
        NSGraphicsContext.restoreGraphicsState()
        let suffix = scale == 2 ? "@2x" : ""
        let url = URL(fileURLWithPath: "\(output)/icon_\(size)x\(size)\(suffix).png")
        try bitmap.representation(using: .png, properties: [:])!.write(to: url)
    }
}
