use crate::rte::VelaBandProfile;
use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

/// AUTOSAR ASW — Xiaomi Vela OS QuickApp Project & Built-in `.rpk` Packager (Pure Rust).
pub fn build_vela_quickapp_zip(
    companion_bundle_id: &str,
    profile: VelaBandProfile,
    keep_screen_on: bool,
) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        let files: [(&str, String); 5] = [
            (
                "bandhud-vela-quickapp/src/manifest.json",
                build_manifest_json(companion_bundle_id, profile, 1),
            ),
            (
                "bandhud-vela-quickapp/src/pages/index/index.ux",
                build_index_ux(profile, keep_screen_on),
            ),
            ("bandhud-vela-quickapp/src/app.ux", build_app_ux()),
            ("bandhud-vela-quickapp/package.json", build_package_json()),
            (
                "bandhud-vela-quickapp/.github/workflows/build-rpk.yml",
                build_gh_workflow(),
            ),
        ];

        for (path, content) in files {
            if zip.start_file(path, opts).is_ok() {
                let _ = zip.write_all(content.as_bytes());
            }
        }
        let _ = zip.finish();
    }
    cursor.into_inner()
}

/// Builds a built-in `.rpk` archive in memory for personal BLE `0xFE95` testing.
pub fn build_built_in_rpk(
    companion_bundle_id: &str,
    profile: VelaBandProfile,
    keep_screen_on: bool,
) -> Vec<u8> {
    let (w, h) = profile.dimensions();
    let manifest = build_manifest_json(companion_bundle_id, profile, 1);
    let app_js = "\"use strict\";\nexports.default = { onCreate() {}, onDestroy() {} };\n";
    let index_js = format!(
        "\"use strict\";\nvar interconnect = require(\"@system.interconnect\");\nvar brightness = require(\"@system.brightness\");\nexports.default = {{ private: {{ designWidth: {w}, designHeight: {h}, keepOn: {keep_screen_on} }}, onInit() {{ try {{ brightness.setKeepScreenOn({{ keepScreenOn: {keep_screen_on} }}); }} catch(e) {{}} }} }};\n"
    );
    let meta = format!(
        "Manifest-Version: 1.0\nCreated-By: BandHUD iOS Rust Core\nPackage: {}\nTarget-Device: {} ({}x{})\n",
        companion_bundle_id,
        profile.display_name(),
        w,
        h
    );

    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut cursor);
        let opts = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        for (path, bytes) in [
            ("manifest.json", manifest.as_bytes()),
            ("app.js", app_js.as_bytes()),
            ("pages/index/index.js", index_js.as_bytes()),
            ("META-INF/MANIFEST.MF", meta.as_bytes()),
        ] {
            if zip.start_file(path, opts).is_ok() {
                let _ = zip.write_all(bytes);
            }
        }
        let _ = zip.finish();
    }
    cursor.into_inner()
}

fn build_manifest_json(package_name: &str, profile: VelaBandProfile, version_code: i32) -> String {
    let (w, _) = profile.dimensions();
    format!(
        r#"{{
  "package": "{package_name}",
  "name": "BandHUD",
  "versionName": "1.0.0",
  "versionCode": {version_code},
  "minPlatformVersion": 1000,
  "deviceTypeList": ["watch"],
  "features": [
    {{ "name": "system.interconnect" }},
    {{ "name": "system.vibrator" }},
    {{ "name": "system.brightness" }}
  ],
  "config": {{
    "logLevel": "info",
    "designWidth": {w}
  }},
  "router": {{
    "entry": "pages/index",
    "pages": {{
      "pages/index": {{ "component": "index" }}
    }}
  }}
}}
"#
    )
}

fn build_app_ux() -> String {
    "<script>\nexport default {\n  onCreate() { console.info('[BandHUD-Vela] Created') },\n  onDestroy() { console.info('[BandHUD-Vela] Destroyed') }\n}\n</script>\n".to_string()
}

fn build_package_json() -> String {
    r#"{
  "name": "bandhud-vela-quickapp",
  "version": "1.0.0",
  "scripts": {
    "build": "npx @aiot-toolkit/cli build",
    "release": "npx @aiot-toolkit/cli release"
  },
  "devDependencies": {
    "@aiot-toolkit/cli": "latest"
  }
}
"#
    .to_string()
}

fn build_gh_workflow() -> String {
    r#"name: Build BandHUD Vela RPK
on: [push, workflow_dispatch]
jobs:
  build-rpk:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: actions/setup-node@v4
        with:
          node-version: '20'
      - run: npm install && npm run build
      - uses: actions/upload-artifact@v4
        with:
          name: BandHUD-Vela-RPK
          path: dist/*.rpk
"#
    .to_string()
}

fn build_index_ux(profile: VelaBandProfile, keep_screen_on: bool) -> String {
    let (w, h) = profile.dimensions();
    let is_wide = w >= 300;
    let arrow_font = if is_wide { 92 } else { 74 };
    let dist_font = if is_wide { 52 } else { 40 };
    let street_font = if is_wide { 24 } else { 18 };
    let meta_font = if is_wide { 20 } else { 15 };
    let radius = if is_wide { 48 } else { 86 };
    format!(
        r#"<template>
  <div class="root" style="border-color: {{{{accentColor}}}};">
    <text class="clock">{{{{clock}}}}</text>
    <div class="hero">
      <text class="arrow" style="color: {{{{accentColor}}}};">{{{{symbol}}}}</text>
      <text class="distance">{{{{distance}}}}</text>
      <text class="maneuver" style="color: {{{{accentColor}}}};">{{{{directionLabel}}}}</text>
    </div>
    <text class="street">{{{{street}}}}</text>
    <div class="footer">
      <text class="meta">{{{{speed}}}} · {{{{eta}}}}</text>
    </div>
  </div>
</template>
<script>
import interconnect from '@system.interconnect'
import vibrator from '@system.vibrator'
import brightness from '@system.brightness'
export default {{
  private: {{ clock: '--:--', symbol: '↑', distance: '0 m', directionLabel: 'Chờ BandHUD iOS', street: '', speed: '0 km/h', eta: '--:--', accentColor: '#22D3EE', lastOpcode: -1 }},
  onInit() {{
    try {{ brightness.setKeepScreenOn({{ keepScreenOn: {keep_screen_on} }}) }} catch (e) {{}}
    try {{
      const conn = interconnect.instance()
      conn.onmessage = (evt) => {{
        const data = typeof evt.data === 'string' ? JSON.parse(evt.data) : evt.data
        if (!data) return
        this.symbol = data.sym || '↑'
        this.distance = data.dist || '0 m'
        this.directionLabel = data.dir || 'Đi thẳng'
        this.street = data.street || ''
        this.speed = data.spd || '0 km/h'
        this.eta = data.eta || '--:--'
        const op = Number(data.op || 0)
        if (data.active && op !== this.lastOpcode) {{
          this.lastOpcode = op
          try {{ vibrator.vibrate({{ mode: 'short' }}) }} catch (e) {{}}
        }}
      }}
    }} catch (e) {{}}
  }}
}}
</script>
<style>
.root {{ width: {w}px; height: {h}px; background-color: #000000; border-width: 3px; border-radius: {radius}px; flex-direction: column; justify-content: space-between; align-items: center; padding: 24px 12px; }}
.clock {{ font-size: {meta_font}px; color: #CBD5E1; }}
.hero {{ flex-direction: column; align-items: center; }}
.arrow {{ font-size: {arrow_font}px; font-weight: bold; }}
.distance {{ font-size: {dist_font}px; font-weight: bold; color: #FFFFFF; }}
.maneuver {{ font-size: {street_font}px; }}
.street {{ font-size: {street_font}px; color: #E2E8F0; text-align: center; lines: 2; }}
.meta {{ font-size: {meta_font}px; color: #22D3EE; }}
</style>
"#
    )
}
