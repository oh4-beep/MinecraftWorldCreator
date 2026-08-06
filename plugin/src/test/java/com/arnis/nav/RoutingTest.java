package com.arnis.nav;

import org.junit.jupiter.api.Test;

import java.util.ArrayList;
import java.util.List;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertFalse;
import static org.junit.jupiter.api.Assertions.assertTrue;

/**
 * Routing and search behaviour. All of this is Bukkit-free on purpose, so the
 * parts most likely to be wrong can be tested without booting a server.
 */
class RoutingTest {

    /**
     * A 5x5 lattice of streets on a 16-block spacing, ids running row-major.
     * Every edge is drivable unless {@code footOnly} names it.
     */
    private static RoadGraph grid(int size, int spacing, boolean footOnly) {
        int[][] nodes = new int[size * size][2];
        for (int row = 0; row < size; row++) {
            for (int col = 0; col < size; col++) {
                nodes[row * size + col][0] = col * spacing;
                nodes[row * size + col][1] = row * spacing;
            }
        }
        List<int[]> edges = new ArrayList<>();
        int car = footOnly ? 0 : 1;
        for (int row = 0; row < size; row++) {
            for (int col = 0; col < size; col++) {
                int id = row * size + col;
                if (col + 1 < size) {
                    edges.add(new int[]{id, id + 1, car});
                }
                if (row + 1 < size) {
                    edges.add(new int[]{id, id + size, car});
                }
            }
        }
        return new RoadGraph(nodes, edges.toArray(new int[0][]));
    }

    @Test
    void routesAcrossAGridAndTheStepsConnect() {
        RoadGraph graph = grid(5, 16, false);
        List<Integer> route = graph.route(0, 24, false);

        assertFalse(route.isEmpty(), "corner to corner should be routable");
        assertEquals(0, route.get(0));
        assertEquals(24, route.get(route.size() - 1));
        // A shortest path across a 4x4 lattice is 8 hops, so 9 nodes.
        assertEquals(9, route.size());

        // Every consecutive pair must be one grid step apart; a path that jumps
        // would send the player through buildings.
        for (int i = 0; i + 1 < route.size(); i++) {
            int dx = Math.abs(graph.nodeX(route.get(i)) - graph.nodeX(route.get(i + 1)));
            int dz = Math.abs(graph.nodeZ(route.get(i)) - graph.nodeZ(route.get(i + 1)));
            assertEquals(16, dx + dz, "step " + i + " is not a single grid move");
        }
    }

    @Test
    void carRoutingSkipsFootOnlyEdges() {
        RoadGraph walkable = grid(4, 16, true);
        assertFalse(walkable.route(0, 15, false).isEmpty(), "walking should work");
        assertTrue(walkable.route(0, 15, true).isEmpty(),
                "a footpath-only network must not produce a car route");
    }

    @Test
    void nearestNodeFindsTheClosestJunction() {
        RoadGraph graph = grid(5, 16, false);
        // Standing right on top of node 0.
        assertEquals(0, graph.nearestNode(0, 0, 64));
        // Just off the junction at (16, 0) -> node 1.
        assertEquals(1, graph.nearestNode(15, 2, 64));
        // Far outside the search radius.
        assertEquals(-1, graph.nearestNode(100000, 100000, 64));
    }

    @Test
    void disconnectedNetworksReportNoRoute() {
        int[][] nodes = {{0, 0}, {10, 0}, {500, 500}, {510, 500}};
        int[][] edges = {{0, 1, 1}, {2, 3, 1}};
        RoadGraph graph = new RoadGraph(nodes, edges);
        assertTrue(graph.route(0, 2, false).isEmpty(),
                "islands must not produce a bogus route");
        assertFalse(graph.route(0, 1, false).isEmpty());
    }

    @Test
    void searchRanksExactThenPrefixThenSubstring() {
        Place exact = new Place("Yarkon", "street", 0, 64, 0);
        Place prefix = new Place("Yarkon Park", "park", 10, 64, 0);
        Place wordStart = new Place("Ha Yarkon Street", "street", 20, 64, 0);
        Place substring = new Place("Beityarkon", "building", 30, 64, 0);

        assertTrue(exact.score("yarkon") > prefix.score("yarkon"));
        assertTrue(prefix.score("yarkon") > wordStart.score("yarkon"));
        assertTrue(wordStart.score("yarkon") > substring.score("yarkon"));
        assertEquals(-1, exact.score("dizengoff"));
    }

    @Test
    void searchIsCaseAndAccentInsensitive() {
        Place cafe = new Place("Café Rothschild", "cafe", 0, 64, 0);
        assertTrue(cafe.score(Place.fold("cafe")) >= 0);
        assertTrue(cafe.score(Place.fold("ROTHSCHILD")) >= 0);
        // Hebrew is left alone by the accent stripper.
        Place hebrew = new Place("דיזנגוף 61", "address", 0, 64, 0);
        assertTrue(hebrew.score(Place.fold("דיזנגוף")) >= 0);
    }

    @Test
    void bearingTellsLeftFromRight() {
        // Facing south (yaw 0 = +Z). A target further south is straight ahead.
        assertEquals(0.0, Bearing.relative(0, 0, 0f, 0, 100), 1.0);
        // Facing south, a target to the west (-X) is on the right.
        assertTrue(Bearing.relative(0, 0, 0f, -100, 0) > 45);
        // Facing south, a target to the east (+X) is on the left.
        assertTrue(Bearing.relative(0, 0, 0f, 100, 0) < -45);
        // Directly behind is a turnaround either way.
        assertTrue(Math.abs(Bearing.relative(0, 0, 0f, 0, -100)) > 135);
    }

    @Test
    void bearingStaysWithinHalfATurn() {
        // Whatever the yaw, the answer is the shorter way round.
        for (float yaw = -720; yaw <= 720; yaw += 37) {
            double bearing = Bearing.relative(0, 0, yaw, 50, 50);
            assertTrue(bearing >= -180.0 && bearing <= 180.0,
                    "bearing " + bearing + " out of range at yaw " + yaw);
        }
    }
}
