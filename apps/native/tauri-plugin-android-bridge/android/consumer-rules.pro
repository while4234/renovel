# Keep the plugin entry point and Tauri callback methods reachable in release builds.
-keep class com.while4234.renovel.mobilebridge.RenovelMobileBridgePlugin { *; }
-keep class com.while4234.renovel.mobilebridge.ListeningService { *; }

-keep class com.while4234.renovel.mobilebridge.CreationService { *; }
