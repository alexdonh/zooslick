import org.jetbrains.kotlin.gradle.dsl.JvmTarget

plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}

// from the Firebase console; without it the app works, but gets no notifications
if (file("google-services.json").exists()) apply(plugin = "com.google.gms.google-services")

val copyDebugDevCa = tasks.register<Copy>("copyDebugDevCa") {
    val devCa = rootProject.file("../../dev/zulip/certs/ca.crt")
    onlyIf { devCa.exists() }
    from(devCa)
    into(layout.buildDirectory.dir("generated/debugAssets"))
    rename { "dev_ca.crt" }
}

android {
    namespace = "com.zooslick.app"
    compileSdk = 35
    ndkVersion = "28.2.13676358"

    defaultConfig {
        applicationId = "com.zooslick.app"
        minSdk = 28
        targetSdk = 35
        versionCode = 1
        versionName = "0.1.0"
        buildConfigField("boolean", "TRUSTS_DEV_SERVER", "false")
        buildConfigField("String", "RELAY_PUBLIC_KEY", "\"${property("relayPublicKey")}\"")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
    }

    buildTypes {
        debug {
            buildConfigField("boolean", "TRUSTS_DEV_SERVER", "true")
        }
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(
                getDefaultProguardFile("proguard-android-optimize.txt"),
                "proguard-rules.pro",
            )
        }
        // The release build, but signed for this Mac and allowed to talk to dev/zulip. Needs
        // ANDROID_PROFILE=release ANDROID_DEV_RELEASE=1 scripts/build-android.sh
        create("releaseCheck") {
            initWith(getByName("release"))
            signingConfig = signingConfigs.getByName("debug")
            buildConfigField("boolean", "TRUSTS_DEV_SERVER", "true")
        }
    }

    buildFeatures {
        compose = true
        buildConfig = true
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_21
        targetCompatibility = JavaVersion.VERSION_21
    }

    packaging {
        jniLibs {
            useLegacyPackaging = false
        }
        resources {
            excludes += "/META-INF/{AL2.0,LGPL2.1}"
        }
    }

    testOptions {
        animationsDisabled = true
    }

    sourceSets {
        getByName("androidTest").assets.srcDir("../../desktop/tests/fixtures")
        getByName("debug").assets.srcDir(layout.buildDirectory.dir("generated/debugAssets"))
        getByName("releaseCheck").assets.srcDir(layout.buildDirectory.dir("generated/debugAssets"))
    }
}

// only the source sets above take it into an app
tasks.named("preBuild") { dependsOn(copyDebugDevCa) }

kotlin {
    compilerOptions {
        jvmTarget.set(JvmTarget.JVM_21)
    }
}

dependencies {
    implementation("net.java.dev.jna:jna:5.18.1@aar")
    implementation("org.rustls:rustls-platform-verifier:0.2.0")
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
    // the last one where asking for a token, which the push relay needs, is not deprecated
    implementation("com.google.firebase:firebase-messaging:25.0.2")

    implementation("androidx.core:core-ktx:1.13.1")
    implementation("androidx.activity:activity-compose:1.9.2")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.3")
    implementation("androidx.lifecycle:lifecycle-process:2.8.3")
    implementation("androidx.browser:browser:1.8.0")
    implementation("androidx.window:window:1.3.0")
    // the last one for compileSdk 35
    implementation("androidx.media3:media3-exoplayer:1.9.2")
    implementation("androidx.media3:media3-ui:1.9.2")

    implementation("androidx.compose.ui:ui:1.7.3")
    implementation("androidx.compose.ui:ui-graphics:1.7.3")
    implementation("androidx.compose.ui:ui-tooling-preview:1.7.3")
    implementation("androidx.compose.foundation:foundation:1.7.3")
    implementation("androidx.compose.material3:material3:1.3.0")

    testImplementation("junit:junit:4.13.2")
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation("androidx.compose.ui:ui-test-junit4:1.7.3")
    androidTestImplementation("androidx.test.espresso:espresso-core:3.7.0")
    debugImplementation("androidx.compose.ui:ui-test-manifest:1.7.3")
}
