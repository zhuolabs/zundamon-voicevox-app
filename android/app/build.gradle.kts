plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.compose.compiler)
}

android {
    namespace = "com.zhuolabs.voiceclock"
    compileSdk = 36

    defaultConfig {
        applicationId = "com.zhuolabs.voiceclock"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.9.0"
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk.abiFilters += listOf("arm64-v8a", "x86_64")
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures.compose = true
    sourceSets.named("main") {
        kotlin.directories += "build/generated/uniffi/kotlin"
        jniLibs.directories += "build/generated/uniffi/jniLibs"
    }
    packaging.resources.excludes += "/META-INF/{AL2.0,LGPL2.1}"
}

val buildRust by tasks.registering(Exec::class) {
    workingDir(rootProject.projectDir)
    commandLine("bash", "build-rust.sh", layout.buildDirectory.dir("generated/uniffi").get().asFile)
    inputs.files(fileTree(rootProject.file("../crates")) {
        include("*/Cargo.toml", "*/Cargo.lock", "*/src/**", "*/uniffi.toml")
    })
    inputs.file(rootProject.file("build-rust.sh"))
    outputs.dir(layout.buildDirectory.dir("generated/uniffi"))
}

tasks.named("preBuild") { dependsOn(buildRust) }

dependencies {
    implementation(platform(libs.androidx.compose.bom))
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.lifecycle.runtime.ktx)
    implementation(libs.androidx.compose.material3)
    implementation(libs.androidx.compose.ui)
    implementation("net.java.dev.jna:jna:5.17.0@aar")
    testImplementation(libs.junit)
    androidTestImplementation(platform(libs.androidx.compose.bom))
    androidTestImplementation("androidx.compose.ui:ui-test-junit4")
    androidTestImplementation("androidx.test:runner:1.6.2")
    androidTestImplementation(libs.junit)
    androidTestImplementation("androidx.test.ext:junit:1.2.1")
}
