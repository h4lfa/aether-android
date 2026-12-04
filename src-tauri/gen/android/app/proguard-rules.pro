-keepattributes *Annotation*,Signature,InnerClasses,EnclosingMethod

-keep class app.aether.android.MainActivity { *; }
-keep class app.aether.android.AetherVpnPlugin { *; }
-keep class app.aether.android.AetherVpnPlugin$* { *; }
-keep class app.aether.android.StartVpnArgs { *; }
-keep class app.aether.android.OpenExternalUrlArgs { *; }
-keep class app.aether.android.AetherVpnService { *; }
-keep class app.aether.android.AetherVpnService$* { *; }
-keep class app.aether.android.AetherTileService { *; }
-keep class app.aether.android.AetherTileService$* { *; }
-keep class app.aether.android.TProxyService { *; }
-keepclasseswithmembers class app.aether.android.TProxyService {
    native <methods>;
}
-keepclassmembers class app.aether.android.** {
    @app.tauri.annotation.Command <methods>;
    @app.tauri.annotation.ActivityCallback <methods>;
    @app.tauri.annotation.PermissionCallback <methods>;
}
-keep @app.tauri.annotation.InvokeArg class * { *; }
-keep @app.tauri.annotation.TauriPlugin class * { *; }
-keep class app.tauri.** { *; }
