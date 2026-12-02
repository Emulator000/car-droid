# R8 for Car Droid's release and staging builds: shrinking only. -dontobfuscate keeps every name,
# so stack traces in bug reports stay readable and nothing looked up by name is renamed.
-dontobfuscate

# The helper runs as `app_process / app.cardroid.helper.HelperMain` (core's HelperStart builds that
# command line): nothing in the app calls its main.
-keep class app.cardroid.helper.HelperMain { public static void main(java.lang.String[]); }

# libadb-android (the wireless debugging client) ships no rules and reaches parts of itself and of
# Conscrypt (which ships its own) by name.
-keep class io.github.muntashirakon.adb.** { *; }
# Its pairing (SPAKE2) is native code in libspake2.so, which reaches its Java class by name.
-keep class io.github.muntashirakon.crypto.** { *; }

# Optional classes these libraries look for and Android does not have.
-dontwarn org.bouncycastle.**
-dontwarn io.github.muntashirakon.**
-dontwarn org.conscrypt.**
-dontwarn javax.naming.**
