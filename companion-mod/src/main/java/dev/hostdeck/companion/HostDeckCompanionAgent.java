package dev.hostdeck.companion;

/**
 * JVM agent entrypoint used by HostDeck Launcher.
 *
 * <p>This makes the exact same companion JAR work on every Minecraft version and every loader,
 * including Vanilla, Forge and NeoForge, without loader-specific metadata or Minecraft classes.</p>
 */
public final class HostDeckCompanionAgent {
    private HostDeckCompanionAgent() {
    }

    public static void premain(String args) {
        startSafely("HostDeck Java agent");
    }

    public static void agentmain(String args) {
        startSafely("HostDeck Java agent (attach)");
    }

    private static void startSafely(String source) {
        try {
            HostDeckCompanionCore.start(source);
        } catch (Throwable t) {
            // A monitoring failure must never abort Minecraft's JVM startup.
            System.out.println("[HostDeck Companion] Monitor disabled: " + t);
        }
    }
}
