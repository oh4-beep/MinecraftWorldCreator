package com.arnis.nav;

import org.bukkit.Location;

import java.util.List;

/** One player's active route: where they're going and how far along they are. */
public final class NavSession {

    public enum Mode {
        WALK("on foot"),
        CAR("by car");

        public final String label;

        Mode(String label) {
            this.label = label;
        }
    }

    public final Place destination;
    public final Mode mode;
    /** Route as world positions; empty when navigating in a straight line. */
    public final List<int[]> path;
    /** How far along {@link #path} the player currently is. */
    public int progress;

    public NavSession(Place destination, Mode mode, List<int[]> path) {
        this.destination = destination;
        this.mode = mode;
        this.path = path;
    }

    public boolean hasRoute() {
        return !path.isEmpty();
    }

    /**
     * Advances {@link #progress} to the closest point ahead of the player.
     *
     * <p>Only a window forward of the current position is considered, so a route
     * that doubles back on itself doesn't teleport the player's progress to the
     * far leg when the two run side by side.
     */
    public void advance(Location location) {
        if (path.isEmpty()) {
            return;
        }
        int px = location.getBlockX();
        int pz = location.getBlockZ();
        int bestIndex = progress;
        long bestDist = Long.MAX_VALUE;
        int window = Math.min(path.size(), progress + 48);

        for (int i = progress; i < window; i++) {
            int[] point = path.get(i);
            long dx = (long) point[0] - px;
            long dz = (long) point[1] - pz;
            long d = dx * dx + dz * dz;
            if (d < bestDist) {
                bestDist = d;
                bestIndex = i;
            }
        }
        progress = bestIndex;
    }

    /** Metres still to walk along the route, or straight-line when unrouted. */
    public double remainingDistance(Location from) {
        if (path.isEmpty()) {
            return horizontalDistance(from, destination.x, destination.z);
        }
        double total = 0;
        for (int i = progress; i + 1 < path.size(); i++) {
            int[] a = path.get(i);
            int[] b = path.get(i + 1);
            total += Math.hypot(a[0] - (double) b[0], a[1] - (double) b[1]);
        }
        // Plus however far the player is from the route itself.
        int[] current = path.get(progress);
        total += horizontalDistance(from, current[0], current[1]);
        return total;
    }

    /**
     * The point to steer towards: far enough ahead that the arrow doesn't jitter
     * on every block, close enough that it still reflects the next turn.
     */
    public int[] steerTarget(Location from) {
        if (path.isEmpty()) {
            return new int[]{destination.x, destination.z};
        }
        final double lookAhead = 12.0;
        for (int i = progress; i < path.size(); i++) {
            int[] point = path.get(i);
            if (horizontalDistance(from, point[0], point[1]) >= lookAhead) {
                return point;
            }
        }
        return path.get(path.size() - 1);
    }

    public static double horizontalDistance(Location from, int x, int z) {
        return Math.hypot(from.getX() - x, from.getZ() - z);
    }
}
