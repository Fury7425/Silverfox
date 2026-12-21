package org.silverfox.mobile;

import java.util.Map;

/** Header-only decisions shared by the Android decoder and synthetic host tests. */
final class PhotoPlan {
    final int width, height, orientation;
    final boolean oversized;

    PhotoPlan(String header) throws WireModels.WireException {
        Map<String, Object> fields = WireModels.parseEnvelope(header);
        width = Json.reqInt(fields, "width");
        height = Json.reqInt(fields, "height");
        orientation = Json.reqInt(fields, "orientation");
        oversized = Json.reqBoolean(fields, "oversized");
        if (width <= 0 || height <= 0 || width > 16384 || height > 16384
                || (long) width * height > 64_000_000L || orientation < 1 || orientation > 8
                || oversized == fits(width, height)) {
            throw new WireModels.WireException("bad_header", "Invalid image dimensions or orientation");
        }
    }

    static boolean fits(int w, int h) {
        return w > 0 && h > 0 && w <= 8192 && h <= 8192 && (long) w * h <= 12_500_000L;
    }

    static final long MIB = 1024L * 1024L;

    // Native allocations are outside the Java heap. Reserve OS headroom, cap by
    // physical RAM and memory class, and never promise a minimum under pressure.
    static long budget(long available, long threshold, long total, int memoryClass, boolean lowRam) {
        long spare = Math.max(0, available - Math.max(threshold, 128 * MIB));
        return Math.min(Math.min(spare / 2, total / 5),
                Math.min((lowRam ? 256 : 1536) * MIB, memoryClass * 4L * MIB));
    }

    // Core holds linear RGB, layer planes and up to three padded complex FFT
    // buffers. Include aspect-dependent halo padding even for thin panoramas.
    static long estimate(int w, int h) {
        long pad = (Math.max(w, h) + 7L) / 8; // both borders, 125 µm base at 36 mm
        return 96 * MIB + 64L * w * h + 32L * (w + pad) * (h + pad);
    }

    int orientedWidth() { return orientation >= 5 ? height : width; }
    int orientedHeight() { return orientation >= 5 ? width : height; }

    // Supply at least 1024 pixels to the native resizer whenever the source has them.
    int previewSample() { return sampleToFit(2048); }
    int beforeSample() { return sampleToFit(1536); }

    private int sampleToFit(int edge) {
        int n = 1;
        while (Math.max(width, height) > edge * n) n *= 2;
        return n;
    }

    // Round both axes up for planning. A zero means even a small export
    // should wait for memory. No caller may treat it as a decoder sample.
    int exportSample(long bytes) { return exportSample(bytes, 1); }

    int exportSample(long bytes, int minimum) {
        for (int n = minimum; n > 0 && n <= 16384; n *= 2) {
            int w = (width + n - 1) / n, h = (height + n - 1) / n;
            if (fits(w, h) && estimate(w, h) <= bytes) return n;
            if (Math.max(w, h) <= 512) break;
        }
        return 0;
    }

    // Progressive codecs can need source-sized scratch space even with
    // inSampleSize. Account for it before asking Android to decode pixels.
    boolean canSample(long bytes) {
        return bytes >= 48 * MIB + 6L * width * height;
    }

    boolean canRenderFull(long bytes) {
        return canSample(bytes) && exportSample(bytes) == 1;
    }

    // A native allocation limit must not lead to retrying the same size.
    int smallerAfterLimit(int current) {
        return current > 0 && Math.max(width, height) > current * 512 ? current * 2 : 0;
    }

    static final int SKIP = -1;
    int batchSample(long bytes, boolean allowSmaller) {
        int factor = exportSample(bytes);
        return factor > 1 && !allowSmaller ? SKIP : factor;
    }

    boolean validSample(int n, int w, int h) {
        return n >= 1 && n <= 16384 && (n & (n - 1)) == 0 && fits(w, h)
                && w >= orientedWidth() / n && w <= (orientedWidth() + n - 1) / n
                && h >= orientedHeight() / n && h <= (orientedHeight() + n - 1) / n;
    }

    // Orthogonal EXIF transforms, including mirrored transpose (5) and transverse (7).
    float[] matrix() {
        int[][] axes = {{1,0,0,1}, {-1,0,0,1}, {-1,0,0,-1}, {1,0,0,-1},
                        {0,1,1,0}, {0,-1,1,0}, {0,-1,-1,0}, {0,1,-1,0}};
        int[] a = axes[orientation - 1];
        return new float[]{a[0], a[1], 0, a[2], a[3], 0, 0, 0, 1};
    }
}
