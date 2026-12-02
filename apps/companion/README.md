# Car Droid app (companion)

The phone's side of mirror mode: a car-sized second display of the phone, streamed to the key
over the side channel, driven by the car's touchscreen.

## Building

Needs JDK 21 and the Android SDK (platform 37.2, build tools 37.0.0, platform tools):

```sh
brew install openjdk@21
brew install --cask android-commandlinetools
export JAVA_HOME=<the JDK 21 folder>
# read and accept the SDK licences yourself
sdkmanager --sdk_root=<repo>/local/tools/android-sdk --licenses
sdkmanager --sdk_root=<repo>/local/tools/android-sdk platform-tools "platforms;android-37.2" "build-tools;37.0.0"
echo "sdk.dir=<repo>/local/tools/android-sdk" > local.properties
./gradlew :core:test :app:assembleDebug
adb install -r app/build/outputs/apk/debug/app-debug.apk
```

For test rounds at release speed, `./gradlew :app:assembleStaging` (not debuggable, debug key and
PC test hooks, installs over a debug build); for the Play Store, `contrib/release/build.sh android`
(upload key, no hooks).

## Modules

- `core/`: plain Kotlin on the JVM. Everything the app decides (side-channel codec and
  session, pairing link, display, encoder, touch and panel decisions, the car shell's layout,
  streaming sites, the setup guide), with JUnit tests. The side-channel tests read
  `src/test/resources/side-vectors.txt`, written by the agent's own encoder; `brand/BrandTokens.kt`
  is generated from `assets/brand` (`cargo run -p cardroid-brand --example kotlin`).
- `app/`: the Android app (Jetpack Compose, Material 3 on Car Droid's tokens): the phone's
  screens and setup guide, the car display service and car shell, and the helper the app starts
  through wireless debugging (`app_process` with the shell's rights) for the display, panel and
  input calls.

The launcher icon's layers are generated from the brand's active palette (`cargo run -p
cardroid-brand --example android-icon`); the fonts and their licences are copied from
`assets/brand/fonts/` at build time.
