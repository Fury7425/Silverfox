package org.silverfox.mobile;

import java.io.File;
import java.io.FileInputStream;
import java.io.IOException;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.zip.CRC32;
import java.util.zip.CheckedOutputStream;
import java.util.zip.ZipEntry;
import java.util.zip.ZipOutputStream;

/** Serialized by RenderController. A tab selects the next action, never the meaning of existing bytes. */
final class PhotoWorkflow {
    static final int MAX_SELECTION = 64;
    enum Status { WAITING, WORKING, FAILED, SKIPPED, CANCELLED, READY, REDUCED }

    static final class Item {
        final String name;
        final Status status;
        final File output, beforeFile;
        final WireModels.RenderResult result;
        final long outputBytes, checksum;
        final String detail;

        Item(String name, Status status, File output, String detail) {
            this(name, status, output, detail, null, null);
        }

        Item(String name, Status status, File output, String detail, File beforeFile,
             WireModels.RenderResult result) {
            this.beforeFile = beforeFile;
            this.result = result;
            this.outputBytes = output == null ? 0 : output.length();
            this.checksum = output == null ? -1 : checksum(output, outputBytes);
            this.name = name;
            this.status = status;
            this.output = output;
            this.detail = detail;
        }

        // Only computed for completed outputs, on the worker. Detect same-size damage too.
        private static long checksum(File file, long expected) {
            if (expected <= 0 || !file.isFile() || file.length() != expected) return -1;
            CRC32 crc = new CRC32();
            try (FileInputStream in = new FileInputStream(file)) {
                byte[] buffer = new byte[32768];
                while (expected > 0) {
                    int n = in.read(buffer, 0, (int) Math.min(expected, buffer.length));
                    if (n <= 0) return -1;
                    crc.update(buffer, 0, n);
                    expected -= n;
                }
                return in.read() == -1 ? crc.getValue() : -1;
            } catch (IOException e) {
                return -1;
            }
        }

        boolean available() {
            return checksum >= 0 && checksum == checksum(output, outputBytes);
        }

        void copyTo(OutputStream out) throws IOException {
            // Detect eviction or truncation even during the copy. The caller owns out.
            CRC32 copied = new CRC32();
            InputMedia.copyFileToStream(output, new CheckedOutputStream(out, copied));
            if (copied.getValue() != checksum) throw new IOException("Cached result changed during export");
        }
    }

    RenderSettings settings = RenderSettings.defaults();
    RenderSettings request;
    long generation = 1;
    boolean running;
    private boolean accepted;
    private final List<Item> items = new ArrayList<>();

    List<Item> snapshot() { return new ArrayList<>(items); }
    boolean batch() { return items.size() > 1; }
    boolean crystal() { return request != null && WireModels.MODE_CRYSTAL.equals(request.mode); }
    int successes() {
        int count = 0;
        for (Item item : items) if (item.output != null) count++;
        return count;
    }

    // Called on a new selection, an edit, or an explicit new run. The caller owns file cleanup.
    void reset(int count) {
        generation++;
        request = null;
        running = accepted = false;
        items.clear();
        for (int i = 0; i < count; i++) items.add(new Item("", Status.WAITING, null, ""));
    }

    boolean edit(RenderSettings next) {
        boolean changed = !settings.withMode(next.mode).equals(next);
        settings = next;
        if (changed) reset(items.size());
        return changed;
    }

    long start(boolean retry) {
        if (running || items.isEmpty()) throw new IllegalStateException();
        if (retry) {
            if (request == null) throw new IllegalStateException();
            generation++;
            for (int i = 0; i < items.size(); i++) {
                Item item = items.get(i);
                if (item.output == null) items.set(i, new Item(item.name, Status.WAITING, null, ""));
            }
        } else {
            reset(items.size());
            request = settings;
        }
        accepted = !crystal();
        running = true;
        return generation;
    }

    boolean active(long id) { return running && id == generation; }

    boolean record(long id, int index, Item item) {
        if (!active(id) || items.get(index).output != null) return false;
        items.set(index, item);
        return true;
    }

    void finish(long id, boolean cancelled) {
        if (!active(id)) return;
        running = false;
        if (cancelled) {
            for (int i = 0; i < items.size(); i++) {
                Item item = items.get(i);
                if (item.status == Status.WAITING || item.status == Status.WORKING) {
                    items.set(i, new Item(item.name, Status.CANCELLED, null, ""));
                }
            }
        }
    }

    // Scan a snapshot outside the controller lock, then invalidate all losses together.
    static List<Integer> unavailable(List<Item> snapshot) {
        List<Integer> missing = new ArrayList<>();
        for (int index = 0; index < snapshot.size(); index++) {
            Item item = snapshot.get(index);
            if (item.output != null && !item.available()) missing.add(index);
        }
        return missing;
    }

    void missing(List<Integer> indices) {
        for (int index : indices) {
            Item old = items.get(index);
            items.set(index, new Item(old.name, Status.FAILED, null, "Cached result missing or damaged"));
        }
        if (!indices.isEmpty()) generation++;
    }

    boolean needsApply() { return !running && crystal() && !accepted && successes() > 0; }
    void apply(long id) {
        if (id == generation && needsApply()) accepted = true;
    }

    boolean exportable(long id) {
        return id == generation && !running && accepted && successes() > 0
                && request.equals(settings.withMode(request.mode));
    }

    static void writeZip(List<Item> items, RenderSettings request, OutputStream stream) throws IOException {
        try (ZipOutputStream zip = new ZipOutputStream(stream)) {
            zip.setLevel(0);
            for (int i = 0; i < items.size(); i++) {
                Item item = items.get(i);
                if (item.output == null) continue;
                String name = InputMedia.suggestedExportFilename(item.name, request.filmId,
                        WireModels.MODE_CRYSTAL.equals(request.mode));
                zip.putNextEntry(new ZipEntry((i + 1) + "-" + name));
                item.copyTo(zip);
                zip.closeEntry();
            }
        }
    }
}
