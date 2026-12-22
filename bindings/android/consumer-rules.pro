# JNA makes and reads these by reflection, and calls ErrorCallback and its own
# classes from native code.
-keep class com.sun.jna.** { *; }
-keep class no.divvun.runtime.internal.** { *; }
-keep interface no.divvun.runtime.DivvunRuntimeLibrary { *; }
-keep interface no.divvun.runtime.ErrorCallback { *; }
-keepattributes RuntimeVisibleAnnotations
# JNA's support for desktop windows, which nothing here reaches.
-dontwarn java.awt.**
