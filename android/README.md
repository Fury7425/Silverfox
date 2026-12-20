# Silverfox Android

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
- **NDK r29** (`29.0.14206865`) and **Rust 1.95.0**, with an actual ARM64 `libsilverfox_mobile.so` at `target/aarch64-linux-android/release/libsilverfox_mobile.so` (or via `SILVERFOX_SO`)

On a Linux x86-64 build machine, after reviewing and accepting the SDK terms yourself, install `platforms;android-35`, `build-tools;35.0.0`, and `ndk;29.0.14206865` in `ANDROID_SDK_ROOT`. With the JDK and Rust toolchain available:

```sh
rustup target add --toolchain 1.95.0 aarch64-linux-android
export ANDROID_NDK_HOME="$ANDROID_SDK_ROOT/ndk/29.0.14206865"
export CARGO_TARGET_AARCH64_LINUX_ANDROID_LINKER="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin/aarch64-linux-android26-clang"
CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_LTO=false \
  cargo +1.95.0 build --release --locked -p silverfox-mobile --lib --target aarch64-linux-android
./android/build.sh
```

Output: `android/build/Silverfox-debug.apk` (16 KiB page-aligned via `zipalign -P 16` and signed with a debug keystore kept outside the tracked repository under `${XDG_DATA_HOME:-$HOME/.local/share}/silverfox-android/debug.keystore`).

## Host JVM Smoke Test

Tests the production `org.silverfox.mobile.Native` JNI bridge against a synthetic generated PNG in both `statistical` and `crystal` modes plus wire error handling (no mock runtime):

```sh
CARGO_BUILD_JOBS=1 cargo +1.95.0 build --release --locked -p silverfox-mobile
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

## Scope and limits

The mobile build accepts finished JPEG and PNG images only (20 MiB, 6 megapixels, 8192 pixels per dimension). RAW/DNG needs separate mobile decoder and device validation; the desktop default RAW support is unchanged. Development is a 1024 px maximum full-image preview. Crystal inspection is an exportable **central 1 × 1 mm** crop with **4 µm output pixels** (250 × 250), not a full-frame crystal render. High-resolution inputs temporarily require full-image decode and linear-light buffers before downsampling; ARM64 memory and latency must be measured on-device.

Silverfox models its own film-stock profiles and simulates layer exposure, halation, and development. This is independent of AaronFilm: no original camera capture, proprietary film-stock equivalence, full 14.7-billion-crystal claim, or custom inverted-wavelength stock. The bundled profile data and source notices are exposed in-app; local debug builds are not a grant to redistribute the app.
