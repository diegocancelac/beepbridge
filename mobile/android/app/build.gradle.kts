// Test builds are signed with one fixed test key so an APK from CI updates the previous one
// without uninstalling. The key lives in GitHub secrets (never in the repo) and reaches the
// build through these variables; without them (forks, local builds) the debug key is used.
// The release key is separate and arrives in phase 4.
val testKeystore: String? = System.getenv("BB_ANDROID_KEYSTORE")?.takeIf { it.isNotBlank() }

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
            signingConfig = signingConfigs.getByName(if (testKeystore != null) "test" else "debug")
        }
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
