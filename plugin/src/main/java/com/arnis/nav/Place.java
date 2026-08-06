package com.arnis.nav;

import java.text.Normalizer;
import java.util.Locale;

/**
 * One searchable location from {@code arnis_index.json}: a landmark, a street,
 * or a street address.
 *
 * <p>{@code searchKey} is the folded form of the name, computed once at load
 * time because search runs over every place on each query.
 */
public final class Place {
    public final String name;
    public final String kind;
    public final int x;
    public final int y;
    public final int z;
    private final String searchKey;

    public Place(String name, String kind, int x, int y, int z) {
        this.name = name;
        this.kind = kind == null ? "place" : kind;
        this.x = x;
        this.y = y;
        this.z = z;
        this.searchKey = fold(name);
    }

    /**
     * Case- and accent-insensitive form used for matching, so "Cafe" finds
     * "Café" and "rothschild" finds "Rothschild".
     */
    public static String fold(String value) {
        if (value == null) {
            return "";
        }
        String normalized = Normalizer.normalize(value, Normalizer.Form.NFD);
        // Strip combining marks; leaves Hebrew/Arabic letters untouched since
        // those are base characters, not diacritics.
        normalized = normalized.replaceAll("\\p{M}+", "");
        return normalized.toLowerCase(Locale.ROOT).trim();
    }

    /**
     * Match score against an already-folded query, or -1 for no match.
     * Higher is better: exact name beats a prefix, which beats a substring.
     */
    public int score(String foldedQuery) {
        if (foldedQuery.isEmpty()) {
            return -1;
        }
        if (searchKey.equals(foldedQuery)) {
            return 100;
        }
        if (searchKey.startsWith(foldedQuery)) {
            return 70;
        }
        // Word-start match: "yarkon" should rank well in "Ha Yarkon Street".
        int at = searchKey.indexOf(foldedQuery);
        if (at > 0 && searchKey.charAt(at - 1) == ' ') {
            return 55;
        }
        if (at >= 0) {
            return 30;
        }
        return -1;
    }

    /** Squared horizontal distance to a point, for "nearest match" ordering. */
    public long distanceSq(int fromX, int fromZ) {
        long dx = (long) x - fromX;
        long dz = (long) z - fromZ;
        return dx * dx + dz * dz;
    }
}
