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
        return w > 0 && h > 0 && w <= 8192 && h <= 8192 && (long) w * h <= 6_000_000L;
    }

    // Both codecs can round up. Use powers of two so BitmapFactory cannot round down the sample.
    int sample(boolean preview) {
        int n = 1;
        while (true) {
            int w = (width + n - 1) / n, h = (height + n - 1) / n;
            if (fits(w, h) && (!preview || Math.max(w, h) <= 1536)) return n;
            n *= 2;
        }
    }

    // Orthogonal EXIF transforms, including mirrored transpose (5) and transverse (7).
    float[] matrix() {
        int[][] axes = {{1,0,0,1}, {-1,0,0,1}, {-1,0,0,-1}, {1,0,0,-1},
                        {0,1,1,0}, {0,-1,1,0}, {0,-1,-1,0}, {0,1,-1,0}};
        int[] a = axes[orientation - 1];
        return new float[]{a[0], a[1], 0, a[2], a[3], 0, 0, 0, 1};
    }
}
