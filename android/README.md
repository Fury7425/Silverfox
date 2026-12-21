# Silverfox Android

Offline-only Android application for Silverfox built directly with the Android SDK and plain Java framework APIs (no Gradle, no AndroidX, no third-party dependencies).

## Architecture

- **Manifest & Resources**: `AndroidManifest.xml` (no network, camera, or storage permissions; `minSdk 26`, `targetSdk 35`, `extractNativeLibs="false"`) and `res/` (vector adaptive launcher icons, Silver/Dark palette colors, `values` + `values-ko`).
- **JNI Contract**: `src/org/silverfox/mobile/Native.java` (`final class Native`, loads `silverfox_mobile`, exposes `catalog`, `inspectInput`, `render` and `renderWithProgress` with wire protocol `v=1` JSON).
- **Verified Asset Promotion**: `ProfileAssets.java` reads the build-generated `manifest.sha256`, verifies every staged film/print profile (`profiles/film/*.json`, `profiles/print/*.json`), `profiles/CHANGELOG.txt`, `profiles/SPEKTRAFILM_LICENSE.txt`, and root `LICENSES.md`, and atomically promotes them into an app-private versioned directory.
- **SAF Media Handling**: `InputMedia.java` uses Storage Access Framework (`ACTION_OPEN_DOCUMENT` / `ACTION_CREATE_DOCUMENT`), enforces JPEG/PNG magic bytes, explicitly rejects RAW/DNG, and enforces a 64 MiB streaming cap into private cache.
- **Concurrency & Lifecycle**: `RenderController.java` uses a single background executor, immutable state snapshots, generation-based stale-result guarding, retained render output across rotation (`onRetainNonConfigurationInstance`), cooperative cancellation, and retry.
- **Modes & Controls**: `MainActivity.java` and `PreviewView.java` provide **Develop** (full-frame statistical preview up to 1024 px with a central 1 mm reticle) and **Inspect crystals** (central 1 mm patch at 4 µm/px, disabling Grain with an explanation), ordered physically (Camera → Film → Print), with EN/KO copy, Silver/Dark body themes, keyboard focus rings, reduced-motion respect, Reset, and Sources & About.

## Photo workflow

**Choose photo → Develop photo → Choose export size → Maximum (original) → choose a folder and tap Save in Android’s picker.** Develop shows a preview. No file is saved until the destination stream closes successfully. The confirmation uses the provider’s display name when available.

Choose one to 64 JPEG or opaque static PNG documents. The picker reads each original into private storage without modifying the provider file. A single selection opens an oriented preview.

- **Develop photo** makes a preview up to 1024 px on the long edge. The maximum export dimensions shown before and after Develop come from the oriented original. For example, a 6720 × 4480 source offers **Maximum** at 6720 × 4480 and **Save Smaller Photo** at 3360 × 2240. EXIF rotation can swap those axes. The 1680 × 1120 preview input and 1024 × 683 preview result never set the export size.
- **Maximum** renders the pristine staged file as supplied, with no sampling or automatic reduction on failure. **Save Smaller Photo** separately samples the original by a power of two, at least 2 and enough to fit a 4096 px long edge. If the decoder can round an odd axis either way, the dialog shows an upper bound and the prepared result shows the actual dimensions. A one-pixel image has only one possible size. Changing sizes keeps the prior JPEG until the new one succeeds. Cancelling or a recoverable failure leaves the choice available.
- **Inspect Crystals → Render Crystal Patch** is optional and works before or after Develop. **Save Patch** copies the existing 250 × 250 JPEG. **Keep Patch** marks it for this session without saving a file. Inspection always uses the central 1 × 1 mm on a 36 mm frame, at 4 µm per output pixel. There is no movable crop or whole-photo crystal effect. Very narrow panoramas can lack room for this square.
- Hold still with one finger to compare the sampled original at the same position and scale. A patch comparison uses the matching central square. Pinch to zoom between fit and 8×, drag to pan, and double tap to reset. Dragging, another pointer, cancellation and leaving the view end comparison. Zoom and pan only affect the display.
- Each selection has separate photo and patch results keyed by the settings that affect them. A tab change never renders, including during a job. Grain strength affects only the photo. A stock, development, exposure, print, grade or seed change invalidates both. New selections invalidate both even if the display names match. Cached exports survive a cancelled picker and a failed destination write. Missing or damaged outputs require an explicit new render.
- Crystal progress counts completed dye-layer area across native tiles. The estimate uses elapsed time since dye work began and appears after two measurements. Decoding, calibration and finishing have no measured fraction. Cancellation suppresses late output immediately. A running native call may finish before the worker takes the next job.

### Batches

**Develop batch** uses one settings snapshot and renders originals sequentially. Choose **Maximum** for each original’s oriented resolution or explicitly choose **Smaller copies** for the entire run. Each row shows the planned dimensions during rendering and actual dimensions on success. The app records individual errors and continues. **Retry remaining** offers the same size choice for unfinished items only. Reduced items have a `smaller-` filename marker. Patch batches produce only the fixed central patches.

**Review results** samples cached outputs for display and marks missing or damaged JPEGs for retry. **Save Photos ZIP** or **Save Patches ZIP** writes only successful items from that tab, with numbered names. **Edit batch** clears both sets after confirmation and retains the selected URIs. The provider is read again for a new batch run or an unfinished item.

Use a destination provider with read/write file descriptors and a fresh empty file. A failed write can leave an incomplete document. The app never truncates or deletes it. Retry picks a new destination. Rotation retains the session. Process death and cache eviction can remove results or temporary URI access.

### Grain and New sample

The circular **?** beside **New sample** explains the seed. Pressing New sample changes only the nonzero signed seed. Stock, exposure, development, paper, grade and grain strength stay fixed. The next explicit render uses that seed. Repeating identical settings at the same resolution is deterministic.

- For **Develop**, `Params.seed` enters `normal(x, y, layer, seed)` in `core/src/render.rs`. The renderer filters that noise and scales it by grain strength and the film’s grain data. Zero strength or absent grain data makes the seed immaterial to photo pixels. Preview and full-size renders use different pixel grids.
- For **Inspect Crystals**, `inspect_crystals` passes the seed through `picture_with_progress` to `Emulsion::patch` in `core/src/crystals.rs`. Layer, coat, crystal class and cell coordinates determine the Poisson draws for developed crystals. The seed changes that realization. Grain strength is ignored. The reported total crystal count comes from emulsion density and area.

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

## Release and headless checks

Run from the repository root with JDK 17 and the pinned Rust toolchain. These checks use generated images and the production host JNI library. The workflow test uses ImageIO source subsampling in place of Android BitmapFactory. It exercises separate preview, full photo and patch outputs, a mixed-size ZIP, source integrity, stale results, failed imports, cancellation, gesture math and ETA.

```bash
export CARGO_BUILD_JOBS=1 CARGO_PROFILE_RELEASE_LTO=false
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
J=android/src/org/silverfox/mobile
cargo +1.95.0 test --release --locked -p silverfox-core --no-default-features --test engine one_shot_export
cargo +1.95.0 test --release --locked -p silverfox-mobile -- --test-threads=1
cargo +1.95.0 build --release --locked -p silverfox-mobile --lib
javac --release 8 -d android/build/host "$J/Native.java" android/tests/HostSmoke.java
java -Xcheck:jni -Djava.library.path="$CARGO_TARGET_DIR/release" -cp android/build/host HostSmoke profiles
javac --release 8 -d android/build/workflow "$J"/{Native,Json,WireModels,InputMedia,PhotoImport,PhotoPlan,PhotoRender,PhotoWorkflow,RenderSettings,CrystalProgress,PreviewGesture,Strings}.java android/tests/WorkflowSmoke.java
java -Xmx256m -Xcheck:jni -Djava.awt.headless=true -Djava.library.path="$CARGO_TARGET_DIR/release" -cp android/build/workflow org.silverfox.mobile.WorkflowSmoke profiles
javac --release 8 -cp "$ANDROID_SDK_ROOT/platforms/android-35/android.jar" -d android/build/check "$J"/*.java
```

On a device, verify rotated and mirrored large JPEG/PNG sampling, maximum and smaller choices before and after a failed save, peak memory, the system picker, a stalled provider, switching modes while processing, rotation, press/release, pinch and pan inside the scroll view, TalkBack focus on **?**, and a mixed batch saved after cancelling the first destination.

## Host Swing Fallback

Interactive desktop fallback driving the same production `Native` JNI bridge, wire models, EN/KO copy, Silver/Dark palettes, and 64 MiB JPEG/PNG validator:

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

The `org.silverfox.mobile` app (version code 4, version 0.4.0) accepts JPEG and opaque static PNG files up to 64 MiB. Header checks reject dimensions above 16,384 px per axis or 64 MP, incomplete containers, alpha and animation before full pixel allocation. RAW/DNG is unsupported. Android samples preview inputs above 2048 px on the long edge by powers of two before native preview resizing. The separate before image is sampled above 1536 px. Sampled working copies use sRGB JPEG95, which can change color and fine detail. These temporary files are separate from the pristine staged input.

The mobile bridge checks metadata before decoder construction. It limits JPEG ICC segments to 4 MiB in total. PNG profiles and compressed text share a 4 MiB decompressed budget, with at most 1024 ancillary chunks per PNG. Accepted color profiles pass through unchanged to the decoder.

Android and native code use the same encoded byte, dimension and pixel limits for inspection and rendering. The maximum decoded raster is 64 million pixels at six bytes per pixel (opaque RGB16). The separate 80 MiB codec allocation setting applies to internal buffers where the decoder supports it. The app does not query phone RAM to decide eligibility.

Full statistical export releases the source and interleaved exposure buffers before halation. The kernel FFT transforms complete rows in groups and writes them directly into the transposed plane, keeping two full padded complex planes live at peak instead of three. The full image, padding, optical model, grain coordinates and JPEG quality are unchanged. Large renders can still exhaust memory or trigger process termination. A recoverable error is reported without substituting a preview or smaller export.

The v1 render request defaults to preview size. Only `statistical` accepts `"fullResolution": true`. This renders every pixel of the supplied oriented raster. The bridge rejects over-limit input before allocating the raster. Android chooses either the original or an explicitly authorized source sample, checks its dimensions and verifies that source, working and output dimensions agree. The output is an sRGB JPEG95 with orientation baked into its pixels. Camera metadata is not copied.

Silverfox models its own film-stock profiles and simulates layer exposure, halation, and development. This is independent of AaronFilm: no original camera capture, proprietary film-stock equivalence, full 14.7-billion-crystal claim, or custom inverted-wavelength stock. The bundled profile data and source notices are exposed in-app; local debug builds are not a grant to redistribute the app.
