// SPDX-License-Identifier: GPL-3.0-or-later
import java.util.Properties

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The brand's fonts (assets/brand/fonts, SIL OFL 1.1) as font resources and their licences as
// assets, copied at build time so the repository keeps one copy of each.
abstract class BrandFiles : DefaultTask() {
    @get:InputFiles abstract val files: ConfigurableFileCollection
    @get:Input abstract val subdir: Property<String>
    @get:Input abstract val asResources: Property<Boolean>
    @get:OutputDirectory abstract val outputDir: DirectoryProperty

    @TaskAction
    fun copy() {
        val dir = outputDir.get().asFile.resolve(subdir.get())
        dir.deleteRecursively()
        dir.mkdirs()
        for (f in files.files) {
            // Resource names: lower case, underscores.
            val name = if (asResources.get()) f.name.lowercase().replace('-', '_') else f.name
            f.copyTo(dir.resolve(name), overwrite = true)
        }
    }
}

val brandDir = rootProject.file("../../assets/brand/fonts")
val brandFonts = tasks.register<BrandFiles>("brandFonts") {
    files.from(fileTree(brandDir) { include("*.ttf") })
    subdir.set("font")
    asResources.set(true)
}
val brandLicences = tasks.register<BrandFiles>("brandLicences") {
    files.from(fileTree(brandDir) { include("OFL-*.txt") })
    subdir.set("licences")
    asResources.set(false)
}

// The changelog the app shows (What's new, the debug menu's Changelog): the repository's own.
val changelog = tasks.register<BrandFiles>("changelog") {
    files.from(rootProject.file("../../CHANGELOG.md"))
    subdir.set("")
    asResources.set(false)
}

// The version from git: the name from `git describe`, the code from the commit count, which grows
// with every commit as the Play Store requires of every upload.
fun git(vararg args: String): String? = runCatching {
    providers.exec { commandLine("git", *args) }.standardOutput.asText.get().trim()
}.getOrNull()?.takeIf { it.isNotEmpty() }
val commits = git("rev-list", "--count", "HEAD")?.toIntOrNull() ?: 1
val described = git("describe", "--tags", "--always", "--dirty") ?: "dev"

// The upload key (Play App Signing keeps the app's own signing key): keystore.properties in
// local/signing/ (ignored by git, made once by contrib/release/new-upload-key.sh) or where
// CARDROID_SIGNING points. Without it, release builds come out unsigned.
val signing: Pair<Properties, File>? = (System.getenv("CARDROID_SIGNING")?.let(::File)
    ?: rootProject.file("../../local/signing/keystore.properties"))
    .takeIf { it.isFile }
    ?.let { f -> Properties().apply { f.inputStream().use(::load) } to f.parentFile }

android {
    namespace = "app.cardroid"
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "app.cardroid"
        // The helper's start through wireless debugging needs Android 11.
        minSdk = 30
        targetSdk = 37
        // Kept above the codes of earlier test builds (commits + 1000): the version code only has
        // to keep rising.
        // -Pcardroid.versionCode / -Pcardroid.versionName: a test build that claims another version (self-update).
        versionCode = (findProperty("cardroid.versionCode") as String?)?.toInt() ?: (commits + 2000)
        // From the tag: "0.1.1" at the tag v0.1.1, "0.1.1-4-gabc1234" four commits later.
        versionName = (findProperty("cardroid.versionName") as String?) ?: described.removePrefix("v")
    }

    signingConfigs {
        signing?.let { (props, dir) ->
            create("upload") {
                storeFile = File(dir, props.getProperty("storeFile"))
                storePassword = props.getProperty("storePassword")
                keyAlias = props.getProperty("keyAlias")
                keyPassword = props.getProperty("keyPassword")
            }
        }
    }

    buildTypes {
        release {
            // R8 shrinks the code the app never uses (most of Compose's, Guava's and BouncyCastle's),
            // without renaming anything: the helper runs by class name (proguard-rules.pro).
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("upload")
        }
        // Test rounds at release speed: not debuggable, with the PC test hooks of debug builds and
        // the debug key, so it installs over a debug build and keeps its setup. Never published.
        create("staging") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            matchingFallbacks += listOf("release")
        }
    }

    sourceSets.getByName("staging") {
        // Kotlin sources: the built-in Kotlin compiles `kotlin` directories, not `java` ones (the
        // manifest named the receiver while the APK lacked it, and a test broadcast crashed the app).
        java.srcDir("src/debug/java")
        kotlin.srcDir("src/debug/java")
        manifest.srcFile("src/debug/AndroidManifest.xml")
    }

    androidResources {
        // Android's per-app language setting lists the app's languages (from the values-* folders;
        // res/resources.properties names English as the default one).
        generateLocaleConfig = true
        // Only these languages, the libraries' own words included: a screen is never half in a
        // language the app does not speak.
        localeFilters += listOf("en", "ar", "de", "es", "fr", "it", "ja", "pt-rBR", "zh-rCN")
    }

    buildFeatures {
        compose = true
        aidl = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
}

// The Play Store bundle (`-PplayStore`) leaves out Car Droid's navigation car app: Google's review
// would not take a general launcher as a navigation app. The APK from the GitHub releases keeps it.
abstract class WithoutAndroidAutoApp : DefaultTask() {
    @get:InputFile abstract val merged: RegularFileProperty
    @get:OutputFile abstract val updated: RegularFileProperty

    @TaskAction
    fun strip() {
        val text = merged.get().asFile.readText()
            .replace(Regex("\\s*<service[^>]*CarDroidCarAppService[^>]*>.*?</service>", RegexOption.DOT_MATCHES_ALL), "")
            .replace(Regex("\\s*<uses-permission[^>]*(NAVIGATION_TEMPLATES|ACCESS_SURFACE|CAR_SPEED|REQUEST_INSTALL_PACKAGES)[^>]*/>"), "")
            .replace(Regex("\\s*<provider[^>]*OwnApkProvider[^>]*/>"), "")
        updated.get().asFile.writeText(text)
    }
}

androidComponents {
    onVariants { variant ->
        variant.sources.res?.addGeneratedSourceDirectory(brandFonts, BrandFiles::outputDir)
        variant.sources.assets?.addGeneratedSourceDirectory(brandLicences, BrandFiles::outputDir)
        variant.sources.assets?.addGeneratedSourceDirectory(changelog, BrandFiles::outputDir)
        if (variant.buildType == "release" && project.hasProperty("playStore")) {
            val strip = project.tasks.register<WithoutAndroidAutoApp>("strip${variant.name.replaceFirstChar { it.uppercase() }}AndroidAutoApp")
            variant.artifacts.use(strip)
                .wiredWithFiles(WithoutAndroidAutoApp::merged, WithoutAndroidAutoApp::updated)
                .toTransform(com.android.build.api.artifact.SingleArtifact.MERGED_MANIFEST)
        }
    }
}

dependencies {
    implementation(project(":core"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.material3)
    implementation(libs.compose.ui)
    implementation(libs.activity.compose)
    implementation(libs.core.ktx)
    implementation(libs.zxing.embedded)
    implementation(libs.lifecycle.service)
    implementation(libs.libadb)
    implementation(libs.car.app)
    // The car's speed through Android Auto (CarHardwareManager), for Car Droid inside Android Auto.
    implementation(libs.car.app.projected)
    implementation(libs.webkit)
    implementation(libs.browser)
    implementation(libs.bouncycastle.pkix)
    implementation(libs.conscrypt)
}
