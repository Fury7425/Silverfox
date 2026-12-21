package org.silverfox.mobile;

import java.awt.image.BufferedImage;
import java.io.*;
import java.nio.file.Files;
import java.security.MessageDigest;
import java.util.Arrays;
import java.util.Locale;
import java.util.zip.ZipFile;
import javax.imageio.ImageIO;
import javax.imageio.ImageReader;
import javax.imageio.stream.ImageInputStream;
import org.silverfox.mobile.PhotoWorkflow.Item;
import org.silverfox.mobile.PhotoWorkflow.Status;

/** Host-only readback through the production JNI library. All fixtures stay outside Git. */
public final class SensorSmoke {
    private static final String A7 = "250784580ea527442c09004417bb0eead484f2bf3ee8f9121a776ac65bb50d0f";
    private static final RenderSettings STOCK = new RenderSettings("statistical",
            "vision3_500t_no_remjet", 0, 0, 0, null, 0, 9);
    private static String profiles;
    private static File dir;

    private static void check(boolean ok, String detail) {
        if (!ok) throw new AssertionError(detail);
    }

    private static String hash(File file) throws Exception {
        MessageDigest digest = MessageDigest.getInstance("SHA-256");
        try (InputStream stream = new FileInputStream(file)) {
            byte[] block = new byte[65536];
            int n;
            while ((n = stream.read(block)) > 0) digest.update(block, 0, n);
        }
        StringBuilder out = new StringBuilder();
        for (byte b : digest.digest()) out.append(String.format(Locale.ROOT, "%02x", b & 255));
        return out.toString();
    }

    private static void jpeg(File path, int width, int height) throws Exception {
        try (ImageInputStream stream = ImageIO.createImageInputStream(path)) {
            ImageReader reader = ImageIO.getImageReaders(stream).next();
            try {
                reader.setInput(stream);
                check("JPEG".equalsIgnoreCase(reader.getFormatName())
                        && reader.getWidth(0) == width && reader.getHeight(0) == height, path.toString());
                javax.imageio.ImageReadParam sample = reader.getDefaultReadParam();
                sample.setSourceSubsampling(8, 8, 0, 0);
                check(reader.read(0, sample) != null, "cannot read JPEG");
            } finally { reader.dispose(); }
        }
    }

    private static WireModels.RenderResult render(File input, File output, RenderSettings settings,
                                                   boolean export, boolean small) throws Exception {
        PhotoPlan header = new PhotoPlan(Native.inspectInput(input.getPath()));
        int factor = export ? header.exportSample(small) : header.previewSample();
        return PhotoRender.render(profiles, input, output, settings, header, export, factor,
                (original, plan, n) -> {
                    check(plan.sensor == null, "RAW reached bitmap sampler");
                    return WorkflowSmoke.subsample(original, plan, n);
                }, null);
    }

    private static double mean(BufferedImage image, boolean near) {
        double sum = 0;
        int count = 0;
        for (int y = 0; y < image.getHeight(); y++) for (int x = 0; x < image.getWidth(); x++) {
            double r = Math.hypot(x - 512, y - 288);
            if (near ? r >= 12 && r <= 35 : r >= 250) {
                sum += (image.getRGB(x, y) >> 16) & 255;
                count++;
            }
        }
        return sum / count;
    }

    private static void halation(File input) throws Exception {
        String legacy = STOCK.toWireRequest().toJson().replace(",\"halation\":1.0", "");
        check(!legacy.contains("halation"), legacy);
        File old = new File(dir, "legacy.jpg");
        WireModels.RenderResult.parseResponse(Native.render(profiles, input.getPath(), old.getPath(), legacy));
        double previous = -1, background = -1;
        for (int strength : new int[]{0, 1, 5}) {
            File out = new File(dir, "lamp-" + strength + ".jpg");
            render(input, out, STOCK.withHalation(strength), false, false);
            if (strength == 1) check(hash(out).equals(hash(old)), "v1 default changed");
            BufferedImage image = ImageIO.read(out);
            double red = mean(image, true), far = mean(image, false);
            System.out.printf(Locale.ROOT, "%dx lamp %.2f background %.2f%n", strength, red, far);
            check(red > previous && (background < 0 || Math.abs(far - background) < 1), "halation readback");
            previous = red;
            background = far;
        }
        for (String value : new String[]{"-0.1", "5.01", "null", "1e999", "NaN"}) {
            String bad = legacy.substring(0, legacy.length()-1) + ",\"halation\":" + value + "}";
            check(Native.render(profiles, input.getPath(), old.getPath(), bad).contains("BAD_REQUEST"), bad);
        }
        for (boolean smaller : new boolean[]{false,true}) {
            File a = new File(dir, "lamp-export-" + smaller + ".jpg");
            File b = new File(dir, "lamp-stock-" + smaller + ".jpg");
            render(input, a, STOCK.withHalation(5), true, smaller);
            render(input, b, STOCK, true, smaller);
            check(!hash(a).equals(hash(b)), "export ignored halation");
            jpeg(a, smaller ? 512 : 1024, smaller ? 288 : 576);
        }
        PhotoWorkflow.Session session = new PhotoWorkflow.Session();
        session.reset(1);
        session.select(STOCK);
        long photo = session.photo.generation, patch = session.patch.generation;
        session.select(STOCK.withHalation(5));
        check(photo != session.photo.generation && patch == session.patch.generation, "cache identity");
        check(session.photo.settings.newSample().halation == 5
                && session.patch.settings.toWireRequest().toJson().contains("\"halation\":1.0"), "patch independence");
        PhotoWorkflow.Comparison<String> comparison = new PhotoWorkflow.Comparison<>();
        long first = comparison.begin(), next = comparison.begin();
        check(!comparison.finish(first, "old", "old") && comparison.active(next), "late slider result");
        check(comparison.finish(next, "stock", "five") && !comparison.finish(first, "old", "old")
                && "five".equals(comparison.selected), "comparison overwritten");
        long cancelled = comparison.begin();
        comparison.clear();
        check(!comparison.finish(cancelled, "old", "old") && comparison.selected == null, "selection changed");
    }

    private static void streamCap() throws Exception {
        InputStream huge = new InputStream() {
            public int read() { return 0; }
            public int read(byte[] data, int offset, int len) {
                data[offset] = data[offset+1] = 73;
                data[offset+2] = 42;
                data[offset+3] = 0;
                return len;
            }
        };
        try {
            InputMedia.stageToPrivateCache(huge, dir, "photo.png", "image/png", 12);
            throw new AssertionError("unbounded RAW stream");
        } catch (InputMedia.MediaException e) {
            check(e.kind == InputMedia.ErrorKind.TOO_LARGE && e.getMessage().contains("96"), "RAW cap");
        }
    }

    private static void sensor(File source, PhotoPlan plan, boolean arw) throws Exception {
        int w = arw ? 6000 : 768, h = arw ? 4000 : 1280;
        int pw = arw ? 1024 : 614, ph = arw ? 683 : 1024;
        check(plan.orientedWidth() == w && plan.orientedHeight() == h && (arw ? "ARW" : "DNG").equals(plan.sensor),
                "wrong active crop or orientation");
        File before = new File(dir, plan.sensor + "-before.jpg");
        WireModels.parseEnvelope(Native.sensorPreview(source.getPath(), before.getPath()));
        jpeg(before, pw, ph);
        if (!arw) {
            BufferedImage image = ImageIO.read(before);
            check((image.getRGB(300, 900) & 255) > (image.getRGB(300, 100) & 255) + 60, "CFA rotation");
        }
        File developed = new File(dir, plan.sensor + "-develop.jpg");
        render(source, developed, STOCK.withHalation(5), false, false);
        jpeg(developed, pw, ph);
        File max = new File(dir, plan.sensor + "-max.jpg");
        render(source, max, STOCK.withHalation(5), true, false);
        jpeg(max, w, h);
        if (arw) {
            // On a private test copy only, destroy both JPEG payloads in CC0 item 2414.
            File stripped = new File(dir, "no-previews.raw");
            Files.copy(source.toPath(), stripped.toPath(), java.nio.file.StandardCopyOption.REPLACE_EXISTING);
            try (RandomAccessFile copy = new RandomAccessFile(stripped, "rw")) {
                copy.seek(151714); copy.write(new byte[1150105]);
                copy.seek(43242); copy.write(new byte[10456]);
            }
            File repeat = new File(dir, "no-previews.jpg");
            render(stripped, repeat, STOCK.withHalation(5), false, false);
            check(hash(repeat).equals(hash(developed)), "embedded preview affected Develop");
            Files.delete(stripped.toPath());
        }
        System.out.println(plan.sensor + " preview " + pw + "x" + ph + ", Max " + w + "x" + h);
    }

    public static void main(String[] args) throws Exception {
        profiles = args[0];
        File fixtures = new File(args[1]), sony = new File(args[2]);
        dir = new File(args[3]);
        check(dir.mkdirs() || dir.isDirectory(), "scratch directory");
        check(A7.equals(hash(sony)), "unexpected ARW");
        streamCap();
        File lamp = new File(fixtures, "night.png");
        halation(lamp);
        for (String bad : new String[]{"cycle", "huge", "short", "outside", "crop", "jpeg", "black", "planes", "phase"}) {
            File file = new File(fixtures, bad + ".dng");
            String inspected = Native.inspectInput(file.getPath());
            String rendered = Native.render(profiles, file.getPath(), new File(dir, "bad.jpg").getPath(),
                    STOCK.toWireRequest().toJson());
            check(inspected.contains("\"ok\":false") && rendered.contains("\"ok\":false"), bad);
        }
        File[] sources = {new File(fixtures, "plain.tiff"), new File(fixtures, "rotated.dng"),
                new File(fixtures, "mislabeled.arw"), sony, new File(fixtures, "outside.dng"), lamp};
        PhotoWorkflow batch = new PhotoWorkflow();
        batch.reset(sources.length);
        batch.edit(STOCK.withHalation(5));
        long id = batch.start(false);
        for (int i = 0; i < sources.length; i++) {
            File original = sources[i];
            String initial = hash(original);
            File file;
            try (InputStream in = new FileInputStream(original)) {
                file = InputMedia.stageToPrivateCache(in, dir, i == 5 ? "wrong.arw" : "wrong.jpg",
                        "application/octet-stream", 0).file;
            }
            try {
                PhotoPlan plan = new PhotoPlan(Native.inspectInput(file.getPath()));
                check(i % 2 == 1, "accepted a non-sensor TIFF");
                if (i != 5) sensor(file, plan, i == 3);
                File out = new File(dir, i + "-smaller.jpg");
                WireModels.RenderResult result = render(file, out, batch.request, true, true);
                jpeg(out, plan.orientedWidth() / 2, plan.orientedHeight() / 2);
                if (i == 5) check(hash(out).equals(hash(new File(dir, "lamp-export-true.jpg"))), "batch setting");
                check(batch.record(id, i, new Item(original.getName(), Status.REDUCED, out, "", null, result)), "batch success");
            } catch (WireModels.WireException error) {
                check(i % 2 == 0 && "INPUT".equals(error.code), error.toString());
                batch.record(id, i, new Item(original.getName(), Status.FAILED, null, error.getMessage()));
            }
            check(initial.equals(hash(original)) && initial.equals(hash(file)), "source modified");
            System.out.println(original.getName() + " " + initial + " " + batch.snapshot().get(i).status);
            Files.delete(file.toPath());
        }
        batch.finish(id, false);
        check(batch.successes() == 3, "mixed results");
        File zip = new File(dir, "mixed.zip");
        PhotoWorkflow.writeAndClose(batch.snapshot(), batch.request, new FileOutputStream(zip));
        try (ZipFile saved = new ZipFile(zip)) { check(saved.size() == 3, "ZIP success count"); }
        System.out.println("SensorSmoke passed");
    }
}
