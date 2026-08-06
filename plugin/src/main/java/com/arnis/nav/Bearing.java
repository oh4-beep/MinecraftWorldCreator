package com.arnis.nav;

/**
 * Direction maths for the turn arrow, kept free of Bukkit so it can be tested
 * without a server.
 */
public final class Bearing {

    private Bearing() {
    }

    /**
     * Angle between where the player is looking and where they should go, in
     * degrees: negative is left, positive is right, 0 is straight ahead.
     *
     * <p>Minecraft yaw is 0 at south (+Z) and increases clockwise, so a target
     * bearing computed the same way subtracts cleanly.
     */
    public static double relative(double fromX, double fromZ, float yaw, int targetX, int targetZ) {
        double dx = targetX + 0.5 - fromX;
        double dz = targetZ + 0.5 - fromZ;
        double targetYaw = Math.toDegrees(Math.atan2(-dx, dz));
        double delta = targetYaw - yaw;
        // Normalise into [-180, 180] so "turn left" and "turn right" take the
        // shorter way round rather than a 350-degree right turn.
        delta = (delta + 180) % 360;
        if (delta < 0) {
            delta += 360;
        }
        return delta - 180;
    }

    /** Arrow glyph for a relative bearing. */
    public static String arrow(double relative) {
        double turn = Math.abs(relative);
        if (turn < 20) {
            return "↑";
        }
        if (turn < 65) {
            return relative > 0 ? "↗" : "↖";
        }
        if (turn < 135) {
            return relative > 0 ? "→" : "←";
        }
        return "↓";
    }

    /** Spoken instruction matching {@link #arrow(double)}. */
    public static String instruction(double relative) {
        double turn = Math.abs(relative);
        if (turn < 20) {
            return "straight on";
        }
        if (turn < 65) {
            return relative > 0 ? "bear right" : "bear left";
        }
        if (turn < 135) {
            return relative > 0 ? "turn right" : "turn left";
        }
        return "turn around";
    }

    /** Human-readable distance, switching to km once it gets long. */
    public static String distance(double metres) {
        return metres >= 1000
                ? String.format("%.1f km", metres / 1000.0)
                : String.format("%.0f m", metres);
    }
}
