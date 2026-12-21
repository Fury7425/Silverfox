package org.silverfox.mobile;

import java.io.File;
import java.io.IOException;

/** Worker-only bridge shared by single saves, batch renders and host regression tests. */
final class PhotoRender {
    private PhotoRender() {}

    interface Sampler {
        File reduce(File original, PhotoPlan header, int factor) throws IOException;
    }

    // A full photo always starts from the pristine input, including when consent
    // permits sampling. The preview and patch files are never inputs to this API.
    static WireModels.RenderResult render(String profiles, File original, File output,
            RenderSettings settings, PhotoPlan plan, boolean photo, int factor,
            Sampler sampler, Native.Progress progress) throws IOException, WireModels.WireException {
        boolean patch = WireModels.MODE_CRYSTAL.equals(settings.mode);
        if ((photo && patch) || factor <= 0 || (!photo && factor != plan.previewSample()))
            throw new IOException("Invalid render plan");
        File source = original;
        try {
            if (factor > 1) source = sampler.reduce(original, plan, factor);
            PhotoPlan actual = factor == 1 ? plan : new PhotoPlan(Native.inspectInput(source.getPath()));
            if ((factor > 1 && actual.orientation != 1)
                    || !plan.validSample(factor, actual.orientedWidth(), actual.orientedHeight()))
                throw new IOException("Invalid source sample");
            String raw = Native.renderWithProgress(profiles, source.getPath(), output.getPath(),
                    settings.toWireRequest().toJson(photo), progress);
            WireModels.RenderResult result = WireModels.RenderResult.parseResponse(raw);
            if (!settings.mode.equals(result.mode) || !settings.filmId.equals(result.film)
                    || result.sourceWidth != actual.orientedWidth() || result.sourceHeight != actual.orientedHeight()
                    || (photo && (result.width != result.sourceWidth || result.height != result.sourceHeight
                        || result.workingWidth != result.width || result.workingHeight != result.height))
                    || (patch && (result.width != 250 || result.height != 250 || result.areaMm == null
                        || result.areaMm.length != 4 || result.areaMm[2] != 1 || result.areaMm[3] != 1))
                    || output.length() == 0) throw new IOException("Invalid render result");
            return result;
        } finally {
            if (!original.equals(source)) source.delete();
        }
    }
}
