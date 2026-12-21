package org.silverfox.mobile;

/** A new clock per photo, started after calibration. No estimate during setup or finishing. */
final class CrystalProgress {
    private long start = -1;
    private int samples;
    double fraction = -1;
    long seconds = -1;

    void update(double done, long millis) {
        if (!Double.isFinite(done) || done <= fraction || done > 1 || done < 0) return;
        fraction = done;
        if (done == 0) {
            start = millis;
        } else if (done == 1) {
            seconds = -1;
        } else if (start >= 0 && ++samples >= 2 && millis - start >= 500) {
            seconds = (long) Math.ceil((millis - start) * (1.0 - done) / done / 1000);
        }
    }
}
