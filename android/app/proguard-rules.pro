# JNA yerel kodla yansıma (reflection) üzerinden konuşur; sınıf ve alan adları korunmalı.
-keep class com.sun.jna.** { *; }
-keep class * extends com.sun.jna.** { *; }
-keep class * implements com.sun.jna.** { *; }
-dontwarn java.awt.**

# UniFFI ile üretilen bağlar (vynz-ffi): JNA bu sınıfların alanlarını ve yöntemlerini adla arar.
-keep class space.vynz.ffi.** { *; }
