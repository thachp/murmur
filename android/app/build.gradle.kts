plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.android")
    id("org.jetbrains.kotlin.plugin.compose")
}
android {
    namespace = "io.github.thachp.murmur"
    compileSdk = 35
    defaultConfig {
        applicationId = "io.github.thachp.murmur"
        minSdk = 26
        targetSdk = 35
        versionCode = 1
        versionName = "0.1"
        // Real phones only, unless asked for the pretend ones: -Pabis=x86_64
        ndk { abiFilters += (project.findProperty("abis") as String? ?: "arm64-v8a,armeabi-v7a").split(",") }
    }
    // Already packed as tightly as it gets.
    androidResources { noCompress += "pack" }
    buildFeatures { compose = true; buildConfig = true }
    compileOptions { sourceCompatibility = JavaVersion.VERSION_17; targetCompatibility = JavaVersion.VERSION_17 }
    kotlinOptions { jvmTarget = "17" }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "keep.pro")
            // For trying it out. A real release needs a key of its own.
            signingConfig = signingConfigs.getByName("debug")
        }
    }
    // The map's look and lettering, and the voice files, shared with the iPhone app.
    sourceSets["main"].assets.srcDirs("../../ios/Murmur/Map", "../../ios/Murmur/Voice", "../../ios/Murmur/Licenses")
    // Packed, as the file gets passed from phone to phone.
    packaging { jniLibs { useLegacyPackaging = true } }
    // Google's encrypted list of libraries; nothing we want to add to a file people pass around.
    dependenciesInfo { includeInApk = false; includeInBundle = false }
}
dependencies {
    implementation(platform("androidx.compose:compose-bom:2024.12.01"))
    implementation("androidx.compose.material3:material3")
    implementation("androidx.compose.material:material-icons-extended")
    implementation("androidx.activity:activity-compose:1.9.3")
    implementation("androidx.lifecycle:lifecycle-runtime-compose:2.8.7")
    implementation("androidx.camera:camera-camera2:1.4.1")
    implementation("androidx.camera:camera-lifecycle:1.4.1")
    implementation("androidx.camera:camera-view:1.4.1")
    implementation("androidx.camera:camera-video:1.4.1")
    // Makes videos small.
    implementation("androidx.media3:media3-transformer:1.6.1")
    implementation("androidx.media3:media3-effect:1.6.1")
    implementation("org.maplibre.gl:android-sdk:11.13.0")
    implementation("com.google.zxing:core:3.5.3")
    implementation("net.java.dev.jna:jna:5.15.0@aar")
}
