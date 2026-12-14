// Compare decoded pixels. PNG bytes and the colors of transparent pixels can
// change when iconutil encodes the smaller representations as ARGB.
import CoreGraphics
import Foundation
import ImageIO

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data("\(message)\n".utf8))
    exit(1)
}

func pixels(_ file: URL, _ size: Int) -> [UInt8] {
    guard let source = CGImageSourceCreateWithURL(file as CFURL, nil),
          let image = CGImageSourceCreateImageAtIndex(source, 0, nil),
          image.width == size, image.height == size else {
        fail("Expected a \(size) x \(size) icon at \(file.path)")
    }
    var bytes = [UInt8](repeating: 0, count: size * size * 4)
    bytes.withUnsafeMutableBytes { buffer in
        guard let space = CGColorSpace(name: CGColorSpace.sRGB),
              let context = CGContext(data: buffer.baseAddress, width: size, height: size,
                                      bitsPerComponent: 8, bytesPerRow: size * 4, space: space,
                                      bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else {
            fail("Could not render \(file.path)")
        }
        context.draw(image, in: CGRect(x: 0, y: 0, width: size, height: size))
    }
    return bytes
}

guard CommandLine.arguments.count == 3 else { fail("Usage: verify_icon.swift source.iconset decoded.iconset") }
let source = URL(fileURLWithPath: CommandLine.arguments[1])
let decoded = URL(fileURLWithPath: CommandLine.arguments[2])
// The native 16px ARGB round trip differs by about 4/255 on average at the
// antialiased edges. Allow some variation across SDKs. Corrupt icons exceed 80.
let tolerance = 8.0
var mismatches = [String]()
for points in [16, 32, 128, 256, 512] {
    for scale in [1, 2] {
        let name = "icon_\(points)x\(points)\(scale == 2 ? "@2x" : "").png"
        let expected = pixels(source.appendingPathComponent(name), points * scale)
        let actual = pixels(decoded.appendingPathComponent(name), points * scale)
        let error = zip(expected, actual).reduce(0) { $0 + abs(Int($1.0) - Int($1.1)) }
        let mean = Double(error) / Double(expected.count)
        if mean > tolerance {
            mismatches.append("\(name) mean channel error \(mean) exceeds \(tolerance)")
        }
    }
}
if !mismatches.isEmpty { fail(mismatches.joined(separator: "\n")) }
print("Verified all 10 ICNS representations")
