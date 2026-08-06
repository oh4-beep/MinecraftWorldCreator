package com.arnis.nav;

import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import net.kyori.adventure.text.format.TextDecoration;
import org.bukkit.Material;
import org.bukkit.entity.Player;
import org.bukkit.event.EventHandler;
import org.bukkit.event.Listener;
import org.bukkit.event.inventory.InventoryClickEvent;
import org.bukkit.inventory.Inventory;
import org.bukkit.inventory.ItemStack;
import org.bukkit.inventory.meta.ItemMeta;

import java.util.ArrayList;
import java.util.List;
import java.util.Map;
import java.util.UUID;
import java.util.WeakHashMap;

/**
 * The browsable world map, rendered as a chest menu.
 *
 * <p>A server-side plugin can't open a real map screen on a key press — the
 * server never sees the keyboard. A chest inventory is the one full-screen
 * surface it can open, so categories and landmarks are laid out there and each
 * entry is clickable.
 */
public final class MapMenu implements Listener {

    private static final int SIZE = 54;
    private static final Component TITLE =
            Component.text("World Map", NamedTextColor.DARK_AQUA, TextDecoration.BOLD);

    /** What each open menu is showing, so clicks can be interpreted. */
    private record View(String category, List<Place> entries) {
    }

    private final Map<UUID, View> open = new WeakHashMap<>();
    private final ArnisNavigatorPlugin plugin;

    public MapMenu(ArnisNavigatorPlugin plugin) {
        this.plugin = plugin;
    }

    /** Icon chosen to make categories scannable at a glance. */
    private static Material iconFor(String kind) {
        return switch (kind) {
            case "street", "address" -> Material.OAK_SIGN;
            case "park", "garden", "grass" -> Material.OAK_SAPLING;
            case "restaurant", "fast_food", "cafe", "bar", "pub" -> Material.BREAD;
            case "school", "university", "college", "library" -> Material.BOOK;
            case "hospital", "clinic", "pharmacy", "doctors" -> Material.RED_BED;
            case "hotel", "hostel", "museum", "attraction" -> Material.PAINTING;
            case "station", "bus_stop", "subway_entrance" -> Material.RAIL;
            case "supermarket", "convenience", "mall" -> Material.CHEST;
            case "place_of_worship", "monument", "memorial", "ruins" -> Material.CHISELED_STONE_BRICKS;
            case "building", "house", "apartments" -> Material.BRICKS;
            case "water", "river", "pond" -> Material.WATER_BUCKET;
            case "pitch", "sports_centre", "stadium" -> Material.GOLDEN_BOOTS;
            default -> Material.MAP;
        };
    }

    /** Top-level view: one icon per category. */
    public void openCategories(Player player) {
        WorldIndex index = plugin.indexFor(player.getWorld());
        if (index == null) {
            player.sendMessage(Component.text(
                    "This world has no Arnis index.", NamedTextColor.RED));
            return;
        }

        Inventory inventory = plugin.getServer().createInventory(null, SIZE, TITLE);
        List<String> categories = index.categories();
        List<Place> slots = new ArrayList<>();

        int slot = 0;
        for (String category : categories) {
            if (slot >= SIZE - 9) {
                break;
            }
            int count = index.byCategory(category, player.getLocation().getBlockX(),
                    player.getLocation().getBlockZ(), Integer.MAX_VALUE).size();
            ItemStack item = new ItemStack(iconFor(category));
            ItemMeta meta = item.getItemMeta();
            meta.displayName(Component.text(pretty(category), NamedTextColor.YELLOW)
                    .decoration(TextDecoration.ITALIC, false));
            meta.lore(List.of(
                    Component.text(count + " place" + (count == 1 ? "" : "s"), NamedTextColor.GRAY)
                            .decoration(TextDecoration.ITALIC, false),
                    Component.text("Click to browse", NamedTextColor.DARK_GRAY)
                            .decoration(TextDecoration.ITALIC, false)));
            item.setItemMeta(meta);
            inventory.setItem(slot, item);
            // Category views are keyed by slot order; a null entry marks a category tile.
            slots.add(null);
            slot++;
        }

        ItemStack help = new ItemStack(Material.COMPASS);
        ItemMeta helpMeta = help.getItemMeta();
        helpMeta.displayName(Component.text("Search", NamedTextColor.AQUA)
                .decoration(TextDecoration.ITALIC, false));
        helpMeta.lore(List.of(
                Component.text("Type /find <name> to search by name,", NamedTextColor.GRAY)
                        .decoration(TextDecoration.ITALIC, false),
                Component.text("e.g. /find Yarkon", NamedTextColor.DARK_GRAY)
                        .decoration(TextDecoration.ITALIC, false)));
        help.setItemMeta(helpMeta);
        inventory.setItem(SIZE - 1, help);

        open.put(player.getUniqueId(), new View(null, List.of()));
        // Remember the category order so a click maps back to a name.
        categoryOrder.put(player.getUniqueId(), categories);
        player.openInventory(inventory);
    }

    private final Map<UUID, List<String>> categoryOrder = new WeakHashMap<>();

    /** Second level: the places inside one category, nearest first. */
    public void openCategory(Player player, String category) {
        WorldIndex index = plugin.indexFor(player.getWorld());
        if (index == null) {
            return;
        }
        List<Place> entries = index.byCategory(category,
                player.getLocation().getBlockX(), player.getLocation().getBlockZ(), SIZE - 9);

        Inventory inventory = plugin.getServer().createInventory(null, SIZE,
                Component.text(pretty(category), NamedTextColor.DARK_AQUA, TextDecoration.BOLD));
        for (int i = 0; i < entries.size(); i++) {
            Place place = entries.get(i);
            int distance = (int) Math.hypot(
                    place.x - player.getLocation().getX(), place.z - player.getLocation().getZ());
            ItemStack item = new ItemStack(iconFor(place.kind));
            ItemMeta meta = item.getItemMeta();
            meta.displayName(Component.text(place.name, NamedTextColor.WHITE)
                    .decoration(TextDecoration.ITALIC, false));
            List<Component> lore = new ArrayList<>();
            lore.add(Component.text(distance + " m away", NamedTextColor.GRAY)
                    .decoration(TextDecoration.ITALIC, false));
            lore.add(Component.text("Left click: navigate", NamedTextColor.DARK_GRAY)
                    .decoration(TextDecoration.ITALIC, false));
            lore.add(Component.text("Right click: waypoint", NamedTextColor.DARK_GRAY)
                    .decoration(TextDecoration.ITALIC, false));
            if (player.hasPermission("arnis.teleport")) {
                lore.add(Component.text("Shift click: teleport", NamedTextColor.DARK_GRAY)
                        .decoration(TextDecoration.ITALIC, false));
            }
            meta.lore(lore);
            item.setItemMeta(meta);
            inventory.setItem(i, item);
        }

        ItemStack back = new ItemStack(Material.ARROW);
        ItemMeta backMeta = back.getItemMeta();
        backMeta.displayName(Component.text("Back", NamedTextColor.YELLOW)
                .decoration(TextDecoration.ITALIC, false));
        back.setItemMeta(backMeta);
        inventory.setItem(SIZE - 1, back);

        open.put(player.getUniqueId(), new View(category, entries));
        player.openInventory(inventory);
    }

    @EventHandler
    public void onClick(InventoryClickEvent event) {
        if (!(event.getWhoClicked() instanceof Player player)) {
            return;
        }
        View view = open.get(player.getUniqueId());
        if (view == null) {
            return;
        }
        Component title = event.getView().title();
        // Only intercept our own menus.
        if (!title.equals(TITLE) && view.category() == null) {
            return;
        }
        event.setCancelled(true);

        int slot = event.getRawSlot();
        if (slot < 0 || slot >= SIZE) {
            return;
        }

        if (view.category() == null) {
            List<String> categories = categoryOrder.get(player.getUniqueId());
            if (categories != null && slot < categories.size()) {
                openCategory(player, categories.get(slot));
            }
            return;
        }

        if (slot == SIZE - 1) {
            openCategories(player);
            return;
        }
        if (slot >= view.entries().size()) {
            return;
        }

        Place place = view.entries().get(slot);
        player.closeInventory();
        open.remove(player.getUniqueId());

        if (event.isShiftClick() && player.hasPermission("arnis.teleport")) {
            plugin.teleportTo(player, place);
        } else if (event.isRightClick()) {
            plugin.setWaypoint(player, place);
        } else {
            plugin.navigateTo(player, place, NavSession.Mode.WALK);
        }
    }

    /** "fast_food" reads better as "Fast food". */
    static String pretty(String kind) {
        String spaced = kind.replace('_', ' ').trim();
        if (spaced.isEmpty()) {
            return "Place";
        }
        return Character.toUpperCase(spaced.charAt(0)) + spaced.substring(1);
    }
}
