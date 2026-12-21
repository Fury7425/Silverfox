package org.silverfox.mobile;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.os.SystemClock;

import java.io.File;
import java.io.IOException;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;

import org.silverfox.mobile.PhotoWorkflow.Item;
import org.silverfox.mobile.PhotoWorkflow.Status;

/**
 * Retained across rotation. All transitions (including native callbacks) synchronize on this
 * controller. Provider reads are isolated from the serial render worker. The UI keeps one before/after pair.
 */
public final class RenderController {
    static final long NO_GENERATION = 0L;
    enum BusyState { IDLE, LOADING_PROFILES, IMPORTING_PHOTO, REVIEWING, RENDERING_STATISTICAL, RENDERING_CRYSTAL, SAVING }
    enum ErrorCategory { ASSETS_OR_CATALOG, INPUT_RAW_UNSUPPORTED, INPUT_FORMAT_UNSUPPORTED,
        INPUT_TOO_LARGE, INPUT_IO, RENDER_FAILED, SAVE_FAILED }
    enum NoticeKind { NONE, CANCELLED, SAVED }

    static final class ErrorState {
        final ErrorCategory category;
        final String code, detail;
        final boolean retryable;

        ErrorState(ErrorCategory category, Throwable cause, boolean retryable) {
            this.category = category;
            this.code = cause instanceof WireModels.WireException ? ((WireModels.WireException) cause).code : "";
            this.detail = detail(cause);
            this.retryable = retryable;
        }
    }

    static final class RenderedOutput {
        final Bitmap bitmap;
        final WireModels.RenderResult result;
        final String name;

        RenderedOutput(Bitmap bitmap, WireModels.RenderResult result, String name) {
            this.bitmap = bitmap;
            this.result = result;
            this.name = name;
        }
    }

    static final class ExportTarget {
        final long generation;
        final String filename;
        final boolean zip;

        ExportTarget(PhotoWorkflow run, String source) {
            generation = run.generation;
            zip = run.batch();
            filename = zip ? (run.crystal() ? "Silverfox-crystal-crops.zip" : "Silverfox.zip")
                    : InputMedia.suggestedExportFilename(source, run.request.filmId, run.crystal());
        }
    }

    static final class UiSnapshot {
        final ProfileAssets.AssetBundle assets;
        final WireModels.Catalog catalog;
        final File inputFile;
        final Bitmap before;
        final String sourceDisplayName;
        final RenderSettings settings;
        final RenderedOutput rendered;
        final long currentGeneration, remainingSeconds;
        final double fraction;
        final boolean canSave, needsApply, batch, locked, reduced;
        final int successes;
        final List<Item> items;
        final BusyState busy;
        final ErrorState error;
        final NoticeKind noticeKind;
        final PhotoPlan offer;
        final RenderSettings request;

        UiSnapshot(RenderController c) {
            assets = c.assets;
            catalog = c.catalog;
            inputFile = c.inputFile;
            sourceDisplayName = c.sourceDisplayName;
            before = c.before;
            rendered = c.rendered;
            settings = c.run.settings;
            request = c.run.request;
            currentGeneration = c.run.generation;
            canSave = c.canSave(currentGeneration);
            needsApply = c.run.needsApply();
            items = c.run.snapshot();
            batch = c.run.batch();
            successes = c.run.successes();
            locked = batch && (c.run.running || successes > 0);
            busy = c.busy;
            error = c.error;
            noticeKind = c.notice;
            offer = c.offer;
            reduced = c.reduced;
            fraction = c.progress.fraction;
            remainingSeconds = c.progress.seconds;
        }

        boolean isRendering() {
            return busy == BusyState.RENDERING_STATISTICAL || busy == BusyState.RENDERING_CRYSTAL;
        }
    }

    interface Listener { void onSnapshot(UiSnapshot snapshot); }

    private final Context context;
    private final File dir;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final PhotoWorkflow run = new PhotoWorkflow();
    private List<Uri> sources = Collections.emptyList();
    private List<Uri> pendingSelection;
    private ProfileAssets.AssetBundle assets;
    private WireModels.Catalog catalog;
    private Listener listener;
    private BusyState busy = BusyState.IDLE;
    private ErrorState error;
    private NoticeKind notice = NoticeKind.NONE;
    private String sourceDisplayName;
    private File inputFile;
    private PhotoPlan offer;
    private Bitmap before;
    private RenderedOutput rendered;
    private Future<?> task;
    private boolean closed, posted, reduced;
    private long pendingSave;
    private ExportTarget readyPicker;
    private CrystalProgress progress = new CrystalProgress();

    RenderController(Context context) {
        this.context = context.getApplicationContext();
        dir = new File(this.context.getCacheDir(), "silverfox_work");
    }

    synchronized void attach(Listener l) {
        listener = l;
        l.onSnapshot(snapshot());
    }

    synchronized void detach(Listener l) {
        if (listener == l) listener = null;
    }

    synchronized UiSnapshot snapshot() { return new UiSnapshot(this); }

    // Coalesce progress bursts and read current state at delivery time. Never queue whole bitmaps.
    private void publish() {
        if (posted || closed) return;
        posted = true;
        main.post(() -> {
            synchronized (RenderController.this) {
                posted = false;
                if (listener != null) listener.onSnapshot(snapshot());
            }
        });
    }

    private void begin(BusyState state) {
        busy = state;
        error = null;
        notice = NoticeKind.NONE;
        progress = new CrystalProgress();
        publish();
    }

    synchronized void restorePersistedInputIfPresent(String path, String name, RenderSettings settings) {
        run.settings = settings;
        if (path != null) {
            File file = new File(path);
            if (dir.equals(file.getParentFile()) && file.isFile()) {
                inputFile = file;
                sourceDisplayName = name;
                run.reset(1);
            }
        }
    }

    synchronized void bootstrapIfNeeded() {
        if (closed || assets != null || busy != BusyState.IDLE) return;
        begin(BusyState.LOADING_PROFILES);
        worker.execute(() -> {
            try {
                InputMedia.sweepOldScratch(dir);
                ProfileAssets.AssetBundle bundle = ProfileAssets.ensureVerifiedAssets(context);
                WireModels.Catalog parsed = WireModels.Catalog.parseResponse(
                        Native.catalog(bundle.profilesDir.getAbsolutePath()));
                if (parsed.films.isEmpty()) throw new IOException("Empty catalog");
                synchronized (this) {
                    if (closed) return;
                    assets = bundle;
                    catalog = parsed;
                    run.settings = run.settings.normalizeForCatalog(parsed);
                    busy = BusyState.IDLE;
                    if (pendingSelection != null) {
                        List<Uri> selection = pendingSelection;
                        pendingSelection = null;
                        select(selection);
                    } else if (inputFile != null) {
                        loadSingle(inputFile, false);
                    }
                    publish();
                }
            } catch (Throwable e) {
                synchronized (this) {
                    busy = BusyState.IDLE;
                    error = new ErrorState(ErrorCategory.ASSETS_OR_CATALOG, e, true);
                    publish();
                }
            }
        });
    }

    private void clean(List<Item> items, File file) {
        worker.execute(() -> {
            if (file != null) file.delete();
            for (Item item : items) {
                if (item.output != null) item.output.delete();
                if (item.beforeFile != null) item.beforeFile.delete();
            }
        });
    }

    synchronized void select(List<Uri> uris) {
        if (closed || busy == BusyState.SAVING || pendingSave != 0
                || uris.isEmpty() || uris.size() > PhotoWorkflow.MAX_SELECTION) return;
        if (catalog == null) {
            // ACTION_OPEN_DOCUMENT can return before a recreated Activity finishes bootstrap.
            // Keep only this task's temporary grants, including across catalog retries.
            pendingSelection = new ArrayList<>(uris);
            return;
        }
        if (task != null) task.cancel(true);
        clean(run.snapshot(), inputFile);
        inputFile = null;
        sourceDisplayName = null;
        rendered = null;
        before = null;
        offer = null;
        reduced = false;
        sources = new ArrayList<>(uris);
        run.reset(uris.size());
        begin(BusyState.IDLE);
        if (!run.batch()) loadSingle(null, false);
    }

    synchronized void approveSample(long id) {
        if (offer != null && id == run.generation && busy == BusyState.IDLE) loadSingle(inputFile, true);
    }

    private void loadSingle(File cached, boolean consent) {
        begin(BusyState.IMPORTING_PHOTO);
        offer = null;
        long id = run.generation;
        Uri source = sources.isEmpty() ? null : sources.get(0);
        String cachedName = sourceDisplayName;
        // Keep ownership of a queued cached file until the worker starts, so cancellation
        // before execution still cleans it up.
        task = worker.submit(() -> {
            File file = cached;
            try {
                String name = cachedName;
                if (file == null) {
                    InputMedia.StagedInput staged = PhotoFiles.stage(context.getContentResolver(), source, dir);
                    file = staged.file;
                    name = staged.displayName;
                }
                PhotoPlan plan = PhotoFiles.inspect(file);
                if (plan.oversized && consent) {
                    File sample = PhotoFiles.reduce(file, plan);
                    file.delete();
                    file = sample;
                    plan = PhotoFiles.inspect(file);
                }
                Bitmap preview = plan.oversized ? null : PhotoFiles.decode(file, plan, true);
                synchronized (this) {
                    if (closed || id != run.generation) return;
                    inputFile = file;
                    file = null;
                    sourceDisplayName = name;
                    before = preview;
                    reduced = consent;
                    offer = plan.oversized ? plan : null;
                    busy = BusyState.IDLE;
                    publish();
                }
            } catch (Throwable e) {
                synchronized (this) {
                    if (closed || id != run.generation) return;
                    inputFile = null;
                    sourceDisplayName = null;
                    busy = BusyState.IDLE;
                    error = new ErrorState(inputCategory(e), e, source != null);
                    publish();
                }
            } finally {
                if (file != null) file.delete();
            }
        });
    }

    private static ErrorCategory inputCategory(Throwable e) {
        if (e instanceof InputMedia.MediaException) {
            switch (((InputMedia.MediaException) e).kind) {
                case RAW_NOT_SUPPORTED: return ErrorCategory.INPUT_RAW_UNSUPPORTED;
                case FORMAT_NOT_SUPPORTED: return ErrorCategory.INPUT_FORMAT_UNSUPPORTED;
                case TOO_LARGE: return ErrorCategory.INPUT_TOO_LARGE;
                default: break;
            }
        }
        return ErrorCategory.INPUT_IO;
    }

    synchronized void updateSettings(RenderSettings settings) {
        if (closed || catalog == null || pendingSave != 0 || busy == BusyState.SAVING) {
            publish();
            return;
        }
        RenderSettings next = settings.normalizeForCatalog(catalog);
        boolean tabOnly = run.settings.withMode(next.mode).equals(next);
        if (!tabOnly && (busy == BusyState.IMPORTING_PHOTO || offer != null
                || (run.batch() && (run.running || run.successes() > 0)))) {
            publish();
            return;
        }
        List<Item> previous = run.snapshot();
        if (run.edit(next)) {
            if (task != null) task.cancel(true);
            clean(previous, null);
            rendered = null;
            begin(BusyState.IDLE);
        }
        publish();
    }

    synchronized void resetToRealFilm() {
        if (catalog == null) return;
        RenderSettings current = run.settings;
        WireModels.FilmInfo film = catalog.findFilm(current.filmId);
        updateSettings(new RenderSettings(current.mode, current.filmId, 0, WireModels.DEFAULT_EV,
                WireModels.DEFAULT_GRAIN, film.defaultPrint, 0, WireModels.DEFAULT_SEED));
    }

    synchronized void discardBatch(long id) {
        if (closed || id != run.generation || !run.batch() || busy != BusyState.IDLE || pendingSave != 0) return;
        clean(run.snapshot(), null);
        run.reset(sources.size());
        rendered = null;
        before = null;
        begin(BusyState.IDLE);
    }

    synchronized void process(long expected, boolean sample, boolean retry) {
        if (closed || expected != run.generation || catalog == null || busy != BusyState.IDLE
                || pendingSave != 0 || offer != null || (!run.batch() && inputFile == null)) return;
        if (retry && run.request == null) return;
        if (!retry) {
            if (run.batch() && run.successes() > 0) return;
            clean(run.snapshot(), null);
            rendered = null;
        }
        long id = run.start(retry);
        RenderSettings request = run.request;
        File input = inputFile;
        String name = sourceDisplayName;
        List<Uri> selection = sources;
        List<Item> items = run.snapshot();
        begin(run.crystal() ? BusyState.RENDERING_CRYSTAL : BusyState.RENDERING_STATISTICAL);
        task = worker.submit(() -> {
            try {
                for (int i = 0; i < items.size(); i++) {
                    if (items.get(i).output != null) continue;
                    synchronized (this) {
                        if (!run.active(id)) return;
                        progress = new CrystalProgress();
                        run.record(id, i, new Item(items.get(i).name, Status.WORKING, null, ""));
                        publish();
                    }
                    renderOne(id, i, request, input, name, input == null ? selection.get(i) : null, sample);
                }
            } finally {
                synchronized (this) {
                    if (run.active(id)) {
                        run.finish(id, false);
                        busy = BusyState.IDLE;
                        publish();
                    }
                }
            }
        });
    }

    private void renderOne(long id, int index, RenderSettings request, File single, String name,
                           Uri uri, boolean sample) {
        File input = single;
        File output = null;
        File cachedBefore = null;
        boolean sampled = false;
        try {
            if (uri != null) {
                InputMedia.StagedInput staged = PhotoFiles.stage(context.getContentResolver(), uri, dir);
                input = staged.file;
                name = staged.displayName;
                PhotoPlan plan = PhotoFiles.inspect(input);
                synchronized (this) {
                    if (!run.active(id)) return;
                    if (plan.oversized && !sample) {
                        run.record(id, index, new Item(name, Status.SKIPPED, null, ""));
                        publish();
                        return;
                    }
                    run.record(id, index, new Item(name, Status.WORKING, null, ""));
                    publish();
                }
                if (plan.oversized) {
                    File copy = PhotoFiles.reduce(input, plan);
                    input.delete();
                    input = copy;
                    sampled = true;
                }
            }
            synchronized (this) {
                if (!run.active(id)) return;
            }
            output = File.createTempFile("render-", ".jpg", dir);
            String raw = Native.renderWithProgress(assets.profilesDir.getAbsolutePath(),
                    input.getAbsolutePath(), output.getAbsolutePath(), request.toWireRequest().toJson(),
                    done -> reportProgress(id, done));
            WireModels.RenderResult result = WireModels.RenderResult.parseResponse(raw);
            if (!request.mode.equals(result.mode) || !request.filmId.equals(result.film)
                    || (WireModels.MODE_CRYSTAL.equals(result.mode) && (result.width != 250 || result.height != 250))
                    || output.length() == 0) throw new IOException("Invalid render result");
            synchronized (this) {
                if (!run.active(id)) return;
            }
            Bitmap after = BitmapFactory.decodeFile(output.getAbsolutePath());
            if (after == null || after.getWidth() != result.width || after.getHeight() != result.height) {
                throw new IOException("Cannot decode result");
            }
            Bitmap original = uri == null ? null : PhotoFiles.decode(input, PhotoFiles.inspect(input), true);
            if (original != null) cachedBefore = PhotoFiles.cachePreview(dir, original);
            Item ready = new Item(name, sampled ? Status.REDUCED : Status.READY, output, "", cachedBefore, result);
            synchronized (this) {
                if (!run.record(id, index, ready)) return;
                output = null;
                cachedBefore = null;
                if (original != null) before = original;
                rendered = new RenderedOutput(after, result, uri == null ? name : (index + 1) + ". " + name);
                publish();
            }
        } catch (Throwable e) {
            synchronized (this) {
                if (!run.record(id, index, new Item(name, Status.FAILED, null, detail(e)))) return;
                if (uri == null) error = new ErrorState(ErrorCategory.RENDER_FAILED, e, true);
                publish();
            }
        } finally {
            if (uri != null && input != null) input.delete();
            if (output != null) output.delete();
            if (cachedBefore != null) cachedBefore.delete();
        }
    }

    synchronized void review(long id, int index) {
        if (closed || id != run.generation || !run.batch() || busy != BusyState.IDLE || pendingSave != 0) return;
        Item item = run.snapshot().get(index);
        if (item.output == null) return;
        begin(BusyState.REVIEWING);
        task = worker.submit(() -> {
            try {
                Bitmap after = BitmapFactory.decodeFile(item.output.getPath());
                if (after == null) throw new IOException("Cached result missing");
                Bitmap original = item.beforeFile == null ? null : BitmapFactory.decodeFile(item.beforeFile.getPath());
                synchronized (this) {
                    if (closed || id != run.generation) return;
                    before = original;
                    rendered = new RenderedOutput(after, item.result, (index + 1) + ". " + item.name);
                }
            } catch (Throwable e) {
                synchronized (this) {
                    if (id == run.generation) error = new ErrorState(ErrorCategory.INPUT_IO, e, false);
                }
            } finally {
                synchronized (this) {
                    if (id == run.generation) {
                        busy = BusyState.IDLE;
                        publish();
                    }
                }
            }
        });
    }

    private synchronized void reportProgress(long id, double fraction) {
        if (run.active(id)) {
            progress.update(fraction, SystemClock.elapsedRealtime());
            publish();
        }
    }

    synchronized void apply(long id) {
        if (busy == BusyState.IDLE) run.apply(id);
        publish();
    }

    synchronized void cancelActiveRender() {
        if (closed || (!run.running && offer == null && busy != BusyState.IMPORTING_PHOTO)) return;
        if (task != null) task.cancel(true);
        if (run.running) {
            run.finish(run.generation, true);
        } else {
            clean(run.snapshot(), inputFile);
            run.reset(0);
            inputFile = null;
            before = null;
            sourceDisplayName = null;
            offer = null;
        }
        busy = BusyState.IDLE;
        notice = NoticeKind.CANCELLED;
        publish();
    }

    private boolean canSave(long id) {
        return !closed && busy == BusyState.IDLE && pendingSave == 0 && run.exportable(id)
                && (run.batch() || (inputFile != null && inputFile.isFile()));
    }

    synchronized boolean beginSavePicker() {
        if (!canSave(run.generation)) return false;
        checkAndSave(null);
        return true;
    }

    synchronized ExportTarget takeReadyPicker() {
        ExportTarget target = readyPicker;
        readyPicker = null;
        return target;
    }

    synchronized long getPendingSaveGeneration() { return pendingSave; }
    synchronized void clearPendingSaveGeneration() {
        readyPicker = null;
        pendingSave = 0;
        publish();
    }

    synchronized boolean saveRenderedToUri(Uri destination, long id) {
        if (pendingSave != id || id == 0) return false;
        clearPendingSaveGeneration();
        if (!canSave(id) || sources.contains(destination)) return false;
        checkAndSave(destination);
        return true;
    }

    // A null destination is the preflight before ACTION_CREATE_DOCUMENT. Recheck after
    // the picker returns, before opening its destination, and after a failed copy.
    private void checkAndSave(Uri destination) {
        List<Item> items = run.snapshot();
        RenderSettings request = run.request;
        begin(BusyState.SAVING);
        worker.execute(() -> {
            boolean writing = false;
            try {
                if (invalidateMissing(items)) throw new IOException("Cached results missing or damaged. Process again.");
                if (destination == null) {
                    synchronized (this) {
                        if (closed) return;
                        readyPicker = new ExportTarget(run, sourceDisplayName);
                        pendingSave = run.generation;
                    }
                    return;
                }
                writing = true;
                try (OutputStream out = PhotoFiles.createEmpty(context.getContentResolver(), destination)) {
                    if (items.size() > 1) PhotoWorkflow.writeZip(items, request, out);
                    else InputMedia.copyFileToStream(items.get(0).output, out);
                }
                synchronized (this) {
                    notice = NoticeKind.SAVED;
                }
            } catch (Throwable e) {
                if (writing) invalidateMissing(items);
                synchronized (this) {
                    error = new ErrorState(ErrorCategory.SAVE_FAILED, e, run.exportable(run.generation));
                }
            } finally {
                synchronized (this) {
                    busy = BusyState.IDLE;
                    publish();
                }
            }
        });
    }

    private boolean invalidateMissing(List<Item> items) {
        List<Integer> missing = PhotoWorkflow.unavailable(items);
        if (missing.isEmpty()) return false;
        synchronized (this) {
            if (closed) return true;
            run.missing(missing);
            rendered = null;
            if (run.batch()) before = null;
        }
        for (int index : missing) {
            Item item = items.get(index);
            if (item.beforeFile != null) item.beforeFile.delete();
            item.output.delete();
        }
        return true;
    }

    synchronized void retryLastFailure() {
        if (error == null || busy != BusyState.IDLE || closed) return;
        if (error.category == ErrorCategory.ASSETS_OR_CATALOG) bootstrapIfNeeded();
        else if (error.category == ErrorCategory.RENDER_FAILED) process(run.generation, false, true);
        else if (error.category != ErrorCategory.SAVE_FAILED && !sources.isEmpty()) select(sources);
    }

    private static String detail(Throwable cause) {
        String message = cause.getMessage();
        return message == null ? cause.getClass().getSimpleName() : message.substring(0, Math.min(160, message.length()));
    }

    synchronized void shutdown() {
        closed = true;
        listener = null;
        if (task != null) task.cancel(true);
        clean(run.snapshot(), inputFile);
        run.reset(0);
        // Let any user-confirmed write finish before removing its source files.
        worker.shutdown();
    }
}
