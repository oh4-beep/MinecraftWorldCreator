package com.arnis.nav;

import org.junit.jupiter.api.Test;

import java.nio.file.Files;
import java.nio.file.Path;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertTrue;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

/**
 * End-to-end check against a world Arnis actually generated.
 *
 * <p>Skipped unless {@code ARNIS_WORLD} points at a world folder containing an
 * {@code arnis_index.json}, since the file is far too large to commit:
 *
 * <pre>ARNIS_WORLD=/path/to/"Arnis World 1" gradle test</pre>
 */
class RealIndexTest {

    private static Path worldFolder() {
        String path = System.getenv("ARNIS_WORLD");
        assumeTrue(path != null && !path.isBlank(), "ARNIS_WORLD not set");
        Path folder = Path.of(path);
        assumeTrue(Files.isRegularFile(folder.resolve("arnis_index.json")),
                "no arnis_index.json in " + folder);
        return folder;
    }

    @Test
    void loadsRealIndexAndRoutesBetweenTwoPlaces() throws Exception {
        WorldIndex index = WorldIndex.load(worldFolder());
        assertNotNull(index, "index should load");
        assertFalse(index.places.isEmpty(), "a city should yield places");
        assertTrue(index.hasRouting(), "a city should yield a road network");

        System.out.println("places=" + index.places.size()
                + " roadNodes=" + index.graph.size()
                + " categories=" + index.categories().size());

        // Route between two places far enough apart to need real navigation.
        Place origin = index.places.get(0);
        Place far = index.places.stream()
                .max(java.util.Comparator.comparingLong(p -> p.distanceSq(origin.x, origin.z)))
                .orElseThrow();

        // Real street data always has a few stranded fragments where the area was
        // clipped, so both ends must snap onto one connected network.
        int[] ends = index.graph.snapPair(origin.x, origin.z, far.x, far.z, 256);
        int start = ends[0];
        int goal = ends[1];
        assertTrue(start >= 0 && goal >= 0, "both ends should snap onto a road");
        assertEquals(index.graph.component(start), index.graph.component(goal),
                "reachable snapping must land in the player's own component");

        List<Integer> route = index.graph.route(start, goal, false);
        assertFalse(route.isEmpty(), "same-component nodes must be routable");

        // The route must be a chain of genuinely adjacent junctions, and it must
        // not be wildly longer than flying straight there.
        double routeLength = 0;
        for (int i = 0; i + 1 < route.size(); i++) {
            double dx = index.graph.nodeX(route.get(i)) - (double) index.graph.nodeX(route.get(i + 1));
            double dz = index.graph.nodeZ(route.get(i)) - (double) index.graph.nodeZ(route.get(i + 1));
            double step = Math.hypot(dx, dz);
            assertTrue(step < 500, "route step of " + (int) step + " blocks looks like a jump");
            routeLength += step;
        }
        double straight = Math.hypot(
                index.graph.nodeX(start) - (double) index.graph.nodeX(goal),
                index.graph.nodeZ(start) - (double) index.graph.nodeZ(goal));
        System.out.printf("route: %d hops, %.0f blocks vs %.0f straight (detour x%.2f)%n",
                route.size(), routeLength, straight, routeLength / Math.max(1, straight));
        assertTrue(routeLength >= straight * 0.9,
                "a street route cannot be shorter than the straight line");
        assertTrue(routeLength < straight * 4,
                "street route should not be four times the straight-line distance");
    }

    @Test
    void searchFindsStreetsAndAddresses() throws Exception {
        WorldIndex index = WorldIndex.load(worldFolder());
        assertNotNull(index);

        // Whatever the city, searching a street's own name must return it first.
        Place someStreet = index.places.stream()
                .filter(p -> p.kind.equals("street"))
                .findFirst()
                .orElse(null);
        assumeTrue(someStreet != null, "no streets in this index");

        List<Place> hits = index.search(someStreet.name, someStreet.x, someStreet.z, 5);
        assertFalse(hits.isEmpty(), "searching a known street should return it");
        System.out.println("search '" + someStreet.name + "' -> " + hits.get(0).name
                + " (" + hits.get(0).kind + ")");
        assertTrue(hits.get(0).name.equalsIgnoreCase(someStreet.name),
                "the exact name should rank first, got " + hits.get(0).name);
    }
}
