# Silverfox Android (Astra Plain-Framework UI)

Offline-only Android application for Silverfox built directly with the Android SDK and plain Java framework APIs (no Gradle, no AndroidX, no third-party dependencies).

## Architecture

- **Manifest & Resources**: `AndroidManifest.xml` (no network, camera, or storage permissions; `minSdk 26`, `targetSdk 35`, `extractNativeLibs="false"`) and `res/` (vector adaptive launcher icons, Silver/Dark palette colors, `values` + `values-ko`).
- **JNI Contract**: `src/org/silverfox/mobile/Native.java` (`final class Native`, loads `silverfox_mobile`, exposes `catalog(String)` and `render(String, String, String, String)` with wire protocol `v=1` JSON).
- **Verified Asset Promotion**: `ProfileAssets.java` reads the build-generated `manifest.sha256`, verifies every staged film/print profile (`profiles/film/*.json`, `profiles/print/*.json`), `profiles/CHANGELOG.txt`, `profiles/SPEKTRAFILM_LICENSE.txt`, and root `LICENSES.md`, and atomically promotes them into an app-private versioned directory.
- **SAF Media Handling**: `InputMedia.java` uses Storage Access Framework (`ACTION_OPEN_DOCUMENT` / `ACTION_CREATE_DOCUMENT`), enforces JPEG/PNG magic bytes, explicitly rejects RAW/DNG, and enforces a 20 MiB streaming cap into private cache.
- **Concurrency & Lifecycle**: `RenderController.java` uses a single background executor, immutable state snapshots, generation-based stale-result guarding, retained render output across rotation (`onRetainNonConfigurationInstance`), cooperative cancellation, and retry.
- **Modes & Controls**: `MainActivity.java` and `PreviewView.java` provide **Develop** (full-frame statistical preview up to 1024 px with a central 1 mm reticle) and **Inspect crystals** (central 1 mm patch at 4 µm/px, disabling Grain with an explanation), ordered physically (Camera → Film → Print), with EN/KO copy, Silver/Dark body themes, keyboard focus rings, reduced-motion respect, Reset, and Sources & About.

## Building the APK (`android/build.sh`)

Prerequisites:
- Pinned **JDK 17** (`JAVA_HOME` or `SILVERFOX_JDK17`) compiling Java 8 bytecode
- **Android SDK** (`ANDROID_SDK_ROOT`) with **Platform 35** and **Build-Tools 35.0.0** installed after explicit human acceptance of Android SDK license terms (`$ANDROID_SDK_ROOT/licenses/android-sdk-license` — never auto-accepted or bypassed by `build.sh`)
- Actual **NDK r29 ARM64** `libsilverfox_mobile.so` at `target/aarch64-linux-android/release/libsilverfox_mobile.so` (or via `SILVERFOX_SO=/path/to/libsilverfox_mobile.so`)

```sh
./android/build.sh
```

Output: `android/build/Silverfox-debug.apk` (16 KiB page-aligned via `zipalign -P 16` and signed with a debug keystore kept outside the tracked repository under `${XDG_DATA_HOME:-$HOME/.local/share}/silverfox-android/debug.keystore`).

## Host JVM Smoke Test

Tests the production `org.silverfox.mobile.Native` JNI bridge against a synthetic generated PNG in both `statistical` and `crystal` modes plus wire error handling (no mock runtime):

```sh
javac -source 8 -target 8 -d /tmp/sf-smoke \
  android/src/org/silverfox/mobile/Native.java \
  android/tests/HostSmoke.java

java -Djava.library.path=target/release -cp /tmp/sf-smoke HostSmoke profiles
```

## Host Swing Fallback

Interactive desktop fallback driving the same production `Native` JNI bridge, wire models, EN/KO copy, Silver/Dark palettes, and 20 MiB JPEG/PNG validator:

```sh
javac -source 8 -target 8 -d /tmp/sf-host \
  android/src/org/silverfox/mobile/Native.java \
  android/src/org/silverfox/mobile/Json.java \
  android/src/org/silverfox/mobile/WireModels.java \
  android/src/org/silverfox/mobile/Strings.java \
  android/src/org/silverfox/mobile/ThemePalette.java \
  android/src/org/silverfox/mobile/InputMedia.java \
  android/host/HostPreviewApp.java

java -Djava.library.path=target/release -cp /tmp/sf-host HostPreviewApp profiles
```
