// Draw the mint cube from build.rs at each native macOS icon resolution.
import CoreGraphics
import Foundation
import ImageIO

let directory = URL(fileURLWithPath: CommandLine.arguments[1], isDirectory: true)
let space = CGColorSpace(name: CGColorSpace.sRGB)!

func color(_ rgb: Int) -> CGColor {
    let channels = [16, 8, 0].map { CGFloat((rgb >> $0) & 255) / 255 }
    return CGColor(colorSpace: space, components: channels + [1])!
}

for size in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let pixels = size * scale
        let context = CGContext(
            data: nil, width: pixels, height: pixels, bitsPerComponent: 8,
            bytesPerRow: 0, space: space, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
        )!
        context.scaleBy(x: CGFloat(pixels) / 32, y: CGFloat(pixels) / 32)
        context.clear(CGRect(x: 0, y: 0, width: 32, height: 32))
        let background = CGPath(roundedRect: CGRect(x: 3, y: 3, width: 26, height: 26),
                                cornerWidth: 5.8, cornerHeight: 5.8, transform: nil)
        context.addPath(background)
        context.setFillColor(color(0x091b32))
        context.fillPath()

        let top = CGPoint(x: 16, y: 26)
        let left = CGPoint(x: 7.5, y: 21)
        let right = CGPoint(x: 24.5, y: 21)
        let center = CGPoint(x: 16, y: 16)
        let bottom = CGPoint(x: 16, y: 6)
        context.setStrokeColor(color(0x60fad2))
        context.setLineWidth(pixels == 16 ? 2 : 1.5)
        context.setLineJoin(.round)
        func face(_ vertices: [CGPoint], _ fill: Int) {
            context.addLines(between: vertices)
            context.closePath()
            context.setFillColor(color(fill))
            context.drawPath(using: .fillStroke)
        }
        face([left, center, bottom, CGPoint(x: 7.5, y: 11)], 0x18435d)
        face([right, center, bottom, CGPoint(x: 24.5, y: 11)], 0x091b32)
        face([top, right, center, left], 0x187687)

        let suffix = scale == 2 ? "@2x" : ""
        let file = directory.appendingPathComponent("icon_\(size)x\(size)\(suffix).png")
        let destination = CGImageDestinationCreateWithURL(file as CFURL, "public.png" as CFString, 1, nil)!
        CGImageDestinationAddImage(destination, context.makeImage()!, nil)
        guard CGImageDestinationFinalize(destination) else { fatalError("Cannot write \(file.path)") }
    }
}
