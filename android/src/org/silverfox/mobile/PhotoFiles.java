package org.silverfox.mobile;

import android.content.ContentResolver;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.ColorSpace;
import android.graphics.Matrix;
import android.net.Uri;
import android.os.ParcelFileDescriptor;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.FileOutputStream;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;

/** Worker-only SAF operations. Only the private staged copy can be replaced by a sample. */
final class PhotoFiles {
    private PhotoFiles() {}

    static String displayName(ContentResolver resolver, Uri uri) {
        try (Cursor c = resolver.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null)) {
            if (c != null && c.moveToFirst()) {
                int index = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (index >= 0 && !c.isNull(index)) {
                    String name = c.getString(index);
                    if (name != null && name.length() <= 256) return name;
                }
            }
        } catch (RuntimeException ignored) {
            // Optional provider metadata. Readability is determined by the actual stream.
        }
        return null;
    }

    static InputMedia.StagedInput stage(ContentResolver resolver, Uri uri, File dir) throws IOException {
        if (!"content".equals(uri.getScheme())) throw new IOException("Expected a document URI");
        String mime = null;
        try {
            mime = resolver.getType(uri);
        } catch (RuntimeException ignored) {}
        if (mime != null && mime.length() > 256) mime = null;
        String name = displayName(resolver, uri);
        InputMedia.StagedInput input = null;
        try (InputStream in = resolver.openInputStream(uri)) {
            input = InputMedia.stageToPrivateCache(in, dir, name, mime, -1);
            return input;
        } catch (IOException | RuntimeException e) {
            if (input != null) input.file.delete();
            throw e;
        }
    }

    static PhotoPlan inspect(File file) throws WireModels.WireException {
        return new PhotoPlan(Native.inspectInput(file.getAbsolutePath()));
    }

    static Bitmap decode(File file, PhotoPlan plan, boolean preview) throws IOException {
        String path = file.getAbsolutePath();
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inJustDecodeBounds = true;
        BitmapFactory.decodeFile(path, opts);
        if (opts.outWidth != plan.width || opts.outHeight != plan.height
                || !("image/jpeg".equals(opts.outMimeType) || "image/png".equals(opts.outMimeType))) {
            throw new IOException("Image headers disagree");
        }
        opts.inJustDecodeBounds = false;
        opts.inScaled = false;
        opts.inSampleSize = plan.sample(preview);
        opts.inPreferredColorSpace = ColorSpace.get(ColorSpace.Named.SRGB);
        Bitmap pixels = BitmapFactory.decodeFile(path, opts);
        if (pixels == null) throw new IOException("Cannot decode photo");
        Bitmap oriented = null;
        try {
            if (!PhotoPlan.fits(pixels.getWidth(), pixels.getHeight())
                    || pixels.getWidth() > (plan.width + opts.inSampleSize - 1) / opts.inSampleSize
                    || pixels.getHeight() > (plan.height + opts.inSampleSize - 1) / opts.inSampleSize) {
                throw new IOException("Decoder exceeded sample limits");
            }
            Matrix matrix = new Matrix();
            matrix.setValues(plan.matrix());
            oriented = Bitmap.createBitmap(pixels, 0, 0, pixels.getWidth(), pixels.getHeight(), matrix, false);
            return oriented;
        } finally {
            if (oriented != pixels) pixels.recycle();
        }
    }

    static File reduce(File original, PhotoPlan plan) throws IOException, WireModels.WireException {
        File copy = File.createTempFile("sample-", ".jpg", original.getParentFile());
        boolean success = false;
        try {
            Bitmap pixels = decode(original, plan, false);
            try (FileOutputStream out = new FileOutputStream(copy)) {
                if (!pixels.compress(Bitmap.CompressFormat.JPEG, 95, out)) throw new IOException("Sample failed");
            } finally {
                pixels.recycle();
            }
            PhotoPlan result = inspect(copy);
            if (result.oversized || result.orientation != 1) throw new IOException("Invalid sample");
            success = true;
            return copy;
        } finally {
            if (!success) copy.delete();
        }
    }

    // Browsing a finished batch must not depend on the provider returning the same
    // bytes again. Keep small, already oriented previews on disk alongside the results.
    static File cachePreview(File dir, Bitmap bitmap) {
        File preview = null;
        try {
            preview = File.createTempFile("before-", ".jpg", dir);
            try (FileOutputStream out = new FileOutputStream(preview)) {
                if (!bitmap.compress(Bitmap.CompressFormat.JPEG, 92, out)) throw new IOException();
            }
            return preview;
        } catch (IOException | RuntimeException e) {
            if (preview != null) preview.delete();
            return null; // Low cache space should not prevent exporting a completed image.
        }
    }

    // ACTION_CREATE_DOCUMENT supplies a fresh document. Never truncate an existing file,
    // including when a provider returns a previous, partially written destination on retry.
    static OutputStream createEmpty(ContentResolver resolver, Uri uri) throws IOException {
        if (!"content".equals(uri.getScheme())) throw new IOException("Expected a new document");
        ParcelFileDescriptor fd = resolver.openFileDescriptor(uri, "rw");
        if (fd == null) throw new IOException("Cannot open destination");
        if (fd.getStatSize() != 0) {
            fd.close();
            throw new IOException("Choose a new, empty file on local storage");
        }
        return new ParcelFileDescriptor.AutoCloseOutputStream(fd);
    }
}
