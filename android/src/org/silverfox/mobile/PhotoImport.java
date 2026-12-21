package org.silverfox.mobile;

import java.io.Closeable;
import java.io.IOException;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.ExecutionException;
import java.util.concurrent.RejectedExecutionException;
import java.util.concurrent.SynchronousQueue;
import java.util.concurrent.ThreadPoolExecutor;
import java.util.concurrent.TimeUnit;

/** Keep the serial render worker interruptible even when a provider ignores cancellation. */
final class PhotoImport {
    interface Source {
        InputMedia.StagedInput read(PhotoImport job) throws IOException;
    }

    // Process-wide bounds also apply across Activity replacements. Leave room for a fresh
    // import alongside a stuck one. Never queue new imports behind unresponsive providers.
    private static final ThreadPoolExecutor READS = pool("photo-read");
    private static final ThreadPoolExecutor CLOSES = pool("photo-cancel");

    private static ThreadPoolExecutor pool(String name) {
        return new ThreadPoolExecutor(0, 2, 15, TimeUnit.SECONDS, new SynchronousQueue<>(), r -> {
            Thread thread = new Thread(r, name);
            thread.setDaemon(true);
            return thread;
        });
    }

    private volatile Closeable handle;
    private volatile boolean cancelled;

    // The caller also owns the resource in try-with-resources, including a late open.
    void track(Closeable resource) throws IOException {
        handle = resource;
        if (cancelled) throw new IOException("Import cancelled");
    }

    static InputMedia.StagedInput stage(Source source, Runnable cancelOpen) throws IOException {
        PhotoImport job = new PhotoImport();
        CompletableFuture<InputMedia.StagedInput> result = new CompletableFuture<>();
        try {
            READS.execute(() -> {
                try {
                    InputMedia.StagedInput input = source.read(job);
                    if (!result.complete(input)) input.file.delete();
                } catch (Throwable e) {
                    result.completeExceptionally(e);
                }
            });
            return result.get();
        } catch (InterruptedException interrupted) {
            job.cancelled = true;
            // Either the reader loses the handoff and deletes its file, or we own it.
            if (!result.cancel(false)) result.thenAccept(input -> input.file.delete());
            try {
                CLOSES.execute(() -> {
                    try {
                        Closeable handle = job.handle;
                        if (handle != null) handle.close();
                        else cancelOpen.run();
                    } catch (IOException | RuntimeException ignored) {}
                });
            } catch (RejectedExecutionException ignored) {
                // Even cancellation can block in another process. The result is abandoned.
            }
            Thread.currentThread().interrupt();
            throw new IOException("Import cancelled", interrupted);
        } catch (RejectedExecutionException full) {
            throw new IOException("Photo providers are busy. Try again.", full);
        } catch (ExecutionException failed) {
            Throwable cause = failed.getCause();
            if (cause instanceof IOException) throw (IOException) cause;
            throw new IOException("Cannot read photo", cause);
        }
    }
}
