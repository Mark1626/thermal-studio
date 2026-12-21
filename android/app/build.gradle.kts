import java.io.File

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

// The app's version is the Rust workspace's (`[workspace.package] version` in Cargo.toml), so one
// release tag names the same version on every platform. versionCode: 1.2.3 → 10203.
val appVersion: String = providers.fileContents(rootProject.layout.projectDirectory.file("../Cargo.toml"))
    .asText.get().lineSequence()
    .firstNotNullOf { Regex("""^version\s*=\s*"(\d+)\.(\d+)\.(\d+)"""").find(it)?.groupValues }
    .let { (_, major, minor, patch) -> "$major.$minor.$patch" }
val appVersionCode: Int = appVersion.split(".").map(String::toInt).let { (major, minor, patch) ->
    require(minor < 100 && patch < 100) { "versionCode needs minor and patch below 100: $appVersion" }
    major * 10_000 + minor * 100 + patch
}

android {
    namespace = "org.ossthermal.studio"
    // Current AndroidX (Compose 1.12, core 1.19) must be compiled against API 37.
    // This doesn't affect the devices we run on (minSdk) or runtime behaviour (targetSdk).
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }
    ndkVersion = "30.0.16248370"

    defaultConfig {
        applicationId = "org.ossthermal.studio"
        minSdk = 33
        targetSdk = 36
        versionCode = appVersionCode
        versionName = appVersion
        ndk { abiFilters += "arm64-v8a" }
    }

    // Release signing comes from the environment, so the keystore and its password never enter the
    // repo: ANDROID_KEYSTORE_PATH, ANDROID_KEYSTORE_PASSWORD and ANDROID_KEY_ALIAS. Without them
    // assembleRelease still works but produces an unsigned app-release-unsigned.apk, which phones won't
    // install. Run it with `--no-daemon -Pkotlin.compiler.execution.strategy=in-process` so no Gradle or
    // Kotlin daemon is left running with the password in its environment.
    val keystore = providers.environmentVariable("ANDROID_KEYSTORE_PATH").orNull
    signingConfigs {
        if (keystore != null) create("release") {
            storeFile = file(keystore)
            storePassword = providers.environmentVariable("ANDROID_KEYSTORE_PASSWORD").get()
            keyAlias = providers.environmentVariable("ANDROID_KEY_ALIAS").get()
            keyPassword = storePassword // PKCS12 keystores use one password for the store and its key
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = false
            signingConfig = signingConfigs.findByName("release")
        }
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    buildFeatures { compose = true }
}

dependencies {
    implementation(libs.androidx.core.ktx)
    implementation(libs.androidx.activity.compose)
    implementation(libs.androidx.lifecycle.viewmodel.compose)
    implementation(libs.androidx.lifecycle.runtime.compose)
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.ui.tooling.preview)
    implementation(libs.compose.material3)
    implementation(libs.kotlinx.coroutines.android)
    // UniFFI's generated Kotlin talks to the Rust library through JNA.
    implementation(libs.jna) { artifact { type = "aar" } }
}

// --- Rust: build libthermal_ffi.so with cargo-ndk and generate Kotlin bindings -------

val repoRoot: File = rootDir.parentFile
val cargo: String = File(System.getProperty("user.home"), ".cargo/bin/cargo")
    .takeIf { it.exists() }?.absolutePath ?: "cargo"
val jniLibsDir = layout.projectDirectory.dir("src/main/jniLibs")
val bindingsDir = layout.projectDirectory.dir("src/main/java")
val ndkDir = androidComponents.sdkComponents.ndkDirectory
// Where cargo-ndk builds the library (it then copies it into jniLibs). uniffi-bindgen reads it from here.
val rustLib: File = repoRoot.resolve("target/aarch64-linux-android/release/libthermal_ffi.so")

val cargoBuildRust = tasks.register<Exec>("cargoBuildRust") {
    group = "rust"
    description = "Builds thermal-ffi for arm64-v8a with cargo-ndk (release)."
    workingDir = repoRoot
    inputs.files(fileTree(repoRoot.resolve("crates")) { include("**/*.rs", "**/Cargo.toml", "**/*.ttf") })
    inputs.file(repoRoot.resolve("Cargo.lock"))
    outputs.dir(jniLibsDir)
    // Also an output so a `cargo clean` (which leaves jniLibs behind) makes this task run again.
    outputs.file(rustLib)
    commandLine(
        cargo, "ndk", "-t", "arm64-v8a", "--platform", "33",
        "-o", jniLibsDir.asFile.absolutePath,
        "build", "--release", "-p", "thermal-ffi",
    )
    doFirst { environment("ANDROID_NDK_HOME", ndkDir.get().asFile.absolutePath) }
}

val generateUniffiBindings = tasks.register<Exec>("generateUniffiBindings") {
    group = "rust"
    description = "Generates Kotlin bindings (package uniffi.thermal_ffi) from the built library."
    dependsOn(cargoBuildRust)
    workingDir = repoRoot
    inputs.file(rustLib)
    outputs.dir(bindingsDir.dir("uniffi"))
    commandLine(
        cargo, "run", "--quiet", "-p", "thermal-ffi", "--features", "bindgen", "--bin", "uniffi-bindgen", "--",
        "generate", "--library", rustLib.absolutePath, "--language", "kotlin", "--no-format",
        "--out-dir", bindingsDir.asFile.absolutePath,
    )
}

tasks.named("preBuild") { dependsOn(generateUniffiBindings) }
