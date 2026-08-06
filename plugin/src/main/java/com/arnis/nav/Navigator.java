package com.arnis.nav;

import net.kyori.adventure.text.Component;
import net.kyori.adventure.text.format.NamedTextColor;
import org.bukkit.Location;
import org.bukkit.Particle;
import org.bukkit.World;
import org.bukkit.entity.Player;
import org.bukkit.scheduler.BukkitRunnable;

import java.util.HashMap;
import java.util.Map;
import java.util.UUID;

/**
 * Drives every active route: paints the road ahead with particles and keeps a
 * turn instruction in each player's action bar.
 *
 * <p>This is the closest a server-side plugin can get to a HUD. Minecraft gives
 * the server no way to draw on the player's screen, so guidance is delivered
 * through the two channels it does control: particles in the world, and the
 * action bar above the hotbar.
 */
public final class Navigator extends BukkitRunnable {

    /** How often guidance refreshes, in ticks. Twice a second reads smoothly. */
    public static final long PERIOD_TICKS = 10L;

    /** Within this many blocks of the destination, the route is done. */
    private static final double ARRIVAL_RADIUS = 6.0;

    /** Blocks of route painted ahead of the player. */
    private static final double TRAIL_LENGTH = 48.0;

    private final Map<UUID, NavSession> sessions = new HashMap<>();
    private final ArnisNavigatorPlugin plugin;

    public Navigator(ArnisNavigatorPlugin plugin) {
        this.plugin = plugin;
    }

    public void start(Player player, NavSession session) {
        sessions.put(player.getUniqueId(), session);
    }

    public boolean stop(Player player) {
        return sessions.remove(player.getUniqueId()) != null;
    }

    public NavSession active(Player player) {
        return sessions.get(player.getUniqueId());
    }

    @Override
    public void run() {
        if (sessions.isEmpty()) {
            return;
        }
        sessions.entrySet().removeIf(entry -> {
            Player player = plugin.getServer().getPlayer(entry.getKey());
            if (player == null || !player.isOnline()) {
                return true;
            }
            return tick(player, entry.getValue());
        });
    }

    /** Returns true when the session is finished and should be dropped. */
    private boolean tick(Player player, NavSession session) {
        Location location = player.getLocation();
        session.advance(location);

        double straightLine = NavSession.horizontalDistance(
                location, session.destination.x, session.destination.z);
        if (straightLine <= ARRIVAL_RADIUS) {
            player.sendActionBar(Component.text("You have arrived at " + session.destination.name,
                    NamedTextColor.GREEN));
            player.sendMessage(Component.text("Arrived at " + session.destination.name,
                    NamedTextColor.GREEN));
            return true;
        }

        drawTrail(player, session);
        player.sendActionBar(instruction(location, session, straightLine));
        return false;
    }

    /** Paints the next stretch of route so the player can see where to go. */
    private void drawTrail(Player player, NavSession session) {
        World world = player.getWorld();
        Location from = player.getLocation();
        Particle particle = session.mode == NavSession.Mode.CAR
                ? Particle.FLAME
                : Particle.END_ROD;

        if (!session.hasRoute()) {
            // No street network: dot a line straight at the destination so the
            // player still has something to follow.
            double dx = session.destination.x - from.getX();
            double dz = session.destination.z - from.getZ();
            double length = Math.min(TRAIL_LENGTH, Math.hypot(dx, dz));
            double steps = Math.max(1, length / 2.0);
            for (int i = 1; i <= steps; i++) {
                double t = i / steps * length;
                double x = from.getX() + dx / Math.hypot(dx, dz) * t;
                double z = from.getZ() + dz / Math.hypot(dx, dz) * t;
                spawn(world, player, particle, x, z);
            }
            return;
        }

        double painted = 0;
        for (int i = session.progress; i + 1 < session.path.size() && painted < TRAIL_LENGTH; i++) {
            int[] a = session.path.get(i);
            int[] b = session.path.get(i + 1);
            double segment = Math.hypot(a[0] - (double) b[0], a[1] - (double) b[1]);
            int steps = (int) Math.max(1, segment / 2.0);
            for (int s = 0; s <= steps; s++) {
                double t = (double) s / steps;
                double x = a[0] + (b[0] - a[0]) * t;
                double z = a[1] + (b[1] - a[1]) * t;
                spawn(world, player, particle, x + 0.5, z + 0.5);
            }
            painted += segment;
        }
    }

    /**
     * Places one marker at ground level under the given column.
     *
     * <p>The particle is sent only to the navigating player, so a busy server
     * doesn't fill up with everyone else's routes.
     */
    private void spawn(World world, Player player, Particle particle, double x, double z) {
        int y = world.getHighestBlockYAt((int) Math.floor(x), (int) Math.floor(z));
        player.spawnParticle(particle, new Location(world, x, y + 1.2, z), 1, 0, 0, 0, 0);
    }

    /** Action-bar line: turn arrow, instruction, distance and destination. */
    private Component instruction(Location location, NavSession session, double straightLine) {
        int[] target = session.steerTarget(location);
        double relative = Bearing.relative(
                location.getX(), location.getZ(), location.getYaw(), target[0], target[1]);
        double remaining = session.remainingDistance(location);

        return Component.text(Bearing.arrow(relative) + " ", NamedTextColor.YELLOW)
                .append(Component.text(Bearing.instruction(relative), NamedTextColor.WHITE))
                .append(Component.text("  " + Bearing.distance(remaining), NamedTextColor.AQUA))
                .append(Component.text("  \u2192 " + session.destination.name, NamedTextColor.GRAY));
    }
}
