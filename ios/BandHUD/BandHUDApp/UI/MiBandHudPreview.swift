import SwiftUI

/// Live AMOLED Xiaomi Smart Band 10 pill preview mirroring the rendered HUD PDU.
struct MiBandHudPreview: View {
    let pdu: HudFramePdu
    let preset: HudLayoutPreset
    let isConnected: Bool
    let highContrast: Bool

    private var accentColor: Color {
        switch pdu.urgency {
        case .arrived: return Color(red: 0.06, green: 0.73, blue: 0.51)
        case .immediate: return Color(red: 0.96, green: 0.62, blue: 0.04)
        case .approaching: return Color(red: 0.22, green: 0.74, blue: 0.97)
        case .normal: return highContrast
            ? Color(red: 0.13, green: 0.83, blue: 0.93)
            : Color(red: 0.37, green: 0.92, blue: 0.83)
        }
    }

    var body: some View {
        ZStack {
            RoundedRectangle(cornerRadius: 78, style: .continuous)
                .fill(Color.black)
                .overlay(
                    RoundedRectangle(cornerRadius: 78, style: .continuous)
                        .strokeBorder(
                            accentColor.opacity(pdu.urgency == .immediate ? 0.95 : 0.6),
                            lineWidth: pdu.urgency == .immediate ? 3.5 : 2.0
                        )
                )
                .shadow(color: accentColor.opacity(0.22), radius: 18, y: 6)

            VStack(spacing: 8) {
                HStack(spacing: 6) {
                    Circle()
                        .fill(isConnected ? Color.green : Color.gray.opacity(0.6))
                        .frame(width: 7, height: 7)
                    Text(pdu.etaLabel == "--:--" ? "BAND 10" : "ETA \(pdu.etaLabel)")
                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                        .foregroundStyle(.secondary)
                }
                .padding(.top, 14)

                Spacer(minLength: 4)

                Text(pdu.maneuverSymbol)
                    .font(.system(size: preset == .minimal ? 64 : 54, weight: .bold))
                    .foregroundStyle(accentColor)

                Text(pdu.distanceLabel)
                    .font(.system(size: preset == .minimal ? 32 : 28, weight: .bold, design: .rounded))
                    .foregroundStyle(.white)
                    .minimumScaleFactor(0.7)
                    .lineLimit(1)

                Text(pdu.maneuverLabelVi.uppercased())
                    .font(.system(size: 12, weight: .bold))
                    .foregroundStyle(accentColor)
                    .lineLimit(1)

                if preset != .minimal {
                    Text(pdu.streetLine)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(Color(white: 0.88))
                        .multilineTextAlignment(.center)
                        .lineLimit(2)
                        .padding(.horizontal, 12)
                }

                Spacer(minLength: 4)

                if preset == .telemetry {
                    Text("\(pdu.speedLabel) · \(pdu.headingLabel)")
                        .font(.system(size: 11, weight: .semibold, design: .monospaced))
                        .foregroundStyle(accentColor)
                } else if pdu.remainingLabel != "0 m" && pdu.remainingLabel != "0.0 km" {
                    Text("Còn \(pdu.remainingLabel)")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(.secondary)
                }

                if pdu.progressPercent >= 0 && pdu.progressPercent <= 100 {
                    ProgressView(value: Double(pdu.progressPercent), total: 100.0)
                        .tint(accentColor)
                        .padding(.horizontal, 26)
                        .padding(.bottom, 16)
                } else {
                    Spacer().frame(height: 14)
                }
            }
            .padding(.horizontal, 8)
        }
        .frame(width: 176, height: 340)
    }
}
