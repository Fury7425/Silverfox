# Silverfox Android

Offline-only Android application for Silverfox built directly with the Android SDK and plain Java framework APIs (no Gradle, no AndroidX, no third-party dependencies).

## Architecture

- **Manifest & Resources**: `AndroidManifest.xml` (no network, camera, or storage permissions; `minSdk 26`, `targetSdk 35`, `extractNativeLibs="false"`) and `res/` (vector adaptive launcher icons, Silver/Dark palette colors, `values` + `values-ko`).
- **JNI Contract**: `src/org/silverfox/mobile/Native.java` (`final class Native`, loads `silverfox_mobile`, exposes `catalog`, `inspectInput`, `render` and `renderWithProgress` with wire protocol `v=1` JSON).
- **Verified Asset Promotion**: `ProfileAssets.java` reads the build-generated `manifest.sha256`, verifies every staged film/print profile (`profiles/film/*.json`, `profiles/print/*.json`), `profiles/CHANGELOG.txt`, `profiles/SPEKTRAFILM_LICENSE.txt`, and root `LICENSES.md`, and atomically promotes them into an app-private versioned directory.
- **SAF Media Handling**: `InputMedia.java` uses Storage Access Framework (`ACTION_OPEN_DOCUMENT` / `ACTION_CREATE_DOCUMENT`), enforces JPEG/PNG magic bytes, explicitly rejects RAW/DNG, and enforces a 20 MiB streaming cap into private cache.
- **Concurrency & Lifecycle**: `RenderController.java` uses a single background executor, immutable state snapshots, generation-based stale-result guarding, retained render output across rotation (`onRetainNonConfigurationInstance`), cooperative cancellation, and retry.
- **Modes & Controls**: `MainActivity.java` and `PreviewView.java` provide **Develop** (full-frame statistical preview up to 1024 px with a central 1 mm reticle) and **Inspect crystals** (central 1 mm patch at 4 µm/px, disabling Grain with an explanation), ordered physically (Camera → Film → Print), with EN/KO copy, Silver/Dark body themes, keyboard focus rings, reduced-motion respect, Reset, and Sources & About.

## Photo workflow

- Choose up to 64 documents. A single selection shows an oriented preview. Choose **Develop photo** or **Preview crystals** to render. Tabs never start work and preserve the current result, even while processing. Editing film settings invalidates it.
- Hold the image for the sampled original, framed to the central 1 mm square for an inspection. **Apply crop** enables saving the existing 250 × 250 JPEG. Switching back to Develop and explicitly processing uses the full staged input with the selected settings.
- Crystal progress counts finished dye-layer area across the native tiles. The estimate uses elapsed time since dye work began and appears after two measurements. Calibration, decoding and finishing have no measured fraction. Cancellation suppresses late output immediately. A running native call may finish before the worker takes the next job.
- A batch uses one settings snapshot and processes one input at a time. Choose whether to reduce or skip oversized inputs. **Review results** loads individual successes from disk. **Retry remaining** leaves completed files intact and uses the original settings. Apply crystal crops before exporting. **Save ZIP** writes successful JPEGs with numbered names through the system picker. **Edit batch** clears results after confirmation and retains the selected URIs.
- Cancelling the save picker or failing to write leaves the results available. Retry picks a fresh destination. Use a provider that supports read/write file descriptors and reports a new empty file. A failed provider write may leave an incomplete document. The app never truncates or deletes it. Batch URIs and results live for the current session, including rotation. They are not durable across process death or cache eviction.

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

The workflow suite uses production JNI with synthetic images to exercise generation changes, inspection acceptance, mixed batches, ZIP failure/retry, sample limits, orientation transforms and ETA. Run from the repository root after the host library build above.

```sh
J=android/src/org/silverfox/mobile
javac --release 8 -d android/build/workflow "$J"/{Native,Json,WireModels,InputMedia,PhotoImport,PhotoPlan,PhotoWorkflow,RenderSettings,CrystalProgress}.java android/tests/WorkflowSmoke.java
java -Xcheck:jni -Djava.library.path=target/release -cp android/build/workflow org.silverfox.mobile.WorkflowSmoke profiles
CARGO_BUILD_JOBS=1 cargo +1.95.0 test --release --locked -p silverfox-mobile -- --test-threads=1
```

On Android, also check process recreation with the picker open (latest selection loads once without rendering), cancellation of a stalled provider pipe followed by a fresh selection, picker cancellation and reselect after two corrupt files, rotated and mirrored large JPEG/PNG sampling, press/release and scroll cancellation, rotation mid-render, Apply across tabs, and a mixed batch saved to local storage after cancelling the first destination.

## Host Swing Fallback

Interactive desktop fallback driving the same production `Native` JNI bridge, wire models, EN/KO copy, Silver/Dark palettes, and 20 MiB JPEG/PNG validator:

```sh
javac -source 8 -target 8 -d /tmp/sf-host \
  android/src/org/silverfox/mobile/Native.java \
  android/src/org/silverfox/mobile/Json.java \
  android/src/org/silverfox/mobile/WireModels.java \
  android/src/org/silverfox/mobile/RenderSettings.java \
  android/src/org/silverfox/mobile/PhotoWorkflow.java \
  android/src/org/silverfox/mobile/Strings.java \
  android/src/org/silverfox/mobile/ThemePalette.java \
  android/src/org/silverfox/mobile/InputMedia.java \
  android/host/HostPreviewApp.java

java -Djava.library.path=target/release -cp /tmp/sf-host HostPreviewApp profiles
```

## Scope and limits

The mobile build accepts finished JPEG and opaque, static PNG images up to 20 MiB each. The renderer accepts up to 6 megapixels and 8192 pixels per dimension. A header-only preflight accepts up to 64 megapixels and 16384 pixels per side for optional sampling. With consent, Android decodes a power-of-two sample, applies EXIF orientation and saves an sRGB JPEG95 working copy in private cache. This can change color and fine detail. The source stays untouched. RAW/DNG needs separate mobile decoder and device validation; the desktop default RAW support is unchanged. Development is a 1024 px maximum full-image preview. Crystal inspection is an exportable **central 1 × 1 mm** crop with **4 µm output pixels** (250 × 250), not a full-frame crystal render. High-resolution inputs temporarily require full-image decode and linear-light buffers before downsampling; ARM64 memory and latency must be measured on-device.

Silverfox models its own film-stock profiles and simulates layer exposure, halation, and development. This is independent of AaronFilm: no original camera capture, proprietary film-stock equivalence, full 14.7-billion-crystal claim, or custom inverted-wavelength stock. The bundled profile data and source notices are exposed in-app; local debug builds are not a grant to redistribute the app.
