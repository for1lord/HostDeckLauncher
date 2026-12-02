package dev.hostdeck.companion;

import java.io.IOException;
import java.io.InputStream;
import java.io.InputStreamReader;
import java.io.Reader;
import java.net.HttpURLConnection;
import java.net.Proxy;
import java.net.URL;
import java.nio.charset.StandardCharsets;
import java.util.concurrent.Executors;
import java.util.concurrent.ScheduledExecutorService;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicReference;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

/**
 * Loader- and Minecraft-version-independent IPC monitor.
 *
 * <p>The class intentionally uses only Java 8 APIs. The launcher can therefore start it with
 * {@code -javaagent} on Vanilla, Fabric, Quilt, Forge and NeoForge, while the same JAR still works
 * as a regular Fabric/Quilt mod.</p>
 */
public final class HostDeckCompanionCore {
    private static final AtomicReference<String> LATEST_JSON = new AtomicReference<>("");
    private static final AtomicReference<String> SUMMARY = new AtomicReference<>("disconnected");
    private static final AtomicBoolean STARTED = new AtomicBoolean(false);
    private static final String STARTED_PROPERTY = "hostdeck.companion.started";
    private static final Pattern SERVER_SUMMARY = Pattern.compile(
        "\"name\":\"([^\"]+)\".*?\"port\":(\\d+).*?\"status\":\"([^\"]+)\".*?\"lanAddr\":\"([^\"]+)\""
    );

    private static ScheduledExecutorService scheduler;

    private HostDeckCompanionCore() {
    }

    /** Starts the monitor once, no matter whether the agent or a loader entrypoint got here first. */
    public static void start(String source) {
        // The agent and a loader may load this class in different classloaders. System properties
        // are JVM-wide, so they provide a second guard against starting two polling threads.
        try {
            synchronized (System.getProperties()) {
                if (STARTED.get() || "true".equals(System.getProperty(STARTED_PROPERTY))) {
                    return;
                }
                System.setProperty(STARTED_PROPERTY, "true");
                STARTED.set(true);
            }
        } catch (SecurityException ignored) {
            // A restrictive security manager must not prevent the monitor from starting.
            if (!STARTED.compareAndSet(false, true)) {
                return;
            }
        }

        int port = 29485;
        String rawPort = System.getProperty("hostdeck.ipcPort", "29485");
        try {
            port = Integer.parseInt(rawPort.trim());
        } catch (NumberFormatException ignored) {
        }

        final int ipcPort = port;
        System.out.println("[HostDeck Companion] IPC monitor started by " + source
            + " on http://127.0.0.1:" + ipcPort + "/");

        scheduler = Executors.newSingleThreadScheduledExecutor(r -> {
            Thread t = new Thread(r, "HostDeck-Companion-IPC");
            t.setDaemon(true);
            return t;
        });

        scheduler.scheduleAtFixedRate(() -> poll(ipcPort), 1, 5, TimeUnit.SECONDS);
    }

    private static void poll(int port) {
        HttpURLConnection conn = null;
        try {
            URL url = new URL("http://127.0.0.1:" + port + "/");
            // Never route the loopback IPC request through a system HTTP proxy.
            conn = (HttpURLConnection) url.openConnection(Proxy.NO_PROXY);
            conn.setRequestMethod("GET");
            conn.setConnectTimeout(2000);
            conn.setReadTimeout(2000);
            conn.setUseCaches(false);
            conn.setInstanceFollowRedirects(false);
            conn.setRequestProperty("Accept", "application/json");
            conn.setRequestProperty("Connection", "close");

            if (conn.getResponseCode() == HttpURLConnection.HTTP_OK) {
                String body = readUtf8(conn.getInputStream());
                LATEST_JSON.set(body);
                Matcher m = SERVER_SUMMARY.matcher(body);
                StringBuilder sb = new StringBuilder();
                while (m.find()) {
                    if (sb.length() > 0) sb.append(" | ");
                    sb.append(m.group(1))
                      .append(" [").append(m.group(3)).append("] ")
                      .append(m.group(4));
                }
                String next = sb.length() == 0 ? "no-servers" : sb.toString();
                String prev = SUMMARY.getAndSet(next);
                if (!next.equals(prev)) {
                    System.out.println("[HostDeck Companion] Servers: " + next);
                }
            } else {
                SUMMARY.set("offline");
            }
        } catch (Exception ignored) {
            SUMMARY.set("offline");
        } finally {
            if (conn != null) {
                conn.disconnect();
            }
        }
    }

    private static String readUtf8(InputStream in) throws IOException {
        StringBuilder out = new StringBuilder();
        try (Reader reader = new InputStreamReader(in, StandardCharsets.UTF_8)) {
            char[] buf = new char[2048];
            int n;
            while ((n = reader.read(buf)) != -1) {
                out.append(buf, 0, n);
            }
        }
        return out.toString();
    }

    public static String getLatestJson() {
        return LATEST_JSON.get();
    }

    public static String getSummary() {
        return SUMMARY.get();
    }
}
