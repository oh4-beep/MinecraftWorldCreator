package com.arnis.nav;

import java.util.ArrayList;
import java.util.Arrays;
import java.util.HashMap;
import java.util.List;
import java.util.Map;
import java.util.PriorityQueue;

/**
 * The street network of a generated world, as a flat node array with an
 * adjacency list, plus A* routing over it.
 *
 * <p>Routes follow real streets rather than pointing through buildings, which is
 * the whole difference between a compass and directions. Car mode drops edges
 * built from footways and steps.
 */
public final class RoadGraph {

    /** Side of one spatial-hash bucket, in blocks, for nearest-node lookup. */
    private static final int BUCKET = 64;

    private final int[] xs;
    private final int[] zs;
    /** Neighbour node ids per node, flattened via {@link #adjStart}. */
    private final int[] adj;
    private final int[] adjStart;
    /** Parallel to {@link #adj}: whether a car may use that edge. */
    private final boolean[] adjCar;
    /**
     * Connected-component label per node. Real street data always contains a few
     * stranded fragments — a service road clipped at the area boundary, a path
     * inside a park — and snapping a destination onto one of those makes routing
     * fail even though the network is otherwise fine.
     */
    private final int[] component;
    /** Label of the biggest component; the fallback when ends don't connect. */
    private final int largestComponent;

    private final Map<Long, int[]> buckets = new HashMap<>();

    public RoadGraph(int[][] nodes, int[][] edges) {
        int n = nodes.length;
        xs = new int[n];
        zs = new int[n];
        for (int i = 0; i < n; i++) {
            xs[i] = nodes[i][0];
            zs[i] = nodes[i][1];
        }

        // Build the adjacency list in two passes so it lands in flat arrays
        // rather than a few hundred thousand little List objects.
        int[] degree = new int[n];
        for (int[] e : edges) {
            if (e[0] < n && e[1] < n) {
                degree[e[0]]++;
                degree[e[1]]++;
            }
        }
        adjStart = new int[n + 1];
        for (int i = 0; i < n; i++) {
            adjStart[i + 1] = adjStart[i] + degree[i];
        }
        adj = new int[adjStart[n]];
        adjCar = new boolean[adjStart[n]];
        int[] cursor = Arrays.copyOf(adjStart, n);
        for (int[] e : edges) {
            if (e[0] >= n || e[1] >= n) {
                continue;
            }
            boolean car = e.length > 2 && e[2] == 1;
            adj[cursor[e[0]]] = e[1];
            adjCar[cursor[e[0]]++] = car;
            adj[cursor[e[1]]] = e[0];
            adjCar[cursor[e[1]]++] = car;
        }

        component = new int[n];
        Arrays.fill(component, -1);
        int label = 0;
        int[] stack = new int[n];
        for (int seed = 0; seed < n; seed++) {
            if (component[seed] >= 0) {
                continue;
            }
            int top = 0;
            stack[top++] = seed;
            component[seed] = label;
            while (top > 0) {
                int current = stack[--top];
                for (int i = adjStart[current]; i < adjStart[current + 1]; i++) {
                    int next = adj[i];
                    if (component[next] < 0) {
                        component[next] = label;
                        stack[top++] = next;
                    }
                }
            }
            label++;
        }

        int[] sizes = new int[label];
        for (int c : component) {
            sizes[c]++;
        }
        int biggest = -1;
        for (int i = 0; i < label; i++) {
            if (biggest < 0 || sizes[i] > sizes[biggest]) {
                biggest = i;
            }
        }
        largestComponent = biggest;

        // Spatial hash for "which node is closest to the player".
        Map<Long, List<Integer>> building = new HashMap<>();
        for (int i = 0; i < n; i++) {
            building.computeIfAbsent(bucketKey(xs[i], zs[i]), k -> new ArrayList<>()).add(i);
        }
        for (Map.Entry<Long, List<Integer>> entry : building.entrySet()) {
            List<Integer> list = entry.getValue();
            int[] arr = new int[list.size()];
            for (int i = 0; i < arr.length; i++) {
                arr[i] = list.get(i);
            }
            buckets.put(entry.getKey(), arr);
        }
    }

    public int size() {
        return xs.length;
    }

    public int nodeX(int id) {
        return xs[id];
    }

    public int nodeZ(int id) {
        return zs[id];
    }

    /** Connected-component label, so callers can tell what is reachable. */
    public int component(int id) {
        return component[id];
    }

    /**
     * Nearest node reachable from {@code fromNode}, or -1.
     *
     * <p>Falls back to {@link #nearestNode} semantics when no reachable node is
     * in range, so the caller can still offer straight-line guidance.
     */
    public int nearestReachableNode(int x, int z, int maxRadius, int fromNode) {
        if (fromNode < 0 || fromNode >= xs.length) {
            return nearestNode(x, z, maxRadius);
        }
        return nearestNodeInComponent(x, z, maxRadius, component[fromNode]);
    }

    /** Largest connected component's label: the city's main street network. */
    public int largestComponent() {
        return largestComponent;
    }

    /**
     * Snaps a start and a goal onto the <em>same</em> connected part of the
     * network, so routing between them can actually succeed.
     *
     * <p>Tries the network nearest the player first, since that is the one they
     * are standing on. If the destination is not reachable from there — the
     * player is on a stranded cul-de-sac, or the destination is — both ends fall
     * back to the main street network, which they can walk onto. Returns
     * {@code {start, goal}}, either of which may be -1 when nothing is in range.
     */
    public int[] snapPair(int startX, int startZ, int goalX, int goalZ, int maxRadius) {
        int start = nearestNode(startX, startZ, maxRadius);
        if (start >= 0) {
            int goal = nearestNodeInComponent(goalX, goalZ, maxRadius, component[start]);
            if (goal >= 0) {
                return new int[]{start, goal};
            }
        }
        int main = largestComponent;
        if (main < 0) {
            return new int[]{start, -1};
        }
        // Widen the search: reaching the main network may mean a longer hop.
        int wideRadius = maxRadius * 2;
        return new int[]{
                nearestNodeInComponent(startX, startZ, wideRadius, main),
                nearestNodeInComponent(goalX, goalZ, wideRadius, main)};
    }

    /** Nearest node carrying a given component label, or -1. */
    public int nearestNodeInComponent(int x, int z, int maxRadius, int wanted) {
        int best = -1;
        long bestDist = Long.MAX_VALUE;
        // Scan the same buckets nearestNode would, but keep only reachable nodes.
        int maxRing = Math.max(1, maxRadius / BUCKET) + 1;
        for (int ring = 0; ring <= maxRing; ring++) {
            for (int bx = -ring; bx <= ring; bx++) {
                for (int bz = -ring; bz <= ring; bz++) {
                    if (ring > 0 && Math.abs(bx) != ring && Math.abs(bz) != ring) {
                        continue;
                    }
                    int[] bucket = buckets.get(bucketKey(x + bx * BUCKET, z + bz * BUCKET));
                    if (bucket == null) {
                        continue;
                    }
                    for (int id : bucket) {
                        if (component[id] != wanted) {
                            continue;
                        }
                        long dx = (long) xs[id] - x;
                        long dz = (long) zs[id] - z;
                        long d = dx * dx + dz * dz;
                        if (d < bestDist) {
                            bestDist = d;
                            best = id;
                        }
                    }
                }
            }
            if (best >= 0 && ring > 0) {
                break;
            }
        }
        if (best >= 0 && bestDist > (long) maxRadius * maxRadius) {
            return -1;
        }
        return best;
    }

    private static long bucketKey(int x, int z) {
        return (((long) Math.floorDiv(x, BUCKET)) << 32) ^ (Math.floorDiv(z, BUCKET) & 0xFFFFFFFFL);
    }

    /**
     * Nearest graph node to a point, or -1 if nothing lies within
     * {@code maxRadius} blocks. Rings of buckets are searched outward so a
     * player standing on a road matches immediately.
     */
    public int nearestNode(int x, int z, int maxRadius) {
        int best = -1;
        long bestDist = Long.MAX_VALUE;
        int maxRing = Math.max(1, maxRadius / BUCKET) + 1;

        for (int ring = 0; ring <= maxRing; ring++) {
            for (int bx = -ring; bx <= ring; bx++) {
                for (int bz = -ring; bz <= ring; bz++) {
                    // Only the outer shell is new on each ring.
                    if (ring > 0 && Math.abs(bx) != ring && Math.abs(bz) != ring) {
                        continue;
                    }
                    int[] bucket = buckets.get(bucketKey(x + bx * BUCKET, z + bz * BUCKET));
                    if (bucket == null) {
                        continue;
                    }
                    for (int id : bucket) {
                        long dx = (long) xs[id] - x;
                        long dz = (long) zs[id] - z;
                        long d = dx * dx + dz * dz;
                        if (d < bestDist) {
                            bestDist = d;
                            best = id;
                        }
                    }
                }
            }
            // Once something is found, one more ring is enough to be sure a
            // closer node isn't sitting just across a bucket boundary.
            if (best >= 0 && ring > 0) {
                break;
            }
        }
        if (best >= 0 && bestDist > (long) maxRadius * maxRadius) {
            return -1;
        }
        return best;
    }

    private double dist(int a, int b) {
        double dx = xs[a] - (double) xs[b];
        double dz = zs[a] - (double) zs[b];
        return Math.sqrt(dx * dx + dz * dz);
    }

    /**
     * A* from {@code start} to {@code goal}, returning node ids in order, or an
     * empty list when the two are not connected (common when a destination sits
     * on an island of footpaths and the player asked for a car route).
     */
    public List<Integer> route(int start, int goal, boolean carOnly) {
        if (start < 0 || goal < 0 || start >= xs.length || goal >= xs.length) {
            return List.of();
        }
        if (start == goal) {
            return List.of(start);
        }

        int n = xs.length;
        double[] best = new double[n];
        Arrays.fill(best, Double.POSITIVE_INFINITY);
        int[] cameFrom = new int[n];
        Arrays.fill(cameFrom, -1);
        boolean[] settled = new boolean[n];

        PriorityQueue<long[]> open = new PriorityQueue<>((a, b) -> Double.compare(
                Double.longBitsToDouble(a[0]), Double.longBitsToDouble(b[0])));
        best[start] = 0;
        open.add(new long[]{Double.doubleToRawLongBits(dist(start, goal)), start});

        while (!open.isEmpty()) {
            long[] top = open.poll();
            int current = (int) top[1];
            if (settled[current]) {
                continue;
            }
            if (current == goal) {
                break;
            }
            settled[current] = true;

            for (int i = adjStart[current]; i < adjStart[current + 1]; i++) {
                if (carOnly && !adjCar[i]) {
                    continue;
                }
                int next = adj[i];
                if (settled[next]) {
                    continue;
                }
                double tentative = best[current] + dist(current, next);
                if (tentative < best[next]) {
                    best[next] = tentative;
                    cameFrom[next] = current;
                    double priority = tentative + dist(next, goal);
                    open.add(new long[]{Double.doubleToRawLongBits(priority), next});
                }
            }
        }

        if (cameFrom[goal] < 0 && goal != start) {
            return List.of();
        }
        List<Integer> path = new ArrayList<>();
        for (int at = goal; at >= 0; at = cameFrom[at]) {
            path.add(at);
            if (at == start) {
                break;
            }
        }
        java.util.Collections.reverse(path);
        return path.get(0) == start ? path : List.of();
    }
}
