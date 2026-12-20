package org.silverfox.mobile;

import android.content.ContentResolver;
import android.content.Context;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.net.Uri;
import android.os.Handler;
import android.os.Looper;
import android.provider.OpenableColumns;

import java.io.File;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.Locale;
import java.util.UUID;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;
import java.util.concurrent.Future;
import java.util.concurrent.ThreadFactory;
import java.util.concurrent.atomic.AtomicLong;
import java.util.concurrent.atomic.AtomicReference;

/**
 * Owns the single background executor, immutable state snapshots, stale-result guard,
 * retained render output across device rotations, retry state, and cooperative cancellation.
 *
 * <p>Retained across configuration changes via {@code Activity.onRetainNonConfigurationInstance()}
 * and holds only the application {@link Context} so Activities are never leaked.
 */
public final class RenderController {

    public enum BusyState {
        IDLE,
        LOADING_PROFILES,
        IMPORTING_PHOTO,
        RENDERING_STATISTICAL,
        RENDERING_CRYSTAL,
        SAVING
    }

    public enum ErrorCategory {
        ASSETS_OR_CATALOG,
        INPUT_RAW_UNSUPPORTED,
        INPUT_FORMAT_UNSUPPORTED,
        INPUT_TOO_LARGE,
        INPUT_IO,
        RENDER_FAILED,
        SAVE_FAILED
    }

    public enum NoticeKind {
        NONE,
        CANCELLED,
        SAVED
    }

    public static final class RenderSettings {
        public final String mode;
        public final String filmId;
        public final int development;
        public final double ev;
        public final double grain;
        public final String printId;
        public final int grade;
        public final int seed;

        public RenderSettings(
                String mode,
                String filmId,
                int development,
                double ev,
                double grain,
                String printId,
                int grade,
                int seed
        ) {
            this.mode = WireModels.MODE_CRYSTAL.equals(mode)
                    ? WireModels.MODE_CRYSTAL
                    : WireModels.MODE_STATISTICAL;
            this.filmId = (filmId == null || filmId.isEmpty()) ? WireModels.DEFAULT_FILM_ID : filmId;
            this.development = Math.max(0, development);
            this.ev = clamp(ev, WireModels.MIN_EV, WireModels.MAX_EV, WireModels.DEFAULT_EV);
            this.grain = clamp(grain, WireModels.MIN_GRAIN, WireModels.MAX_GRAIN, WireModels.DEFAULT_GRAIN);
            this.printId = (printId == null || printId.isEmpty()) ? null : printId;
            this.grade = Math.max(0, grade);
            this.seed = seed >= 1 ? seed : WireModels.DEFAULT_SEED;
        }

        public static RenderSettings defaults() {
            return new RenderSettings(
                    WireModels.MODE_STATISTICAL,
                    WireModels.DEFAULT_FILM_ID,
                    0,
                    WireModels.DEFAULT_EV,
                    WireModels.DEFAULT_GRAIN,
                    null,
                    0,
                    WireModels.DEFAULT_SEED
            );
        }

        public RenderSettings normalizeForCatalog(WireModels.Catalog catalog) {
            if (catalog == null || catalog.films.isEmpty()) {
                return this;
            }
            WireModels.FilmInfo film = catalog.findFilm(filmId);
            if (film == null) {
                film = catalog.defaultFilm();
            }
            int dev = (development >= 0 && development < film.developments.size()) ? development : 0;
            String resolvedPrint = catalog.resolvePrintForFilm(film, printId);
            int resolvedGrade = 0;
            if (resolvedPrint != null) {
                WireModels.PrintInfo print = catalog.findPrint(resolvedPrint);
                if (print != null && grade >= 0 && grade < print.grades.size()) {
                    resolvedGrade = grade;
                }
            }
            return new RenderSettings(mode, film.id, dev, ev, grain, resolvedPrint, resolvedGrade, seed);
        }

        public WireModels.RenderRequest toWireRequest() {
            return new WireModels.RenderRequest(mode, filmId, development, ev, grain, printId, grade, seed);
        }

        private static double clamp(double v, double lo, double hi, double def) {
            if (!Double.isFinite(v)) {
                return def;
            }
            if (v < lo) {
                return lo;
            }
            if (v > hi) {
                return hi;
            }
            return v;
        }
    }

    public static final class RenderedOutput {
        public final File outputFile;
        public final Bitmap bitmap;
        public final WireModels.RenderResult result;
        public final RenderSettings producedBy;

        public RenderedOutput(
                File outputFile,
                Bitmap bitmap,
                WireModels.RenderResult result,
                RenderSettings producedBy
        ) {
            this.outputFile = outputFile;
            this.bitmap = bitmap;
            this.result = result;
            this.producedBy = producedBy;
        }
    }

    public static final class ErrorState {
        public final ErrorCategory category;
        public final String code;
        public final String detail;
        public final boolean retryable;

        public ErrorState(ErrorCategory category, String code, String detail, boolean retryable) {
            this.category = category;
            this.code = code;
            this.detail = detail;
            this.retryable = retryable;
        }
    }

    public static final class UiSnapshot {
        public final ProfileAssets.AssetBundle assets;
        public final WireModels.Catalog catalog;
        public final File inputFile;
        public final String sourceDisplayName;
        public final RenderSettings settings;
        public final RenderedOutput rendered;
        public final BusyState busy;
        public final ErrorState error;
        public final NoticeKind noticeKind;
        public final String noticeArg;
        public final long noticeId;

        public UiSnapshot(
                ProfileAssets.AssetBundle assets,
                WireModels.Catalog catalog,
                File inputFile,
                String sourceDisplayName,
                RenderSettings settings,
                RenderedOutput rendered,
                BusyState busy,
                ErrorState error,
                NoticeKind noticeKind,
                String noticeArg,
                long noticeId
        ) {
            this.assets = assets;
            this.catalog = catalog;
            this.inputFile = inputFile;
            this.sourceDisplayName = sourceDisplayName;
            this.settings = settings;
            this.rendered = rendered;
            this.busy = busy;
            this.error = error;
            this.noticeKind = noticeKind;
            this.noticeArg = noticeArg;
            this.noticeId = noticeId;
        }

        public boolean isRendering() {
            return busy == BusyState.RENDERING_STATISTICAL || busy == BusyState.RENDERING_CRYSTAL;
        }
    }

    public interface Listener {
        void onSnapshot(UiSnapshot snapshot);
    }

    private static final class RenderJob {
        final long generation;
        final File profilesDir;
        final File inputFile;
        final RenderSettings settings;

        RenderJob(long generation, File profilesDir, File inputFile, RenderSettings settings) {
            this.generation = generation;
            this.profilesDir = profilesDir;
            this.inputFile = inputFile;
            this.settings = settings;
        }
    }

    private enum FailedOp {
        NONE,
        BOOTSTRAP,
        IMPORT_URI,
        RENDER,
        SAVE_URI
    }

    private final Context appContext;
    private final File cacheWorkDir;
    private final Handler mainHandler = new Handler(Looper.getMainLooper());
    private final ExecutorService executor;
    private final Object stateLock = new Object();
    private final AtomicLong activeGeneration = new AtomicLong(0L);
    private final AtomicLong noticeSeq = new AtomicLong(0L);
    private final AtomicReference<RenderJob> pendingRenderJob = new AtomicReference<RenderJob>();

    private volatile Listener listener;
    private volatile boolean shutDown;

    // Guarded by stateLock
    private ProfileAssets.AssetBundle assets;
    private WireModels.Catalog catalog;
    private File inputFile;
    private String sourceDisplayName;
    private RenderSettings settings = RenderSettings.defaults();
    private RenderedOutput rendered;
    private BusyState busy = BusyState.IDLE;
    private ErrorState error;
    private NoticeKind noticeKind = NoticeKind.NONE;
    private String noticeArg;
    private long noticeId;
    private Future<?> activeRenderFuture;
    private FailedOp lastFailedOp = FailedOp.NONE;
    private Uri lastFailedImportUri;
    private Uri lastFailedSaveUri;

    public RenderController(Context context) {
        this.appContext = context.getApplicationContext();
        this.cacheWorkDir = new File(this.appContext.getCacheDir(), "silverfox_work");
        this.executor = Executors.newSingleThreadExecutor(new ThreadFactory() {
            @Override
            public Thread newThread(Runnable r) {
                Thread t = new Thread(r, "silverfox-worker");
                t.setDaemon(true);
                return t;
            }
        });
    }

    public void attach(Listener listener) {
        this.listener = listener;
        UiSnapshot snap = snapshot();
        if (listener != null) {
            listener.onSnapshot(snap);
        }
    }

    public void detach(Listener listener) {
        if (this.listener == listener) {
            this.listener = null;
        }
    }

    public UiSnapshot snapshot() {
        synchronized (stateLock) {
            return buildSnapshotLocked();
        }
    }

    private UiSnapshot buildSnapshotLocked() {
        return new UiSnapshot(
                assets,
                catalog,
                inputFile,
                sourceDisplayName,
                settings,
                rendered,
                busy,
                error,
                noticeKind,
                noticeArg,
                noticeId
        );
    }

    private void publishLocked() {
        final UiSnapshot snap = buildSnapshotLocked();
        mainHandler.post(new Runnable() {
            @Override
            public void run() {
                Listener l = listener;
                if (l != null) {
                    l.onSnapshot(snap);
                }
            }
        });
    }

    public void bootstrapIfNeeded() {
        synchronized (stateLock) {
            if (shutDown) {
                return;
            }
            if (catalog != null && assets != null) {
                return;
            }
            if (busy == BusyState.LOADING_PROFILES) {
                return;
            }
            busy = BusyState.LOADING_PROFILES;
            error = null;
            lastFailedOp = FailedOp.NONE;
            publishLocked();
        }

        executor.submit(new Runnable() {
            @Override
            public void run() {
                try {
                    ProfileAssets.AssetBundle bundle = ProfileAssets.ensureVerifiedAssets(appContext);
                    String rawCatalog = Native.catalog(bundle.profilesDir.getAbsolutePath());
                    WireModels.Catalog parsed = WireModels.Catalog.parseResponse(rawCatalog);
                    if (parsed.films.isEmpty()) {
                        throw new WireModels.WireException("empty_catalog", "No film profiles found in catalog.");
                    }
                    boolean shouldRender;
                    synchronized (stateLock) {
                        assets = bundle;
                        catalog = parsed;
                        settings = settings.normalizeForCatalog(parsed);
                        busy = BusyState.IDLE;
                        error = null;
                        lastFailedOp = FailedOp.NONE;
                        shouldRender = (inputFile != null && inputFile.isFile() && rendered == null);
                        publishLocked();
                    }
                    if (shouldRender) {
                        enqueueRender();
                    }
                } catch (Throwable t) {
                    String code = (t instanceof WireModels.WireException)
                            ? ((WireModels.WireException) t).code
                            : "assets_error";
                    String msg = (t instanceof WireModels.WireException)
                            ? ((WireModels.WireException) t).wireMessage
                            : (t.getMessage() != null ? t.getMessage() : t.getClass().getSimpleName());
                    synchronized (stateLock) {
                        busy = BusyState.IDLE;
                        error = new ErrorState(ErrorCategory.ASSETS_OR_CATALOG, code, msg, true);
                        lastFailedOp = FailedOp.BOOTSTRAP;
                        publishLocked();
                    }
                }
            }
        });
    }

    public void restorePersistedInputIfPresent(
            String persistedInputPath,
            String persistedDisplayName,
            RenderSettings restoredSettings
    ) {
        boolean triggerRender = false;
        synchronized (stateLock) {
            if (restoredSettings != null) {
                settings = restoredSettings.normalizeForCatalog(catalog);
            }
            if (inputFile == null && persistedInputPath != null && !persistedInputPath.isEmpty()) {
                File f = new File(persistedInputPath);
                if (f.isFile()) {
                    inputFile = f;
                    sourceDisplayName = persistedDisplayName;
                    triggerRender = (catalog != null && assets != null);
                }
            }
            publishLocked();
        }
        if (triggerRender) {
            enqueueRender();
        }
    }

    public void importPhotoUri(final Uri uri) {
        if (uri == null) {
            return;
        }
        final long importGen = activeGeneration.incrementAndGet();
        synchronized (stateLock) {
            if (shutDown) {
                return;
            }
            pendingRenderJob.set(null);
            busy = BusyState.IMPORTING_PHOTO;
            error = null;
            noticeKind = NoticeKind.NONE;
            lastFailedOp = FailedOp.NONE;
            lastFailedImportUri = uri;
            publishLocked();
        }

        executor.submit(new Runnable() {
            @Override
            public void run() {
                if (importGen != activeGeneration.get()) {
                    return;
                }
                ContentResolver cr = appContext.getContentResolver();
                String displayName = null;
                long reportedSize = -1L;
                String mimeType = null;
                try {
                    mimeType = cr.getType(uri);
                    Cursor cursor = cr.query(uri, new String[]{OpenableColumns.DISPLAY_NAME, OpenableColumns.SIZE}, null, null, null);
                    if (cursor != null) {
                        try {
                            if (cursor.moveToFirst()) {
                                int nameIdx = cursor.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                                if (nameIdx >= 0 && !cursor.isNull(nameIdx)) {
                                    displayName = cursor.getString(nameIdx);
                                }
                                int sizeIdx = cursor.getColumnIndex(OpenableColumns.SIZE);
                                if (sizeIdx >= 0 && !cursor.isNull(sizeIdx)) {
                                    reportedSize = cursor.getLong(sizeIdx);
                                }
                            }
                        } finally {
                            cursor.close();
                        }
                    }
                    InputStream in = cr.openInputStream(uri);
                    if (in == null) {
                        throw new InputMedia.MediaException(InputMedia.ErrorKind.IO_ERROR, "Could not open document stream.");
                    }
                    InputMedia.StagedInput staged;
                    try {
                        staged = InputMedia.stageToPrivateCache(in, cacheWorkDir, displayName, mimeType, reportedSize);
                    } finally {
                        try {
                            in.close();
                        } catch (IOException ignored) {
                        }
                    }
                    if (importGen != activeGeneration.get()) {
                        // Stale import superseded by a newer user action
                        //noinspection ResultOfMethodCallIgnored
                        staged.file.delete();
                        return;
                    }
                    File oldInput;
                    boolean canRender;
                    synchronized (stateLock) {
                        oldInput = inputFile;
                        inputFile = staged.file;
                        sourceDisplayName = staged.displayName;
                        busy = BusyState.IDLE;
                        error = null;
                        lastFailedOp = FailedOp.NONE;
                        canRender = (assets != null && catalog != null);
                        publishLocked();
                    }
                    if (oldInput != null && !oldInput.equals(staged.file)) {
                        //noinspection ResultOfMethodCallIgnored
                        oldInput.delete();
                    }
                    if (canRender) {
                        enqueueRender();
                    }
                } catch (InputMedia.MediaException e) {
                    ErrorCategory cat;
                    boolean retryable;
                    switch (e.kind) {
                        case RAW_NOT_SUPPORTED:
                            cat = ErrorCategory.INPUT_RAW_UNSUPPORTED;
                            retryable = false;
                            break;
                        case FORMAT_NOT_SUPPORTED:
                            cat = ErrorCategory.INPUT_FORMAT_UNSUPPORTED;
                            retryable = false;
                            break;
                        case TOO_LARGE:
                            cat = ErrorCategory.INPUT_TOO_LARGE;
                            retryable = false;
                            break;
                        default:
                            cat = ErrorCategory.INPUT_IO;
                            retryable = true;
                            break;
                    }
                    synchronized (stateLock) {
                        if (importGen == activeGeneration.get()) {
                            busy = BusyState.IDLE;
                            error = new ErrorState(cat, e.kind.name().toLowerCase(Locale.US), e.getMessage(), retryable);
                            lastFailedOp = retryable ? FailedOp.IMPORT_URI : FailedOp.NONE;
                            publishLocked();
                        }
                    }
                } catch (Throwable t) {
                    synchronized (stateLock) {
                        if (importGen == activeGeneration.get()) {
                            busy = BusyState.IDLE;
                            error = new ErrorState(
                                    ErrorCategory.INPUT_IO,
                                    "import_failed",
                                    t.getMessage() != null ? t.getMessage() : t.getClass().getSimpleName(),
                                    true
                            );
                            lastFailedOp = FailedOp.IMPORT_URI;
                            publishLocked();
                        }
                    }
                }
            }
        });
    }

    public void updateSettings(RenderSettings newSettings, boolean renderNow) {
        if (newSettings == null) {
            return;
        }
        boolean canRender;
        synchronized (stateLock) {
            if (shutDown) {
                return;
            }
            settings = newSettings.normalizeForCatalog(catalog);
            error = null;
            noticeKind = NoticeKind.NONE;
            canRender = renderNow && assets != null && catalog != null && inputFile != null && inputFile.isFile();
            publishLocked();
        }
        if (canRender) {
            enqueueRender();
        }
    }

    public void resetToRealFilm() {
        RenderSettings reset;
        synchronized (stateLock) {
            String currentMode = settings.mode;
            String currentFilmId = settings.filmId;
            String defaultPrint = null;
            if (catalog != null) {
                WireModels.FilmInfo film = catalog.findFilm(currentFilmId);
                if (film != null) {
                    defaultPrint = catalog.resolvePrintForFilm(film, film.defaultPrint);
                }
            }
            reset = new RenderSettings(
                    currentMode,
                    currentFilmId,
                    0,
                    WireModels.DEFAULT_EV,
                    WireModels.DEFAULT_GRAIN,
                    defaultPrint,
                    0,
                    WireModels.DEFAULT_SEED
            );
        }
        updateSettings(reset, true);
    }

    public void enqueueRender() {
        final RenderJob job;
        synchronized (stateLock) {
            if (shutDown || assets == null || catalog == null || inputFile == null || !inputFile.isFile()) {
                return;
            }
            long gen = activeGeneration.incrementAndGet();
            RenderSettings normalized = settings.normalizeForCatalog(catalog);
            settings = normalized;
            job = new RenderJob(gen, assets.profilesDir, inputFile, normalized);
            pendingRenderJob.set(job);
            busy = WireModels.MODE_CRYSTAL.equals(normalized.mode)
                    ? BusyState.RENDERING_CRYSTAL
                    : BusyState.RENDERING_STATISTICAL;
            error = null;
            noticeKind = NoticeKind.NONE;
            lastFailedOp = FailedOp.NONE;
            publishLocked();

            activeRenderFuture = executor.submit(new Runnable() {
                @Override
                public void run() {
                    drainPendingRender();
                }
            });
        }
    }

    private void drainPendingRender() {
        RenderJob job = pendingRenderJob.getAndSet(null);
        if (job == null) {
            return;
        }
        if (job.generation != activeGeneration.get() || shutDown) {
            return;
        }
        if (!cacheWorkDir.isDirectory() && !cacheWorkDir.mkdirs()) {
            reportRenderFailure(job.generation, "cache_error", "Could not create private render cache directory.");
            return;
        }

        String token = UUID.randomUUID().toString().replace("-", "");
        File outFile = new File(cacheWorkDir, "render-" + job.generation + "-" + token + ".jpg");
        try {
            WireModels.RenderRequest wireReq = job.settings.toWireRequest();
            String rawResponse = Native.render(
                    job.profilesDir.getAbsolutePath(),
                    job.inputFile.getAbsolutePath(),
                    outFile.getAbsolutePath(),
                    wireReq.toJson()
            );

            // Stale guard after JNI completes: discard output if superseded or cancelled
            if (job.generation != activeGeneration.get() || shutDown) {
                //noinspection ResultOfMethodCallIgnored
                outFile.delete();
                return;
            }

            WireModels.RenderResult result = WireModels.RenderResult.parseResponse(rawResponse);
            if (!outFile.isFile() || outFile.length() == 0L) {
                throw new WireModels.WireException("missing_output", "Native engine succeeded without writing output file.");
            }

            Bitmap decoded = BitmapFactory.decodeFile(outFile.getAbsolutePath());
            if (decoded == null) {
                throw new WireModels.WireException("decode_failed", "Rendered image could not be decoded.");
            }

            // Final stale guard right before atomic swap into retained result
            File oldOutput = null;
            boolean accepted = false;
            synchronized (stateLock) {
                if (job.generation == activeGeneration.get() && !shutDown) {
                    if (rendered != null && rendered.outputFile != null && !rendered.outputFile.equals(outFile)) {
                        oldOutput = rendered.outputFile;
                    }
                    rendered = new RenderedOutput(outFile, decoded, result, job.settings);
                    busy = BusyState.IDLE;
                    error = null;
                    lastFailedOp = FailedOp.NONE;
                    accepted = true;
                    publishLocked();
                }
            }
            if (!accepted) {
                decoded.recycle();
                //noinspection ResultOfMethodCallIgnored
                outFile.delete();
            } else if (oldOutput != null) {
                //noinspection ResultOfMethodCallIgnored
                oldOutput.delete();
            }
        } catch (Throwable t) {
            //noinspection ResultOfMethodCallIgnored
            outFile.delete();
            String code = (t instanceof WireModels.WireException)
                    ? ((WireModels.WireException) t).code
                    : "render_error";
            String msg = (t instanceof WireModels.WireException)
                    ? ((WireModels.WireException) t).wireMessage
                    : (t.getMessage() != null ? t.getMessage() : t.getClass().getSimpleName());
            reportRenderFailure(job.generation, code, msg);
        }
    }

    private void reportRenderFailure(long generation, String code, String msg) {
        synchronized (stateLock) {
            if (generation != activeGeneration.get() || shutDown) {
                return;
            }
            busy = BusyState.IDLE;
            error = new ErrorState(ErrorCategory.RENDER_FAILED, code, msg, true);
            lastFailedOp = FailedOp.RENDER;
            publishLocked();
        }
    }

    public void cancelActiveRender() {
        synchronized (stateLock) {
            if (busy != BusyState.RENDERING_STATISTICAL && busy != BusyState.RENDERING_CRYSTAL) {
                return;
            }
            activeGeneration.incrementAndGet();
            pendingRenderJob.set(null);
            if (activeRenderFuture != null) {
                activeRenderFuture.cancel(true);
                activeRenderFuture = null;
            }
            busy = BusyState.IDLE;
            error = null;
            noticeKind = NoticeKind.CANCELLED;
            noticeArg = null;
            noticeId = noticeSeq.incrementAndGet();
            publishLocked();
        }
    }

    public void saveRenderedToUri(final Uri destinationUri) {
        if (destinationUri == null) {
            return;
        }
        final File sourceToCopy;
        synchronized (stateLock) {
            if (shutDown) {
                return;
            }
            if (rendered == null || rendered.outputFile == null || !rendered.outputFile.isFile()) {
                return;
            }
            sourceToCopy = rendered.outputFile;
            busy = BusyState.SAVING;
            error = null;
            noticeKind = NoticeKind.NONE;
            lastFailedOp = FailedOp.NONE;
            lastFailedSaveUri = destinationUri;
            publishLocked();
        }

        executor.submit(new Runnable() {
            @Override
            public void run() {
                try {
                    ContentResolver cr = appContext.getContentResolver();
                    OutputStream out = cr.openOutputStream(destinationUri, "wt");
                    if (out == null) {
                        out = cr.openOutputStream(destinationUri);
                    }
                    if (out == null) {
                        throw new IOException("Could not open destination document for writing.");
                    }
                    try {
                        InputMedia.copyFileToStream(sourceToCopy, out);
                    } finally {
                        try {
                            out.close();
                        } catch (IOException ignored) {
                        }
                    }
                    String savedName = queryDisplayName(cr, destinationUri);
                    synchronized (stateLock) {
                        busy = BusyState.IDLE;
                        error = null;
                        noticeKind = NoticeKind.SAVED;
                        noticeArg = savedName != null ? savedName : "Silverfox.jpg";
                        noticeId = noticeSeq.incrementAndGet();
                        lastFailedOp = FailedOp.NONE;
                        publishLocked();
                    }
                } catch (Throwable t) {
                    synchronized (stateLock) {
                        busy = BusyState.IDLE;
                        error = new ErrorState(
                                ErrorCategory.SAVE_FAILED,
                                "save_failed",
                                t.getMessage() != null ? t.getMessage() : t.getClass().getSimpleName(),
                                true
                        );
                        lastFailedOp = FailedOp.SAVE_URI;
                        publishLocked();
                    }
                }
            }
        });
    }

    private static String queryDisplayName(ContentResolver cr, Uri uri) {
        Cursor c = null;
        try {
            c = cr.query(uri, new String[]{OpenableColumns.DISPLAY_NAME}, null, null, null);
            if (c != null && c.moveToFirst()) {
                int idx = c.getColumnIndex(OpenableColumns.DISPLAY_NAME);
                if (idx >= 0 && !c.isNull(idx)) {
                    return c.getString(idx);
                }
            }
        } catch (Throwable ignored) {
        } finally {
            if (c != null) {
                c.close();
            }
        }
        return null;
    }

    public void retryLastFailure() {
        FailedOp op;
        Uri importUri;
        Uri saveUri;
        synchronized (stateLock) {
            op = lastFailedOp;
            importUri = lastFailedImportUri;
            saveUri = lastFailedSaveUri;
        }
        switch (op) {
            case BOOTSTRAP:
                bootstrapIfNeeded();
                break;
            case IMPORT_URI:
                if (importUri != null) {
                    importPhotoUri(importUri);
                }
                break;
            case RENDER:
                enqueueRender();
                break;
            case SAVE_URI:
                if (saveUri != null) {
                    saveRenderedToUri(saveUri);
                }
                break;
            default:
                break;
        }
    }

    public void shutdown() {
        synchronized (stateLock) {
            shutDown = true;
            activeGeneration.incrementAndGet();
            pendingRenderJob.set(null);
            listener = null;
        }
        executor.shutdownNow();
    }
}
