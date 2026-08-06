package com.arnis.nav;

import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;

import java.io.IOException;
import java.io.Reader;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayList;
import java.util.Comparator;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Set;

/**
 * The {@code arnis_index.json} that Arnis writes next to a generated world:
 * every named place it built, plus the street network for routing.
 *
 * <p>Parsed by hand rather than via reflection so a future index version with
 * extra fields still loads instead of throwing.
 */
public final class WorldIndex {

    /** Index versions this plugin understands. */
    private static final int SUPPORTED_VERSION = 1;

    public final List<Place> places;
    public final RoadGraph graph;

    private WorldIndex(List<Place> places, RoadGraph graph) {
        this.places = places;
        this.graph = graph;
    }

    /** Loads the index for a world folder, or null when the world has none. */
    public static WorldIndex load(Path worldFolder) throws IOException {
        Path file = worldFolder.resolve("arnis_index.json");
        if (!Files.isRegularFile(file)) {
            return null;
        }

        JsonObject root;
        try (Reader reader = Files.newBufferedReader(file, StandardCharsets.UTF_8)) {
            root = JsonParser.parseReader(reader).getAsJsonObject();
        }

        int version = root.has("version") ? root.get("version").getAsInt() : 0;
        if (version != SUPPORTED_VERSION) {
            throw new IOException("arnis_index.json is version " + version
                    + ", this plugin understands version " + SUPPORTED_VERSION);
        }

        List<Place> places = new ArrayList<>();
        JsonArray placeArray = root.getAsJsonArray("places");
        if (placeArray != null) {
            for (JsonElement element : placeArray) {
                JsonObject o = element.getAsJsonObject();
                String name = o.get("name").getAsString();
                if (name == null || name.isBlank()) {
                    continue;
                }
                places.add(new Place(
                        name,
                        o.has("kind") ? o.get("kind").getAsString() : "place",
                        o.get("x").getAsInt(),
                        o.get("y").getAsInt(),
                        o.get("z").getAsInt()));
            }
        }

        RoadGraph graph = null;
        JsonObject graphObject = root.getAsJsonObject("graph");
        if (graphObject != null) {
            JsonArray nodeArray = graphObject.getAsJsonArray("nodes");
            JsonArray edgeArray = graphObject.getAsJsonArray("edges");
            if (nodeArray != null && nodeArray.size() > 0) {
                int[][] nodes = new int[nodeArray.size()][2];
                for (int i = 0; i < nodeArray.size(); i++) {
                    JsonArray pair = nodeArray.get(i).getAsJsonArray();
                    nodes[i][0] = pair.get(0).getAsInt();
                    nodes[i][1] = pair.get(1).getAsInt();
                }
                int edgeCount = edgeArray == null ? 0 : edgeArray.size();
                int[][] edges = new int[edgeCount][3];
                for (int i = 0; i < edgeCount; i++) {
                    JsonArray triple = edgeArray.get(i).getAsJsonArray();
                    edges[i][0] = triple.get(0).getAsInt();
                    edges[i][1] = triple.get(1).getAsInt();
                    edges[i][2] = triple.size() > 2 ? triple.get(2).getAsInt() : 1;
                }
                graph = new RoadGraph(nodes, edges);
            }
        }

        return new WorldIndex(places, graph);
    }

    public boolean hasRouting() {
        return graph != null && graph.size() > 0;
    }

    /**
     * Best matches for a query, strongest match first and, among equals, the
     * closest to {@code (nearX, nearZ)} — so "Dizengoff" finds the branch you
     * are standing next to rather than one across the city.
     */
    public List<Place> search(String query, int nearX, int nearZ, int limit) {
        String folded = Place.fold(query);
        if (folded.isEmpty()) {
            return List.of();
        }

        record Hit(Place place, int score, long distance) {
        }
        List<Hit> hits = new ArrayList<>();
        for (Place place : places) {
            int score = place.score(folded);
            if (score >= 0) {
                hits.add(new Hit(place, score, place.distanceSq(nearX, nearZ)));
            }
        }
        hits.sort(Comparator.comparingInt(Hit::score).reversed()
                .thenComparingLong(Hit::distance));

        List<Place> out = new ArrayList<>(Math.min(limit, hits.size()));
        // Addresses repeat a lot ("Dizengoff 61" on several building parts);
        // collapse identical name+position pairs so results stay readable.
        Set<String> seen = new LinkedHashSet<>();
        for (Hit hit : hits) {
            if (out.size() >= limit) {
                break;
            }
            if (seen.add(hit.place().name + "@" + hit.place().x + "," + hit.place().z)) {
                out.add(hit.place());
            }
        }
        return out;
    }

    /** Distinct categories present, most common first. */
    public List<String> categories() {
        java.util.Map<String, Integer> counts = new java.util.HashMap<>();
        for (Place place : places) {
            counts.merge(place.kind, 1, Integer::sum);
        }
        List<String> kinds = new ArrayList<>(counts.keySet());
        kinds.sort((a, b) -> counts.get(b) - counts.get(a));
        return kinds;
    }

    /** Places in a category, nearest to the given point first. */
    public List<Place> byCategory(String kind, int nearX, int nearZ, int limit) {
        List<Place> out = new ArrayList<>();
        for (Place place : places) {
            if (place.kind.equals(kind)) {
                out.add(place);
            }
        }
        out.sort(Comparator.comparingLong(p -> p.distanceSq(nearX, nearZ)));
        return out.size() > limit ? out.subList(0, limit) : out;
    }
}
