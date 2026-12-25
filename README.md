# BandHUD iOS (Rust Core + SwiftUI · Google Routes API v2)

Phiên bản iOS cá nhân của **BandHUD**, chuyển đổi từ kiến trúc AUTOSAR Android sang mô hình **Rust Core (UniFFI) + SwiftUI Shell**, tối ưu cho **Xiaomi Smart Band 10** và **Google Routes API v2** (hỗ trợ chế độ `TWO_WHEELER` xe máy tại Việt Nam).

## Kiến trúc tổng thể
- **Rust Core (`rust/bandhud-core`):** Pure Rust (không phụ thuộc C/OpenSSL) xuất sang Swift qua **UniFFI 0.28**:
  - `rte.rs`: Tín hiệu & port AUTOSAR (`NavigationSignal`, `HudConfigSignal`, `HudFramePdu`, `HudDispatchPlan`, `EcuMode`).
  - `routes_api.rs`: Tạo request Google Routes API v2 (`TWO_WHEELER` / `DRIVE` / `WALK`, `TRAFFIC_AWARE`, tiếng Việt), giải mã Google Encoded Polyline và ánh xạ toàn bộ maneuver.
  - `share_parser.rs`: Tách tọa độ/địa chỉ từ link Google Maps (`maps.app.goo.gl`, `!3d...!4d...`, `@lat,lon`, `geo:`).
  - `nav_tracker.rs`: Bám tuyến GPS thực, tính khoảng cách tới ngã rẽ kế tiếp, tự động chuyển bước và phát hiện lệch tuyến (`>65m`) để tự động reroute.
  - `formatter.rs` & `band_sync.rs`: Tạo PDU cho HUD Nhạc (AMS), Thông báo (ANCS), khung Hex, Vela JSON, giọng đọc tiếng Việt TTS, khử trùng lặp và chu kỳ keep-alive.
  - `xiaomi_wear_v3.rs`, `auth_scanner.rs`, `vela_generator.rs`: Khung L1 `0xA5A5` + CRC-16/ARC, HKDF-SHA256, AES-128-CTR, Protobuf, parser `.rpk`, quét Auth Key từ file log/zip và sinh gói dự án Vela QuickApp.
- **iOS Shell (`ios/BandHUD`):**
  - `MCAL/`: `LocationDriver` (GPS nền), `NowPlayingHudDriver` (AMS `MPNowPlayingInfoCenter` + `MPRemoteCommandCenter` + silent audio keep-alive + TTS), `HudCardRenderer` (CoreGraphics 360×360 AMOLED), `NotificationDriver` (ANCS), `CoreBluetoothDriver` (`0xFE95`/`0x180F`/`0x1802`), `VelaBridgeServer` (HTTP `:8765`), `GoogleRoutesNetworkDriver` (`URLSession`), `KeychainStore`.
  - `BandHUDShareExtension/`: Nhận trực tiếp địa điểm bấm **Chia sẻ** từ Google Maps iOS qua URL scheme `bandhud://share?q=...`.

---

## Cách tự động đóng gói `.ipa` (không cần máy Mac)
1. Push thư mục `bandhud-ios` này lên một repository GitHub (Private hoặc Public).
2. Vào tab **Actions** → chạy workflow **Build BandHUD iOS (Rust Core + Unsigned IPA)** (`.github/workflows/build-ios.yml`).
3. Runner `macos-15` sẽ tự động:
   - Chạy `cargo test` kiểm thử lõi Rust.
   - Cross-compile `bandhud-core` sang `aarch64-apple-ios` & `aarch64-apple-ios-sim` và đóng gói `BandHudCoreFFI.xcframework`.
   - Tạo project Xcode bằng **XcodeGen** (`ios/BandHUD/project.yml`).
   - Build bản Release và xuất artifact **`BandHUD-iOS-unsigned.ipa`**.
4. Tải file `.ipa` về và cài lên iPhone cá nhân bằng **SideStore**, **AltStore**, hoặc **Sideloadly**.

## Hoặc build trực tiếp trên máy Mac có Xcode
```bash
brew install xcodegen
./scripts/build-rust-ios.sh
cd ios/BandHUD
xcodegen generate
open BandHUD.xcodeproj
```
Chọn **Team** (Apple ID cá nhân) trong Signing & Capabilities cho cả `BandHUD` và `BandHUDShareExtension`, sau đó bấm Run lên iPhone.

---

## Thiết lập nhanh khi mở app lần đầu
1. Vào tab **Cấu hình** → nhập **Google Routes API Key** (đã bật **Routes API** trong Google Cloud Console) → bấm **Lưu vào Keychain**.
2. Vào tab **Thiết bị** → cấp quyền **Vị trí (Always)**, **Thông báo (ANCS)** và **Bluetooth**.
3. Trong ứng dụng **Mi Fitness** trên iPhone, bật nhận thông báo từ **BandHUD** (và đảm bảo quyền điều khiển nhạc Bluetooth đang bật).
4. Vào tab **HUD**:
   - Bấm **Thử HUD 1 chạm** → mở mục **Nhạc** trên Xiaomi Smart Band 10 để xem thẻ HUD AMOLED realtime ngay lập tức.
   - Hoặc nhập địa chỉ / bấm **Chia sẻ** từ Google Maps iOS → chọn **Dẫn đường BandHUD** để bắt đầu dẫn đường thực tế.
