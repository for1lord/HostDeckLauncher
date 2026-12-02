package dev.hostdeck.companion;

import net.fabricmc.api.ClientModInitializer;

/**
 * Fabric / Quilt entrypoint. All monitoring logic lives in {@link HostDeckCompanionCore}, which
 * only needs Java 8 and is also used by the launcher's {@code -javaagent} mode.
 */
public final class HostDeckCompanionMod implements ClientModInitializer {
    @Override
    public void onInitializeClient() {
        HostDeckCompanionCore.start("Fabric/Quilt client entrypoint");
    }

    public static String getLatestJson() {
        return HostDeckCompanionCore.getLatestJson();
    }

    public static String getSummary() {
        return HostDeckCompanionCore.getSummary();
    }
}
