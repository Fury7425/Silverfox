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
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;

import org.silverfox.mobile.PhotoWorkflow.Item;
import org.silverfox.mobile.PhotoWorkflow.Status;

/**
 * Retained across rotation. All transitions (including native callbacks) synchronize on this
 * controller. Provider reads are isolated from the serial render worker. Each mode retains one sampled before/after pair.
 */
public final class RenderController {
    static final long NO_GENERATION = 0L;
    enum BusyState { IDLE, LOADING_PROFILES, IMPORTING_PHOTO, REVIEWING, RENDERING_STATISTICAL, RENDERING_CRYSTAL, PREPARING_PHOTO, SAVING }
    enum ErrorCategory { ASSETS_OR_CATALOG, INPUT_RAW_UNSUPPORTED, INPUT_FORMAT_UNSUPPORTED,
        INPUT_TOO_LARGE, INPUT_IO, CACHE_LOST, RENDER_FAILED, SAVE_FAILED }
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
        final Bitmap bitmap, before;
        final WireModels.RenderResult result;
        final String name;

        RenderedOutput(Bitmap bitmap, Bitmap before, WireModels.RenderResult result, String name) {
            this.before = before;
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
            filename = zip ? (run.crystal() ? "Silverfox-crystal-patches.zip" : "Silverfox.zip")
                    : (run.snapshot().get(0).status == Status.REDUCED ? "smaller-" : "")
                    + InputMedia.suggestedExportFilename(source, run.request.filmId, run.crystal());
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
        final boolean canChoose, canSave, needsApply, batch, locked, complete, reduced, chooseSize;
        final int successes;
        final List<Item> items;
        final BusyState busy;
        final ErrorState error;
        final NoticeKind noticeKind;
        final String savedName;
        final PhotoPlan plan;
        final int workingIndex;
        final RenderSettings request;

        UiSnapshot(RenderController c) {
            assets = c.assets;
            catalog = c.catalog;
            inputFile = c.inputFile;
            sourceDisplayName = c.sourceDisplayName;
            rendered = c.displays.get(c.run);
            before = rendered == null ? c.before : rendered.before;
            settings = c.run.settings;
            request = c.run.request;
            currentGeneration = c.run.generation;
            canChoose = c.canChoose();
            canSave = c.canSave(currentGeneration);
            needsApply = c.run.needsApply();
            items = c.run.snapshot();
            batch = c.run.batch();
            successes = c.run.successes();
            locked = c.session.locked();
            complete = c.run.complete();
            workingIndex = c.workingIndex;
            busy = c.busy;
            error = c.currentError();
            noticeKind = c.notice;
            savedName = c.savedName;
            plan = c.plan;
            reduced = !batch && (successes > 0 ? items.get(0).status == Status.REDUCED
                    : c.run.previewReady() && (c.plan.oversized || c.minimumSample > 1));
            chooseSize = c.run.cachedSmaller() && !plan.oversized;
            fraction = c.progress.fraction;
            remainingSeconds = c.progress.seconds;
        }

        boolean isRendering() {
            return busy == BusyState.PREPARING_PHOTO || busy == BusyState.RENDERING_STATISTICAL || busy == BusyState.RENDERING_CRYSTAL;
        }
    }

    interface Listener { void onSnapshot(UiSnapshot snapshot); }

    private final Context context;
    private final File dir;
    private final Handler main = new Handler(Looper.getMainLooper());
    private final ExecutorService worker = Executors.newSingleThreadExecutor();
    private final PhotoWorkflow.Session session = new PhotoWorkflow.Session();
    private PhotoWorkflow run = session.selected;
    private final Map<PhotoWorkflow, RenderedOutput> displays = new HashMap<>();
    private final Map<PhotoWorkflow, ErrorState> failures = new HashMap<>();
    private int workingIndex;
    private int minimumSample = 1;
    private List<Uri> sources = Collections.emptyList();
    private List<Uri> pendingSelection;
    private ProfileAssets.AssetBundle assets;
    private WireModels.Catalog catalog;
    private Listener listener;
    private BusyState busy = BusyState.IDLE;
    private ErrorState error;
    private NoticeKind notice = NoticeKind.NONE;
    private String sourceDisplayName, savedName;
    private File inputFile;
    private PhotoPlan plan;
    private Bitmap before;
    private Future<?> task;
    private boolean closed, posted;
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

    private ErrorState currentError() {
        return error != null || busy != BusyState.IDLE ? error : failures.get(run);
    }

    private void begin(BusyState state) {
        busy = state;
        error = null;
        failures.remove(run);
        notice = NoticeKind.NONE;
        savedName = null;
        progress = new CrystalProgress();
        publish();
    }

    synchronized void restorePersistedInputIfPresent(String path, String name, RenderSettings settings) {
        session.select(settings);
        run = session.selected;
        if (path != null) {
            File file = new File(path);
            if (dir.equals(file.getParentFile()) && file.getName().startsWith("input-") && file.isFile()) {
                inputFile = file;
                sourceDisplayName = name;
                session.reset(1);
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
                    session.select(run.settings.normalizeForCatalog(parsed));
                    busy = BusyState.IDLE;
                    if (pendingSelection != null) {
                        List<Uri> selection = pendingSelection;
                        pendingSelection = null;
                        select(selection);
                    } else if (inputFile != null) {
                        loadSingle(inputFile);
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

    private boolean selectionBlocked() {
        return closed || busy == BusyState.PREPARING_PHOTO || busy == BusyState.SAVING || pendingSave != 0;
    }

    synchronized boolean canChoose() {
        return catalog != null && !selectionBlocked();
    }

    synchronized void select(List<Uri> uris) {
        if (selectionBlocked()
                || uris.isEmpty() || uris.size() > PhotoWorkflow.MAX_SELECTION) return;
        if (catalog == null) {
            // ACTION_OPEN_DOCUMENT can return before a recreated Activity finishes bootstrap.
            // Keep only this task's temporary grants, including across catalog retries.
            pendingSelection = new ArrayList<>(uris);
            return;
        }
        if (task != null) task.cancel(true);
        clean(session.all(), inputFile);
        inputFile = null;
        sourceDisplayName = null;
        displays.clear();
        failures.clear();
        before = null;
        plan = null;
        minimumSample = 1;
        sources = new ArrayList<>(uris);
        session.reset(uris.size());
        begin(BusyState.IDLE);
        if (!run.batch()) loadSingle(null);
    }

    private void loadSingle(File cached) {
        begin(BusyState.IMPORTING_PHOTO);
        long id = session.photo.generation;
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
                PhotoPlan header = PhotoFiles.inspect(file);
                if (!header.canSample(PhotoFiles.budget(context))) throw lowMemory();
                Bitmap preview = PhotoFiles.decode(file, header, header.beforeSample());
                synchronized (this) {
                    if (closed || id != session.photo.generation) return;
                    inputFile = file;
                    file = null;
                    sourceDisplayName = name;
                    before = preview;
                    plan = header;
                    busy = BusyState.IDLE;
                    publish();
                }
            } catch (Throwable e) {
                synchronized (this) {
                    if (closed || id != session.photo.generation) return;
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

    private static IOException lowMemory() {
        return new IOException("Insufficient memory. Close other apps or choose a smaller photo.");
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
        if (closed || catalog == null || pendingSave != 0 || busy == BusyState.SAVING
                || busy == BusyState.PREPARING_PHOTO || busy == BusyState.REVIEWING) {
            publish();
            return;
        }
        RenderSettings next = settings.normalizeForCatalog(catalog);
        boolean tabOnly = run.settings.withMode(next.mode).equals(next);
        if (!tabOnly && (busy == BusyState.IMPORTING_PHOTO || session.locked())) {
            publish();
            return;
        }
        PhotoWorkflow active = session.active();
        for (PhotoWorkflow slot : new PhotoWorkflow[]{session.photo, session.patch}) {
            if (!slot.settings.sameRender(next.withMode(slot.settings.mode))) {
                clean(slot.snapshot(), null);
                displays.remove(slot);
                failures.remove(slot);
            }
        }
        session.select(next);
        if (run != session.selected || !tabOnly) {
            if (error != null && (error.category == ErrorCategory.CACHE_LOST
                    || error.category == ErrorCategory.SAVE_FAILED)) error = null;
            notice = NoticeKind.NONE;
        }
        run = session.selected;
        if (active != null && !active.running) {
            if (task != null) task.cancel(true);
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
        clean(session.all(), null);
        session.reset(sources.size());
        displays.clear();
        failures.clear();
        before = null;
        begin(BusyState.IDLE);
    }

    synchronized void process(long expected, boolean sample, boolean retry) {
        // Bind this job to its slot even if the user switches tabs mid-render.
        PhotoWorkflow run = this.run;
        if (closed || expected != run.generation || catalog == null || busy != BusyState.IDLE
                || pendingSave != 0 || run.complete() || (!run.batch() && inputFile == null)) return;
        if (retry ? run.request == null : run.successes() > 0) return;
        long id = run.start(retry);
        RenderSettings request = run.request;
        File input = inputFile;
        String name = sourceDisplayName;
        List<Uri> selection = sources;
        List<Item> items = run.snapshot();
        workingIndex = 0;
        begin(run.crystal() ? BusyState.RENDERING_CRYSTAL : BusyState.RENDERING_STATISTICAL);
        task = worker.submit(() -> {
            try {
                for (int i = 0; i < items.size(); i++) {
                    if (items.get(i).output != null) continue;
                    synchronized (this) {
                        if (!run.active(id)) return;
                        workingIndex = i;
                        progress = new CrystalProgress();
                        run.record(id, i, new Item(items.get(i).name, Status.WORKING, null, ""));
                        publish();
                    }
                    renderOne(run, id, i, request, input, name, input == null ? selection.get(i) : null, sample);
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

    private void renderOne(PhotoWorkflow run, long id, int index, RenderSettings request,
                           File single, String name, Uri uri, boolean allowSmaller) {
        File input = single, output = null, cachedBefore = null;
        try {
            if (uri != null) {
                InputMedia.StagedInput staged = PhotoFiles.stage(context.getContentResolver(), uri, dir);
                input = staged.file;
                name = staged.displayName;
            }
            PhotoPlan header = PhotoFiles.inspect(input);
            boolean photo = uri != null && !WireModels.MODE_CRYSTAL.equals(request.mode);
            long budget = PhotoFiles.budget(context);
            int factor = photo ? header.batchSample(budget, allowSmaller) : header.previewSample();
            synchronized (this) {
                if (!run.active(id)) return;
                if (factor == PhotoPlan.SKIP) {
                    run.record(id, index, new Item(name, Status.SKIPPED, null, ""));
                    publish();
                    return;
                }
                run.record(id, index, new Item(name, Status.WORKING, null, ""));
                publish();
            }
            if (factor == 0 || !header.canSample(budget)) throw lowMemory();
            output = File.createTempFile("render-", ".jpg", dir);
            WireModels.RenderResult result;
            while (true) {
                try {
                    result = PhotoRender.render(assets.profilesDir.getPath(), input,
                            output, request, header, photo, factor, PhotoFiles::reduce,
                            done -> reportProgress(run, id, done));
                    break;
                } catch (WireModels.WireException e) {
                    if (!photo || !"LIMIT".equals(e.code)) throw e;
                    synchronized (this) {
                        if (!run.active(id)) return;
                        if (!allowSmaller) {
                            run.record(id, index, new Item(name, Status.SKIPPED, null, ""));
                            publish();
                            return;
                        }
                    }
                    factor = header.smallerAfterLimit(factor);
                    if (factor == 0) throw e;
                }
            }
            synchronized (this) {
                if (!run.active(id)) return;
            }
            Bitmap after = PhotoFiles.display(output, result);
            Bitmap original = uri == null ? before : PhotoFiles.decode(input, header, header.beforeSample());
            if (uri != null) cachedBefore = PhotoFiles.cachePreview(dir, original);
            boolean preview = uri == null && !WireModels.MODE_CRYSTAL.equals(request.mode);
            Status status = preview ? Status.PREVIEW : photo && factor > 1 ? Status.REDUCED : Status.READY;
            Item ready = new Item(name, status, preview ? null : output, "", cachedBefore, result);
            synchronized (this) {
                if (!run.record(id, index, ready)) return;
                if (!preview) output = null;
                cachedBefore = null;
                displays.put(run, new RenderedOutput(after, original, result,
                        uri == null ? name : (index + 1) + ". " + name));
                publish();
            }
        } catch (Throwable e) {
            synchronized (this) {
                if (!run.record(id, index, new Item(name, Status.FAILED, null, detail(e)))) return;
                if (uri == null) failures.put(run, new ErrorState(ErrorCategory.RENDER_FAILED, e, true));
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
            RenderedOutput display = null;
            Throwable failure = null;
            boolean damaged = false;
            try {
                if (!item.available()) throw new IOException("Cached result missing or damaged");
                Bitmap after = PhotoFiles.display(item.output, item.result);
                Bitmap original = item.beforeFile == null ? null : BitmapFactory.decodeFile(item.beforeFile.getPath());
                display = new RenderedOutput(after, original, item.result, (index + 1) + ". " + item.name);
            } catch (Throwable e) {
                failure = e;
                // Memory pressure alone is not evidence of a damaged export.
                damaged = e instanceof IOException;
            }
            synchronized (this) {
                if (closed || id != run.generation) return;
                if (damaged) {
                    run.missing(Collections.singletonList(index));
                    clean(Collections.singletonList(item), null);
                    RenderedOutput previous = displays.get(run);
                    if (previous != null && previous.result == item.result) displays.remove(run);
                    error = new ErrorState(ErrorCategory.CACHE_LOST, failure, false);
                } else if (failure != null) {
                    error = new ErrorState(ErrorCategory.INPUT_IO, failure, false);
                } else {
                    displays.put(run, display);
                }
                // missing() advances the generation. Finish this review in the same transition.
                busy = BusyState.IDLE;
                publish();
            }
        });
    }

    private synchronized void reportProgress(PhotoWorkflow run, long id, double fraction) {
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
        PhotoWorkflow active = session.active();
        if (closed || (active == null && busy != BusyState.IMPORTING_PHOTO
                && busy != BusyState.PREPARING_PHOTO)) return;
        if (task != null) task.cancel(true);
        if (active != null) {
            active.finish(active.generation, true);
        } else if (busy == BusyState.IMPORTING_PHOTO) {
            clean(session.all(), inputFile);
            session.reset(0);
            inputFile = null;
            before = null;
            sourceDisplayName = null;
            plan = null;
        } else {
            // A cancelled native call can still finish after a new save starts.
            run.cancelPreparation();
        }
        busy = BusyState.IDLE;
        notice = NoticeKind.CANCELLED;
        publish();
    }

    private boolean canSave(long id) {
        return !closed && busy == BusyState.IDLE && pendingSave == 0
                && (run.exportable(id) || (run.previewReady() && inputFile != null));
    }

    synchronized boolean offerFull() {
        return run.cachedSmaller() && plan.canRenderFull(PhotoFiles.budget(context));
    }

    synchronized boolean upgradeAndSave(long expected) {
        if (expected != run.generation || !canSave(expected) || !run.cachedSmaller()) return false;
        if (!offerFull()) {
            notice = NoticeKind.NONE;
            error = new ErrorState(ErrorCategory.SAVE_FAILED, lowMemory(), true);
            publish();
            return false;
        }
        preparePhoto(expected, 1);
        return true;
    }

    synchronized int saveFactor() {
        if (!run.previewReady()) return 1;
        long budget = PhotoFiles.budget(context);
        return plan.canSample(budget) ? plan.exportSample(budget, minimumSample) : 0;
    }

    synchronized boolean beginSavePicker(long expected, int approvedFactor) {
        if (expected != run.generation || !canSave(expected)) return false;
        if (run.exportable(expected)) {
            checkAndSave(null);
            return true;
        }
        int factor = saveFactor();
        if (factor == 0 || approvedFactor < factor || approvedFactor <= 0) {
            error = new ErrorState(ErrorCategory.SAVE_FAILED, factor == 0 ? lowMemory() :
                    new IOException("Available memory changed. Choose Save again to review the new size."), false);
            publish();
            return true;
        }
        preparePhoto(expected, approvedFactor);
        return true;
    }

    private void preparePhoto(long id, int factor) {
        File source = inputFile;
        String name = sourceDisplayName;
        PhotoPlan header = plan;
        RenderSettings request = run.request;
        PhotoWorkflow photo = session.photo;
        File previous = photo.snapshot().get(0).output;
        begin(BusyState.PREPARING_PHOTO);
        task = worker.submit(() -> {
            File output = null;
            try {
                output = File.createTempFile("render-", ".jpg", dir);
                WireModels.RenderResult result = PhotoRender.render(assets.profilesDir.getPath(),
                        source, output, request, header, true, factor, PhotoFiles::reduce, null);
                Item item = new Item(name, factor > 1 ? Status.REDUCED : Status.READY, output, "", null, result);
                if (item.checksum < 0) throw new IOException("Cannot verify the prepared photo");
                synchronized (this) {
                    if (closed || !photo.completePhoto(id, item)) return;
                    if (previous != null) previous.delete();
                    output = null;
                    checkAndSave(null);
                }
            } catch (Throwable e) {
                synchronized (this) {
                    if (closed || id != photo.generation) return;
                    busy = BusyState.IDLE;
                    if (e instanceof WireModels.WireException && "LIMIT".equals(((WireModels.WireException) e).code)
                            && header.smallerAfterLimit(factor) > 0) {
                        minimumSample = header.smallerAfterLimit(factor);
                        error = new ErrorState(ErrorCategory.SAVE_FAILED,
                                new IOException("Choose Save Smaller Photo to review a safe size."), false);
                    } else {
                        error = new ErrorState(ErrorCategory.SAVE_FAILED, e, false);
                    }
                    publish();
                }
            } finally {
                if (output != null) output.delete();
            }
        });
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
        if (!canSave(id) || !run.exportable(id) || sources.contains(destination)) return false;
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
                PhotoWorkflow.writeAndClose(items, request,
                        PhotoFiles.createEmpty(context.getContentResolver(), destination));
                String actualName = PhotoFiles.savedName(context.getContentResolver(), destination);
                synchronized (this) {
                    savedName = actualName;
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
            displays.remove(run);
        }
        for (int index : missing) {
            Item item = items.get(index);
            if (item.beforeFile != null) item.beforeFile.delete();
            item.output.delete();
        }
        return true;
    }

    synchronized void retryLastFailure() {
        ErrorState error = currentError();
        if (error == null || !error.retryable || busy != BusyState.IDLE || closed) return;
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
        clean(session.all(), inputFile);
        session.reset(0);
        // Let any user-confirmed write finish before removing its source files.
        worker.shutdown();
    }
}
