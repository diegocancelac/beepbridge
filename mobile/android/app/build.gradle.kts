// Test builds are signed with one fixed test key so an APK from CI updates the previous one
// without uninstalling. The key lives in GitHub secrets (never in the repo) and reaches the
// build through these variables; without them (forks, local builds) the debug key is used.
// Releases use another key: the release workflow builds with BB_ANDROID_UNSIGNED=1 and signs the
// APKs with apksigner in a job of its own, the only one that sees the signing secrets.
val testKeystore: String? = System.getenv("BB_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }
val unsigned = System.getenv("BB_ANDROID_UNSIGNED") == "1"

plugins {
    id("com.android.application")
    // The Flutter Gradle Plugin must be applied after the Android and Kotlin Gradle plugins.
    id("dev.flutter.flutter-gradle-plugin")
}

android {
    namespace = "cc.diegocancela.beepbridge"
    compileSdk = flutter.compileSdkVersion
    ndkVersion = flutter.ndkVersion

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    defaultConfig {
        applicationId = "cc.diegocancela.beepbridge"
        minSdk = 24
        targetSdk = flutter.targetSdkVersion
        versionCode = flutter.versionCode
        versionName = flutter.versionName
    }

    signingConfigs {
        if (testKeystore != null) {
            create("test") {
                storeFile = file(testKeystore)
                storePassword = System.getenv("BB_ANDROID_KEYSTORE_PASSWORD")
                keyAlias = System.getenv("BB_ANDROID_KEY_ALIAS")
                keyPassword = System.getenv("BB_ANDROID_KEYSTORE_PASSWORD")
            }
        }
    }

    buildTypes {
        release {
            signingConfig =
                if (unsigned) {
                    null
                } else {
                    signingConfigs.getByName(if (testKeystore != null) "test" else "debug")
                }
        }
    }
}

// Releases are for ARM only (SPEC §15). Some plugins ship x86_64 libraries even when Flutter and
// bb_ffi are not built for it, and an x86_64 device would pick that folder and crash on start.
androidComponents {
    onVariants(selector().withBuildType("release")) { variant ->
        variant.packaging.jniLibs.excludes.add("lib/x86_64/**")
    }
}

kotlin {
    compilerOptions {
        jvmTarget = org.jetbrains.kotlin.gradle.dsl.JvmTarget.JVM_17
    }
}

flutter {
    source = "../.."
}
