package org.silverfox.mobile;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.Typeface;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewConfiguration;

/**
 * Recessed photo well that displays the rendered film image and, in statistical Develop mode,
 * overlays a high-contrast central 1 mm × 1 mm reticle showing the exact patch inspected
 * in crystal mode (on a standard 36 mm frame).
 */
public final class PreviewView extends View {
    private static final float FRAME_LONG_SIDE_MM = 36.0f;

    private final Paint bitmapPaint = new Paint(Paint.FILTER_BITMAP_FLAG | Paint.ANTI_ALIAS_FLAG);
    private final Paint wellPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint borderPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint reticleShadowPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint reticleLightPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelBgPaint = new Paint(Paint.ANTI_ALIAS_FLAG);
    private final Paint labelTextPaint = new Paint(Paint.ANTI_ALIAS_FLAG);

    private final Rect srcRect = new Rect();
    private final RectF dstRect = new RectF();
    private final RectF wellRect = new RectF();
    private final RectF patchRect = new RectF();
    private final RectF labelRect = new RectF();

    private Bitmap bitmap, before;
    private final PreviewGesture gesture;
    private final int doubleTapSlop;
    private long lastTap = -1;
    private float tapX, tapY;
    private final Runnable compare = this::startComparison;
    private final RectF sourceFrame = new RectF();
    private boolean showCenterPatchMarker, fullComparison;
    private ThemePalette palette = ThemePalette.SILVER;
    private final float density;

    public PreviewView(Context context) {
        super(context);
        ViewConfiguration config = ViewConfiguration.get(context);
        gesture = new PreviewGesture(config.getScaledTouchSlop());
        doubleTapSlop = config.getScaledDoubleTapSlop();
        this.density = context.getResources().getDisplayMetrics().density;

        borderPaint.setStyle(Paint.Style.STROKE);
        borderPaint.setStrokeWidth(Math.max(1f, density));

        reticleShadowPaint.setStyle(Paint.Style.STROKE);
        reticleShadowPaint.setColor(0xD8141822);
        reticleShadowPaint.setStrokeWidth(Math.max(3f, 3.0f * density));

        reticleLightPaint.setStyle(Paint.Style.STROKE);
        reticleLightPaint.setColor(0xFFFBFBFC);
        reticleLightPaint.setStrokeWidth(Math.max(1.5f, 1.5f * density));

        labelBgPaint.setStyle(Paint.Style.FILL);
        labelBgPaint.setColor(0xD81D1F23);

        labelTextPaint.setColor(0xFFF5F6F8);
        labelTextPaint.setTextSize(11f * density);
        labelTextPaint.setTypeface(Typeface.create(Typeface.SANS_SERIF, Typeface.BOLD));
        labelTextPaint.setTextAlign(Paint.Align.CENTER);

        setImportantForAccessibility(IMPORTANT_FOR_ACCESSIBILITY_YES);
    }

    public void setPalette(ThemePalette palette) {
        if (palette != null) {
            this.palette = palette;
            invalidate();
        }
    }

    public void setRenderedImage(Bitmap bitmap, Bitmap original, boolean statisticalMode, String contentDescription) {
        if (this.bitmap != bitmap || before != original) {
            endComparison();
            gesture.reset();
        }
        before = original;
        this.bitmap = bitmap;
        fullComparison = statisticalMode;
        this.showCenterPatchMarker = statisticalMode && bitmap != null;
        setContentDescription(contentDescription);
        invalidate();
    }

    void setHalationImages(Bitmap selected, Bitmap stock, String description) {
        setRenderedImage(selected, stock, false, description);
        fullComparison = true;
    }

    private void startComparison() {
        if (before == null || bitmap == null) return;
        gesture.hold();
        invalidate();
    }

    private void capture(boolean capture) {
        if (getParent() != null) getParent().requestDisallowInterceptTouchEvent(capture);
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (bitmap == null) return super.onTouchEvent(event);
        int action = event.getActionMasked();
        if (action == MotionEvent.ACTION_CANCEL) {
            endComparison();
            return true;
        }
        // Use the first two surviving pointers. Rebase on both entry and exit,
        // including when a third pointer replaces a lifted one.
        int skip = action == MotionEvent.ACTION_POINTER_UP ? event.getActionIndex() : -1;
        int i = skip == 0 ? 1 : 0;
        int j = i + 1;
        if (j == skip) j++;
        float x = event.getX(i) - getWidth() / 2f, y = event.getY(i) - getHeight() / 2f;
        float span = 0;
        if (j < event.getPointerCount()) {
            float dx = event.getX(j) - event.getX(i), dy = event.getY(j) - event.getY(i);
            x += dx / 2;
            y += dy / 2;
            span = (float) Math.hypot(dx, dy);
        }
        switch (action) {
            case MotionEvent.ACTION_DOWN:
                removeCallbacks(compare);
                if (lastTap >= 0 && event.getEventTime() - lastTap <= ViewConfiguration.getDoubleTapTimeout()
                        && Math.hypot(x - tapX, y - tapY) <= doubleTapSlop) {
                    gesture.reset();
                    lastTap = -1;
                    capture(false);
                    break;
                }
                lastTap = -1;
                gesture.down(x, y);
                capture(gesture.zoom > 1);
                if (before != null) postDelayed(compare, ViewConfiguration.getLongPressTimeout());
                break;
            case MotionEvent.ACTION_POINTER_DOWN:
            case MotionEvent.ACTION_POINTER_UP:
                removeCallbacks(compare);
                gesture.pointers(x, y, span);
                capture(true);
                break;
            case MotionEvent.ACTION_MOVE:
                gesture.move(x, y, span);
                if (!gesture.still()) removeCallbacks(compare);
                break;
            case MotionEvent.ACTION_UP:
                boolean tap = gesture.still() && !gesture.comparing
                        && event.getEventTime() - event.getDownTime() < ViewConfiguration.getTapTimeout();
                endComparison();
                if (tap) {
                    lastTap = event.getEventTime();
                    tapX = x;
                    tapY = y;
                }
                break;
        }
        invalidate();
        return true;
    }

    void endComparison() {
        removeCallbacks(compare);
        gesture.cancel();
        lastTap = -1;
        capture(false);
        invalidate();
    }

    @Override
    protected void onDetachedFromWindow() {
        endComparison();
        super.onDetachedFromWindow();
    }

    @Override
    protected void onDraw(Canvas canvas) {
        super.onDraw(canvas);

        float w = getWidth();
        float h = getHeight();
        if (w <= 0f || h <= 0f) {
            return;
        }

        float radius = 14f * density;
        float inset = Math.max(1f, density);
        wellRect.set(inset, inset, w - inset, h - inset);

        wellPaint.setColor(palette.pit);
        canvas.drawRoundRect(wellRect, radius, radius, wellPaint);

        if (bitmap != null && !bitmap.isRecycled() && bitmap.getWidth() > 0 && bitmap.getHeight() > 0) {
            float pad = 10f * density;
            float availW = Math.max(1f, w - 2f * pad);
            float availH = Math.max(1f, h - 2f * pad);
            float bw = bitmap.getWidth();
            float bh = bitmap.getHeight();
            float scale = Math.min(availW / bw, availH / bh);
            gesture.layout(availW, availH, bw * scale, bh * scale);
            float drawW = bw * scale * gesture.zoom;
            float drawH = bh * scale * gesture.zoom;
            float left = (w - drawW) * 0.5f + gesture.x;
            float top = (h - drawH) * 0.5f + gesture.y;
            canvas.save();
            canvas.clipRect(pad, pad, w - pad, h - pad);

            srcRect.set(0, 0, bitmap.getWidth(), bitmap.getHeight());
            dstRect.set(left, top, left + drawW, top + drawH);
            if (gesture.comparing && before != null) {
                sourceFrame.set(dstRect);
                if (!fullComparison) {
                    // Keep the subpixel center and 1/36 framing even on a small sampled source.
                    float zoom = drawW * FRAME_LONG_SIDE_MM / Math.max(before.getWidth(), before.getHeight());
                    float dx = zoom * before.getWidth() / 2, dy = zoom * before.getHeight() / 2;
                    float cx = dstRect.centerX(), cy = dstRect.centerY();
                    sourceFrame.set(cx - dx, cy - dy, cx + dx, cy + dy);
                }
                canvas.save();
                canvas.clipRect(dstRect);
                canvas.drawBitmap(before, null, sourceFrame, bitmapPaint);
                canvas.restore();
            } else {
                canvas.drawBitmap(bitmap, srcRect, dstRect, bitmapPaint);
            }

            if (showCenterPatchMarker && !gesture.comparing) {
                drawCenterPatchReticle(canvas, dstRect);
            }
            canvas.restore();
        }

        borderPaint.setColor(palette.line);
        canvas.drawRoundRect(wellRect, radius, radius, borderPaint);
    }

    private void drawCenterPatchReticle(Canvas canvas, RectF imageRect) {
        float longSidePx = Math.max(imageRect.width(), imageRect.height());
        // Physical 1 mm side length on a 36 mm film frame
        float trueMmPx = longSidePx / FRAME_LONG_SIDE_MM;
        float boxSide = Math.min(Math.min(imageRect.width(), imageRect.height()), trueMmPx);

        float cx = imageRect.centerX();
        float cy = imageRect.centerY();
        float half = boxSide * 0.5f;
        patchRect.set(cx - half, cy - half, cx + half, cy + half);

        // Dual-stroke center box for visibility over any scene luminance
        canvas.drawRect(patchRect, reticleShadowPaint);
        canvas.drawRect(patchRect, reticleLightPaint);

        // Short precision crosshair ticks outside the 1 mm square so the center is unmistakable
        float gap = 3f * density;
        float tick = 6f * density;
        drawTickPair(canvas, cx, patchRect.top - gap, cx, patchRect.top - gap - tick);
        drawTickPair(canvas, cx, patchRect.bottom + gap, cx, patchRect.bottom + gap + tick);
        drawTickPair(canvas, patchRect.left - gap, cy, patchRect.left - gap - tick, cy);
        drawTickPair(canvas, patchRect.right + gap, cy, patchRect.right + gap + tick, cy);

        // Compact "1 mm" badge right below the reticle if space permits
        String tag = "1 mm";
        float textW = labelTextPaint.measureText(tag);
        float pillW = textW + 12f * density;
        float pillH = 18f * density;
        float pillTop = patchRect.bottom + gap + tick + 4f * density;
        if (pillTop + pillH > imageRect.bottom - 4f * density) {
            pillTop = patchRect.top - gap - tick - 4f * density - pillH;
        }
        if (pillTop >= imageRect.top + 4f * density && pillTop + pillH <= imageRect.bottom - 4f * density) {
            labelRect.set(cx - pillW * 0.5f, pillTop, cx + pillW * 0.5f, pillTop + pillH);
            float pillRadius = 6f * density;
            canvas.drawRoundRect(labelRect, pillRadius, pillRadius, labelBgPaint);
            Paint.FontMetrics fm = labelTextPaint.getFontMetrics();
            float textY = labelRect.centerY() - (fm.ascent + fm.descent) * 0.5f;
            canvas.drawText(tag, labelRect.centerX(), textY, labelTextPaint);
        }
    }

    private void drawTickPair(Canvas canvas, float x0, float y0, float x1, float y1) {
        canvas.drawLine(x0, y0, x1, y1, reticleShadowPaint);
        canvas.drawLine(x0, y0, x1, y1, reticleLightPaint);
    }
}
