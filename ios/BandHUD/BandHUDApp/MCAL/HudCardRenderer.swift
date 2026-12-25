import CoreGraphics
import Foundation
import UIKit

/// Renders crisp pure-black AMOLED 360x360 HUD cards using CoreGraphics for iOS
/// `MPNowPlayingInfoCenter` artwork (Apple Media Service -> Xiaomi Smart Band 10 Music Screen).
enum HudCardRenderer {
    static let cardSize: CGFloat = 360

    static func accentUIColor(for urgency: AlertUrgency, highContrast: Bool) -> UIColor {
        switch urgency {
        case .arrived:
            return UIColor(red: 0x10 / 255.0, green: 0xB9 / 255.0, blue: 0x81 / 255.0, alpha: 1.0)
        case .immediate:
            return UIColor(red: 0xF5 / 255.0, green: 0x9E / 255.0, blue: 0x0B / 255.0, alpha: 1.0)
        case .approaching:
            return UIColor(red: 0x38 / 255.0, green: 0xBD / 255.0, blue: 0xF8 / 255.0, alpha: 1.0)
        case .normal:
            return highContrast
                ? UIColor(red: 0x22 / 255.0, green: 0xD3 / 255.0, blue: 0xEE / 255.0, alpha: 1.0)
                : UIColor(red: 0x5E / 255.0, green: 0xEA / 255.0, blue: 0xD4 / 255.0, alpha: 1.0)
        }
    }

    static func renderMusicHudCard(
        pdu: HudFramePdu,
        preset: HudLayoutPreset,
        highContrast: Bool
    ) -> UIImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1.0
        format.opaque = true

        let renderer = UIGraphicsImageRenderer(size: CGSize(width: cardSize, height: cardSize), format: format)
        return renderer.image { ctx in
            let cg = ctx.cgContext
            let w = cardSize
            let h = cardSize
            let cx = w / 2.0
            let accent = accentUIColor(for: pdu.urgency, highContrast: highContrast)

            // 1. Pure AMOLED black background
            UIColor.black.setFill()
            cg.fill(CGRect(x: 0, y: 0, width: w, height: h))

            // 2. Soft radial ambient glow behind arrow
            let glowAlpha: CGFloat = pdu.urgency == .immediate ? 0.34 : 0.22
            if let grad = CGGradient(
                colorsSpace: CGColorSpaceCreateDeviceRGB(),
                colors: [accent.withAlphaComponent(glowAlpha).cgColor, UIColor.clear.cgColor] as CFArray,
                locations: [0.0, 1.0]
            ) {
                let center = CGPoint(x: cx, y: h * 0.31)
                cg.drawRadialGradient(
                    grad,
                    startCenter: center,
                    startRadius: 2,
                    endCenter: center,
                    endRadius: w * 0.44,
                    options: .drawsAfterEndLocation
                )
            }

            // 3. Rounded AMOLED capsule border
            let borderPath = UIBezierPath(
                roundedRect: CGRect(x: 10, y: 10, width: w - 20, height: h - 20),
                cornerRadius: 48
            )
            accent.withAlphaComponent(pdu.urgency == .immediate ? 0.92 : 0.62).setStroke()
            borderPath.lineWidth = pdu.urgency == .immediate ? 5 : 3
            borderPath.stroke()

            // 4. Primary maneuver vector glyph
            let glyphSize: CGFloat = preset == .minimal ? 126 : 106
            let glyphTop: CGFloat = preset == .minimal ? 48 : 36
            drawManeuverGlyph(
                in: cg,
                maneuver: pdu.maneuver,
                color: accent,
                rect: CGRect(x: cx - glyphSize / 2, y: glyphTop, width: glyphSize, height: glyphSize)
            )

            // 5. Large bold distance readout
            let distText = pdu.distanceLabel.isEmpty ? "0 m" : pdu.distanceLabel
            let distFontSize: CGFloat = {
                if preset == .minimal && distText.count <= 6 { return 66 }
                if distText.count <= 5 { return 58 }
                if distText.count <= 7 { return 50 }
                return 42
            }()
            drawCenteredText(
                distText,
                font: .systemFont(ofSize: distFontSize, weight: .bold),
                color: .white,
                y: preset == .minimal ? 180 : 154,
                maxWidth: w - 48
            )

            // 6. Colored maneuver action label
            drawCenteredText(
                pdu.maneuverLabelVi.uppercased(),
                font: .systemFont(ofSize: preset == .minimal ? 23 : 21, weight: .bold),
                color: accent,
                y: preset == .minimal ? 252 : 216,
                maxWidth: w - 48
            )

            // 7. Preset-specific street & telemetry line
            switch preset {
            case .minimal:
                if pdu.remainingLabel != "0 m" && pdu.remainingLabel != "0.0 km" {
                    drawCenteredText(
                        "Còn \(pdu.remainingLabel)",
                        font: .systemFont(ofSize: 18, weight: .medium),
                        color: UIColor(white: 0.65, alpha: 1),
                        y: 286,
                        maxWidth: w - 64
                    )
                }

            case .standard:
                drawCenteredText(
                    pdu.streetLine.isEmpty ? "Đang dẫn đường" : pdu.streetLine,
                    font: .systemFont(ofSize: 20, weight: .medium),
                    color: UIColor(white: 0.90, alpha: 1),
                    y: 250,
                    maxWidth: w - 72
                )
                let metaParts = [
                    pdu.etaLabel != "--:--" ? "ETA \(pdu.etaLabel)" : nil,
                    (pdu.remainingLabel != "0 m" && pdu.remainingLabel != "0.0 km") ? "Còn \(pdu.remainingLabel)" : nil
                ].compactMap { $0 }
                if !metaParts.isEmpty {
                    drawBottomPill(
                        text: metaParts.joined(separator: "  ·  "),
                        color: UIColor(red: 0x10 / 255.0, green: 0xB9 / 255.0, blue: 0x81 / 255.0, alpha: 1),
                        centerY: 298,
                        width: w
                    )
                }

            case .telemetry:
                drawCenteredText(
                    pdu.streetLine.isEmpty ? "Đang dẫn đường" : pdu.streetLine,
                    font: .systemFont(ofSize: 19, weight: .medium),
                    color: UIColor(white: 0.90, alpha: 1),
                    y: 248,
                    maxWidth: w - 72
                )
                let telem = pdu.etaLabel != "--:--"
                    ? "\(pdu.speedLabel) · \(pdu.headingLabel) · \(pdu.etaLabel)"
                    : "\(pdu.speedLabel) · \(pdu.headingLabel)"
                drawBottomPill(text: telem, color: accent, centerY: 296, width: w)
            }

            // 8. Progress bar near bottom
            let progressFrac: CGFloat = {
                if pdu.progressPercent >= 0 && pdu.progressPercent <= 100 {
                    return CGFloat(pdu.progressPercent) / 100.0
                }
                if pdu.distanceMeters > 0 && pdu.distanceMeters <= 1000 {
                    return max(0.06, min(1.0, CGFloat(1000 - pdu.distanceMeters) / 1000.0))
                }
                return 0
            }()
            if progressFrac > 0 {
                let barW: CGFloat = 216
                let barH: CGFloat = 7
                let barX = cx - barW / 2
                let barY: CGFloat = 324
                UIColor(red: 0x1E / 255.0, green: 0x29 / 255.0, blue: 0x3B / 255.0, alpha: 1).setFill()
                UIBezierPath(roundedRect: CGRect(x: barX, y: barY, width: barW, height: barH), cornerRadius: barH / 2).fill()

                accent.setFill()
                let fillW = max(barH, barW * progressFrac)
                UIBezierPath(roundedRect: CGRect(x: barX, y: barY, width: fillW, height: barH), cornerRadius: barH / 2).fill()
            }
        }
    }

    private static func drawCenteredText(
        _ text: String,
        font: UIFont,
        color: UIColor,
        y: CGFloat,
        maxWidth: CGFloat
    ) {
        let style = NSMutableParagraphStyle()
        style.alignment = .center
        style.lineBreakMode = .byTruncatingTail
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: color,
            .paragraphStyle: style
        ]
        let rect = CGRect(x: (cardSize - maxWidth) / 2, y: y, width: maxWidth, height: font.lineHeight + 4)
        (text as NSString).draw(in: rect, withAttributes: attrs)
    }

    private static func drawBottomPill(text: String, color: UIColor, centerY: CGFloat, width: CGFloat) {
        let font = UIFont.systemFont(ofSize: 16, weight: .semibold)
        let attrs: [NSAttributedString.Key: Any] = [.font: font, .foregroundColor: color]
        let size = (text as NSString).size(withAttributes: attrs)
        let pillW = min(size.width + 30, width - 56)
        let pillH: CGFloat = 30
        let pillRect = CGRect(x: (width - pillW) / 2, y: centerY - pillH / 2, width: pillW, height: pillH)
        let path = UIBezierPath(roundedRect: pillRect, cornerRadius: pillH / 2)
        UIColor(red: 0x10 / 255.0, green: 0x19 / 255.0, blue: 0x23 / 255.0, alpha: 1).setFill()
        path.fill()
        UIColor(red: 0x24 / 255.0, green: 0x34 / 255.0, blue: 0x47 / 255.0, alpha: 1).setStroke()
        path.lineWidth = 1.5
        path.stroke()
        drawCenteredText(text, font: font, color: color, y: centerY - font.lineHeight / 2, maxWidth: pillW - 12)
    }

    private static func drawManeuverGlyph(
        in cg: CGContext,
        maneuver: ManeuverType,
        color: UIColor,
        rect: CGRect
    ) {
        cg.saveGState()
        cg.setStrokeColor(color.cgColor)
        cg.setFillColor(color.cgColor)
        cg.setLineWidth(rect.width * 0.125)
        cg.setLineCap(.round)
        cg.setLineJoin(.round)

        func pt(_ fx: CGFloat, _ fy: CGFloat) -> CGPoint {
            CGPoint(x: rect.minX + rect.width * fx, y: rect.minY + rect.height * fy)
        }

        switch maneuver {
        case .straight:
            cg.move(to: pt(0.50, 0.86))
            cg.addLine(to: pt(0.50, 0.18))
            cg.move(to: pt(0.25, 0.42))
            cg.addLine(to: pt(0.50, 0.16))
            cg.addLine(to: pt(0.75, 0.42))
            cg.strokePath()

        case .turnRight:
            cg.move(to: pt(0.28, 0.84))
            cg.addLine(to: pt(0.28, 0.46))
            cg.addQuadCurve(to: pt(0.48, 0.30), control: pt(0.28, 0.30))
            cg.addLine(to: pt(0.78, 0.30))
            cg.move(to: pt(0.58, 0.13))
            cg.addLine(to: pt(0.82, 0.30))
            cg.addLine(to: pt(0.58, 0.48))
            cg.strokePath()

        case .turnLeft:
            cg.move(to: pt(0.72, 0.84))
            cg.addLine(to: pt(0.72, 0.46))
            cg.addQuadCurve(to: pt(0.52, 0.30), control: pt(0.72, 0.30))
            cg.addLine(to: pt(0.22, 0.30))
            cg.move(to: pt(0.42, 0.13))
            cg.addLine(to: pt(0.18, 0.30))
            cg.addLine(to: pt(0.42, 0.48))
            cg.strokePath()

        case .slightRight:
            cg.move(to: pt(0.34, 0.84))
            cg.addLine(to: pt(0.34, 0.55))
            cg.addLine(to: pt(0.70, 0.20))
            cg.move(to: pt(0.44, 0.20))
            cg.addLine(to: pt(0.72, 0.18))
            cg.addLine(to: pt(0.72, 0.46))
            cg.strokePath()

        case .slightLeft:
            cg.move(to: pt(0.66, 0.84))
            cg.addLine(to: pt(0.66, 0.55))
            cg.addLine(to: pt(0.30, 0.20))
            cg.move(to: pt(0.56, 0.20))
            cg.addLine(to: pt(0.28, 0.18))
            cg.addLine(to: pt(0.28, 0.46))
            cg.strokePath()

        case .sharpRight:
            cg.move(to: pt(0.26, 0.80))
            cg.addLine(to: pt(0.26, 0.28))
            cg.addLine(to: pt(0.72, 0.66))
            cg.move(to: pt(0.70, 0.38))
            cg.addLine(to: pt(0.75, 0.68))
            cg.addLine(to: pt(0.44, 0.68))
            cg.strokePath()

        case .sharpLeft:
            cg.move(to: pt(0.74, 0.80))
            cg.addLine(to: pt(0.74, 0.28))
            cg.addLine(to: pt(0.28, 0.66))
            cg.move(to: pt(0.30, 0.38))
            cg.addLine(to: pt(0.25, 0.68))
            cg.addLine(to: pt(0.56, 0.68))
            cg.strokePath()

        case .uTurn:
            cg.move(to: pt(0.70, 0.84))
            cg.addLine(to: pt(0.70, 0.36))
            cg.addCurve(to: pt(0.30, 0.36), control1: pt(0.70, 0.14), control2: pt(0.30, 0.14))
            cg.addLine(to: pt(0.30, 0.74))
            cg.move(to: pt(0.14, 0.56))
            cg.addLine(to: pt(0.30, 0.78))
            cg.addLine(to: pt(0.46, 0.56))
            cg.strokePath()

        case .roundabout:
            let r = rect.width * 0.22
            cg.addEllipse(in: CGRect(x: pt(0.50, 0.52).x - r, y: pt(0.50, 0.52).y - r, width: r * 2, height: r * 2))
            cg.move(to: pt(0.50, 0.88))
            cg.addLine(to: pt(0.50, 0.74))
            cg.move(to: pt(0.50, 0.30))
            cg.addLine(to: pt(0.50, 0.14))
            cg.move(to: pt(0.34, 0.24))
            cg.addLine(to: pt(0.50, 0.11))
            cg.addLine(to: pt(0.66, 0.24))
            cg.strokePath()

        case .arrive:
            let outerR = rect.width * 0.34
            let c = pt(0.50, 0.50)
            cg.addEllipse(in: CGRect(x: c.x - outerR, y: c.y - outerR, width: outerR * 2, height: outerR * 2))
            cg.strokePath()
            let innerR = rect.width * 0.14
            cg.fillEllipse(in: CGRect(x: c.x - innerR, y: c.y - innerR, width: innerR * 2, height: innerR * 2))
        }
        cg.restoreGState()
    }
}
