package dev.hostdeck.companion;

import net.fabricmc.api.ClientModInitializer;

import java.net.URI;
import java.net.http.HttpClient;
import java.net.http.HttpRequest;
import java.net.http.HttpResponse;
import java.time.Duration;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicReference;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Clean-room MIT companion client mod for HostDeck Launcher.
 * Polls the launcher localhost IPC endpoint (-Dhostdeck.ipcPort=29485)
 * to track built-in dedicated server status without game-version lock-in.
 */
public final class HostDeckCompanionMod implements ClientModInitializer {
    private static final AtomicReference<String> LATEST_JSON = new AtomicReference<>("");
    private static final AtomicReference<String> SUMMARY = new AtomicReference<>("disconnected");
    private static final Pattern SERVER_SUMMARY =
        Pattern.compile("\"name\":\"([^\"]+)\".*?\"port\":(\\d+).*?\"status\":\"([^\"]+)\".*?\"lanAddr\":\"([^\"]+)\"");

    private ScheduledExecutorService scheduler;

    @Override
    public void onInitializeClient() {
        String rawPort = System.getProperty("hostdeck.ipcPort", "29485");
        int port = 29485;
        try {
            port = Integer.parseInt(rawPort.trim());
        } catch (NumberFormatException ignored) {
        }

        final URI ipcUri = URI.create("http://127.0.0.1:" + port + "/");
        final HttpClient http = HttpClient.newBuilder()
            .connectTimeout(Duration.ofSeconds(2))
            .build();

        System.out.println("[HostDeck Companion] IPC monitor started on " + ipcUri);

        scheduler = Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "HostDeck-Companion-IPC");
            t.setDaemon(true);
            return t;
        });

        scheduler.scheduleAtFixedRate(() -> {
            try {
                HttpRequest req = HttpRequest.newBuilder(ipcUri)
                    .timeout(Duration.ofSeconds(2))
                    .GET()
                    .build();
                HttpResponse<String> resp = http.send(req, HttpResponse.BodyHandlers.ofString());
                if (resp.statusCode() == 200) {
                    String body = resp.body();
                    LATEST_JSON.set(body);
                    Matcher m = SERVER_SUMMARY.matcher(body);
                    StringBuilder sb = new StringBuilder();
                    while (m.find()) {
                        if (!sb.isEmpty()) sb.append(" | ");
                        sb.append(m.group(1))
                          .append(" [").append(m.group(3)).append("] ")
                          .append(m.group(4));
                    }
                    String next = sb.isEmpty() ? "no-servers" : sb.toString();
                    String prev = SUMMARY.getAndSet(next);
                    if (!next.equals(prev)) {
                        System.out.println("[HostDeck Companion] Servers: " + next);
                    }
                }
            } catch (Exception ignored) {
                SUMMARY.set("offline");
            }
        }, 1, 5, TimeUnit.SECONDS);
    }

    public static String getLatestJson() {
        return LATEST_JSON.get();
    }

    public static String getSummary() {
        return SUMMARY.get();
    }
}
