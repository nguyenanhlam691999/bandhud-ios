import SwiftUI

@main
struct BandHUDApp: App {
    @StateObject private var appState = BandHudAppState()
    @State private var showDebugSheet = false

    var body: some Scene {
        WindowGroup {
            TabView {
                NavigationStack {
                    HudDashboardView(appState: appState)
                        .navigationTitle("BandHUD")
                        .toolbar { debugToolbarItem }
                }
                .tabItem {
                    Label("HUD", systemImage: "location.north.circle.fill")
                }

                NavigationStack {
                    BandDeviceView(appState: appState)
                        .navigationTitle("Xiaomi Band")
                        .toolbar { debugToolbarItem }
                }
                .tabItem {
                    Label("Thiết bị", systemImage: "applewatch.radiowaves.left.and.right")
                }

                NavigationStack {
                    HudSettingsView(appState: appState)
                        .navigationTitle("Cấu hình")
                        .toolbar { debugToolbarItem }
                }
                .tabItem {
                    Label("Cấu hình", systemImage: "slider.horizontal.3")
                }
            }
            .tint(Color(red: 0.13, green: 0.83, blue: 0.93))
            .preferredColorScheme(appState.config.darkThemeEnabled ? .dark : .light)
            .onOpenURL { url in
                appState.handleIncomingUrl(url)
            }
            .sheet(isPresented: $showDebugSheet) {
                DebugConsoleView(appState: appState)
            }
        }
    }

    private var debugToolbarItem: some ToolbarContent {
        ToolbarItem(placement: .navigationBarTrailing) {
            Button {
                showDebugSheet = true
            } label: {
                Image(systemName: "ant.fill")
            }
            .accessibilityLabel("Mở log debug realtime")
        }
    }
}
