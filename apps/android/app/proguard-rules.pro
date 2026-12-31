# JNA and the UniFFI bindings find classes, fields and methods by name.
-keep class com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-keep class com.zooslick.ffi.** { *; }
-keep class com.zooslick.core.** { *; }
# JNA can also be used with AWT, which Android does not have.
-dontwarn java.awt.**

# Rust calls these through JNI.
-keep class org.rustls.platformverifier.** { *; }
-keep class com.zooslick.app.ZooslickApp { native <methods>; }
