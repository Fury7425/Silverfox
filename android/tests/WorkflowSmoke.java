package org.silverfox.mobile;

import java.awt.image.BufferedImage;
import java.io.ByteArrayInputStream;
import java.io.ByteArrayOutputStream;
import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.Arrays;
import java.util.HashSet;
import java.util.Set;
import java.util.concurrent.CountDownLatch;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.TimeUnit;
import java.util.zip.ZipEntry;
import java.util.zip.ZipInputStream;
import javax.imageio.ImageIO;

import org.silverfox.mobile.PhotoWorkflow.Item;
import org.silverfox.mobile.PhotoWorkflow.Status;

/** Runs on a host JDK against production workflow code and JNI, without an Android runtime. */
public final class WorkflowSmoke {
    private static void check(boolean ok, String label) {
        if (!ok) throw new AssertionError(label);
    }

    public static void main(String[] args) throws Exception {
        Path dir = Files.createTempDirectory("silverfox-workflow");
        try {
            testSamples();
            testTiming();
            byte[] photo = fixture();
            testStreams(dir, photo);
            testProviderCancellation(dir, photo);
            testCacheSweep(dir);
            testProgressiveJpeg(dir);
            testGenerations(dir);
            testBatch(dir, args[0], photo);
            System.out.println("WorkflowSmoke passed: samples, JPEG, ETA, streams, cancellation, cache, generations, batch, ZIP retry");
        } finally {
            for (File file : dir.toFile().listFiles()) Files.delete(file.toPath());
            Files.delete(dir);
        }
    }

    private static PhotoPlan header(int w, int h, int orientation) throws Exception {
        return new PhotoPlan("{\"v\":1,\"ok\":true,\"width\":" + w + ",\"height\":" + h
                + ",\"orientation\":" + orientation + ",\"oversized\":" + !PhotoPlan.fits(w, h) + "}");
    }

    private static void testSamples() throws Exception {
        check(header(3000, 2000, 1).sample(false) == 1, "exact 6 MP");
        for (int[] dimensions : new int[][]{{3001, 2000}, {9000, 100}, {7999, 8001}, {4032, 3024}}) {
            PhotoPlan plan = header(dimensions[0], dimensions[1], 6);
            int n = plan.sample(false);
            check(n >= 2 && (n & (n - 1)) == 0, "power of two sample");
            check(PhotoPlan.fits((plan.width + n - 1) / n, (plan.height + n - 1) / n), "round up");
            check(plan.sample(true) >= n, "bounded preview");
        }
        int[][] expected = {{2,3}, {-2,3}, {-2,-3}, {2,-3}, {3,2}, {-3,2}, {-3,-2}, {3,-2}};
        for (int i = 1; i <= 8; i++) {
            float[] matrix = header(3001, 2000, i).matrix();
            check(2 * matrix[0] + 3 * matrix[1] == expected[i - 1][0]
                    && 2 * matrix[3] + 3 * matrix[4] == expected[i - 1][1], "EXIF " + i);
        }
        for (int width : new int[]{0, -1, Integer.MAX_VALUE, 16385}) {
            try {
                header(width, 1, 1);
                throw new AssertionError("hostile dimension");
            } catch (WireModels.WireException expectedError) {}
        }
    }

    private static void testTiming() {
        CrystalProgress progress = new CrystalProgress();
        check(progress.fraction < 0 && progress.seconds < 0, "unknown before computation");
        progress.update(0, 10000);
        progress.update(.1, 11000);
        check(progress.seconds < 0, "insufficient evidence");
        progress.update(.25, 12000);
        check(progress.seconds == 6, "exclude setup");
        progress.update(.5, 16000);
        check(progress.seconds == 6, "adapt to slower tiles");
        progress.update(.4, 17000);
        progress.update(Double.NaN, 18000);
        check(progress.fraction == .5, "reject regressions");
        progress.update(1, 19000);
        check(progress.seconds < 0, "unknown while finishing");
    }

    private static byte[] fixture() throws IOException {
        BufferedImage image = new BufferedImage(96, 48, BufferedImage.TYPE_INT_RGB);
        for (int x = 0; x < 96; x++) image.setRGB(x, 12, x * 123456);
        ByteArrayOutputStream bytes = new ByteArrayOutputStream();
        ImageIO.write(image, "png", bytes);
        return bytes.toByteArray();
    }

    private static void testStreams(Path dir, byte[] bytes) throws Exception {
        File cache = dir.toFile();
        for (int i = 0; i < 3; i++) {
            try {
                InputMedia.stageToPrivateCache(new ByteArrayInputStream(new byte[17]), cache, "fake.jpg", "image/jpeg", 0);
                throw new AssertionError("fake image accepted");
            } catch (InputMedia.MediaException e) {
                check(e.kind == InputMedia.ErrorKind.FORMAT_NOT_SUPPORTED, "bad magic");
            }
        }
        InputStream huge = new InputStream() {
            public int read() { return 0xff; }
            public int read(byte[] b, int offset, int len) {
                System.arraycopy(bytes, 0, b, offset, Math.min(bytes.length, len));
                return len;
            }
        };
        try {
            InputMedia.stageToPrivateCache(huge, cache, "understated.png", null, 2);
            throw new AssertionError("stream cap");
        } catch (InputMedia.MediaException e) {
            check(e.kind == InputMedia.ErrorKind.TOO_LARGE, "size measured from bytes");
        }
        check(cache.list().length == 0, "failed copies cleaned up");
        InputMedia.StagedInput valid = InputMedia.stageToPrivateCache(new ByteArrayInputStream(bytes),
                cache, "good.png", null, Long.MAX_VALUE);
        check(Arrays.equals(bytes, Files.readAllBytes(valid.file.toPath())), "reselect after repeated failures");
    }

    private static void testProviderCancellation(Path dir, byte[] photo) throws Exception {
        ExecutorService worker = Executors.newSingleThreadExecutor();
        try {
            for (boolean opened : new boolean[]{false, true}) {
                CountDownLatch blocked = new CountDownLatch(1);
                CountDownLatch cancelled = new CountDownLatch(1);
                CountDownLatch release = new CountDownLatch(1);
                File abandoned = dir.resolve("late-" + opened + ".png").toFile();
                Files.write(abandoned.toPath(), photo);
                Future<?> stalled = worker.submit(() -> PhotoImport.stage(job -> {
                    if (opened) job.track(cancelled::countDown);
                    blocked.countDown();
                    try {
                        release.await(); // simulate a provider ignoring even close or cancel
                    } catch (InterruptedException e) {
                        throw new IOException(e);
                    }
                    return new InputMedia.StagedInput(abandoned, "late", "png", photo.length);
                }, () -> { if (!opened) cancelled.countDown(); }));
                try {
                    check(blocked.await(3, TimeUnit.SECONDS), "entered provider");
                    stalled.cancel(true);
                    check(cancelled.await(3, TimeUnit.SECONDS), opened ? "close stream" : "cancel acquisition");
                    Future<InputMedia.StagedInput> fresh = worker.submit(() -> PhotoImport.stage(job ->
                            InputMedia.stageToPrivateCache(new ByteArrayInputStream(photo), dir.toFile(),
                                    "fresh.png", null, -1), () -> {}));
                    check(fresh.get(3, TimeUnit.SECONDS).file.isFile(), "reselect despite stalled provider");
                } finally {
                    release.countDown();
                }
                for (int i = 0; i < 300 && abandoned.exists(); i++) Thread.sleep(10);
                check(!abandoned.exists(), "late staged copy discarded");
            }
        } finally {
            worker.shutdownNow();
        }
    }

    private static void testCacheSweep(Path dir) throws Exception {
        String[] old = {"render-1.jpg", "before-2.jpg", "input-3.png.part", ".render-4.jpg.tmp.1.2",
                "input-5.jpg", "sample-6.jpg", "unrelated"};
        for (String name : old) {
            File file = Files.createFile(dir.resolve(name)).toFile();
            check(file.setLastModified(System.currentTimeMillis() - TimeUnit.DAYS.toMillis(2)), "age scratch");
        }
        Path fresh = Files.createFile(dir.resolve("render-7.jpg"));
        InputMedia.sweepOldScratch(dir.toFile());
        for (int i = 0; i < old.length; i++) {
            check(Files.exists(dir.resolve(old[i])) == (i >= 4), "sweep " + old[i]);
        }
        check(Files.exists(fresh), "preserve fresh output");
    }

    private static void testProgressiveJpeg(Path dir) throws Exception {
        Path path = dir.resolve("progressive.jpg");
        javax.imageio.ImageWriter writer = ImageIO.getImageWritersByFormatName("jpeg").next();
        try (javax.imageio.stream.ImageOutputStream out = ImageIO.createImageOutputStream(path.toFile())) {
            writer.setOutput(out);
            javax.imageio.ImageWriteParam params = writer.getDefaultWriteParam();
            params.setProgressiveMode(javax.imageio.ImageWriteParam.MODE_DEFAULT);
            BufferedImage image = new BufferedImage(96, 48, BufferedImage.TYPE_INT_RGB);
            writer.write(null, new javax.imageio.IIOImage(image, null, null), params);
        } finally {
            writer.dispose();
        }
        Files.write(path, new byte[]{0, 1, 2}, java.nio.file.StandardOpenOption.APPEND);
        check(new PhotoPlan(Native.inspectInput(path.toString())).width == 96, "progressive JPEG with trailer");
    }

    private static void testGenerations(Path dir) {
        PhotoWorkflow run = new PhotoWorkflow();
        run.reset(1);
        RenderSettings chosen = new RenderSettings("statistical", "kodak_portra_400", 0, 1.5, .7, null, 0, 19);
        run.edit(chosen);
        check(!run.running && run.request == null, "settings never auto-render");
        long id = run.start(false);
        Item ready = new Item("source", Status.READY, dir.resolve("result.jpg").toFile(), "");
        check(!run.edit(chosen.withMode("crystal")) && run.active(id), "tab preserves work");
        check(run.record(id, 0, ready), "result delivered");
        run.finish(id, false);
        check(run.exportable(id) && run.request.equals(chosen), "tab preserves ready result");
        long inspect = run.start(false);
        check(!run.record(id, 0, ready) && !run.exportable(id), "superseded generation");
        run.record(inspect, 0, ready);
        run.finish(inspect, false);
        run.edit(chosen);
        check(run.needsApply() && !run.exportable(inspect), "unaccepted crop");
        run.apply(id);
        check(!run.exportable(inspect), "stale Apply");
        run.apply(inspect);
        check(run.exportable(inspect) && run.crystal(), "accept after switching tabs");
        long develop = run.start(false);
        check(run.request.equals(chosen), "Develop retains chosen settings");
        run.edit(RenderSettings.defaults());
        check(!run.record(develop, 0, ready) && !run.running, "in-flight edit");
        long failed = run.start(false);
        run.record(failed, 0, new Item("source", Status.FAILED, null, "bad"));
        run.finish(failed, false);
        check(!run.exportable(failed) && !run.exportable(inspect), "no fallback on failure");
        long newer = run.start(false);
        run.reset(1);
        check(!run.record(newer, 0, ready) && !run.exportable(newer), "failed replacement import");
    }

    private static void testBatch(Path dir, String profiles, byte[] photo) throws Exception {
        PhotoWorkflow run = new PhotoWorkflow();
        run.reset(4);
        long id = run.start(false);
        RenderSettings snapshot = run.request;
        for (int i = 0; i < 3; i++) {
            Path input = dir.resolve("source" + i + ".png");
            byte[] data = i == 1 ? new byte[10] : photo;
            Files.write(input, data);
            File output = dir.resolve("render" + i + ".jpg").toFile();
            String response = Native.render(profiles, input.toString(), output.getPath(), snapshot.toWireRequest().toJson());
            try {
                WireModels.RenderResult.parseResponse(response);
                run.record(id, i, new Item("../../same.png", Status.READY, output, ""));
            } catch (WireModels.WireException e) {
                run.record(id, i, new Item("bad.png", Status.FAILED, null, e.code));
            }
            check(Arrays.equals(data, Files.readAllBytes(input)), "original untouched");
        }
        run.finish(id, true);
        check(run.successes() == 2 && run.exportable(id), "partial results survive cancel");
        check(run.snapshot().get(1).status == Status.FAILED && run.snapshot().get(3).status == Status.CANCELLED,
                "failure and cancellation distinct");
        run.edit(snapshot.withMode("crystal"));
        long retry = run.start(true);
        check(run.request.equals(snapshot) && !run.exportable(id), "retry uses original snapshot");
        check(!run.record(id, 1, run.snapshot().get(0)), "old run cannot replace retried item");
        check(!run.record(retry, 0, run.snapshot().get(2)), "do not overwrite success");
        run.record(retry, 1, new Item("big.png", Status.SKIPPED, null, ""));
        run.finish(retry, true);
        try {
            PhotoWorkflow.writeZip(run.snapshot(), snapshot, new OutputStream() {
                public void write(int value) throws IOException { throw new IOException("full"); }
            });
            throw new AssertionError("write failure");
        } catch (IOException expected) {}
        check(run.exportable(retry), "failed export retains outputs");
        ByteArrayOutputStream zip = new ByteArrayOutputStream();
        PhotoWorkflow.writeZip(run.snapshot(), snapshot, zip);
        Set<String> names = new HashSet<>();
        try (ZipInputStream in = new ZipInputStream(new ByteArrayInputStream(zip.toByteArray()))) {
            ZipEntry entry;
            while ((entry = in.getNextEntry()) != null) {
                check(!entry.getName().contains("/") && names.add(entry.getName()), "unique safe names");
                check(ImageIO.read(in) != null, "decodable JPEG");
            }
        }
        check(names.size() == 2, "only successes in ZIP");
        Files.write(run.snapshot().get(0).output.toPath(), new byte[]{1});
        check(!run.snapshot().get(0).available(), "detect cache truncation");
        try {
            run.snapshot().get(0).copyTo(new ByteArrayOutputStream());
            throw new AssertionError("accepted truncated copy after preflight");
        } catch (IOException expected) {}
        run.missing(PhotoWorkflow.unavailable(run.snapshot()));
        check(!run.exportable(retry) && run.successes() == 1, "eviction invalidates outstanding picker");
        check(run.exportable(run.generation), "other result survives eviction");
        Item intact = run.snapshot().get(2);
        long next = run.start(true);
        for (int i : new int[]{0, 1, 3}) {
            Path output = Files.write(dir.resolve("retry-" + i + ".jpg"), new byte[]{1, 2, 3});
            run.record(next, i, new Item("source", Status.READY, output.toFile(), ""));
            if (i == 0) Files.delete(output);
            else Files.write(output, i == 1 ? new byte[0] : new byte[]{1, 2, 4});
        }
        run.finish(next, false);
        check(PhotoWorkflow.unavailable(run.snapshot()).equals(Arrays.asList(0, 1, 3)), "find all losses");
        run.missing(PhotoWorkflow.unavailable(run.snapshot()));
        run.start(true);
        check(run.successes() == 1 && run.snapshot().get(2) == intact, "retry retains intact output");
    }
}
