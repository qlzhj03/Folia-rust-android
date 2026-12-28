// Compile the Rust bridge before generating and compiling its Kotlin bindings.
import java.util.Locale
import java.util.Properties
import org.gradle.api.provider.ValueSource
import org.gradle.api.provider.ValueSourceParameters
plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

val ndkRevision: String = libs.versions.ndk.get()
val javaVersion: Int = libs.versions.jdk.get().toInt()
val minimumSdk: Int = libs.versions.minSdk.get().toInt()
val localProperties: Properties = Properties().apply {
    val source = rootProject.file("local.properties")
    if (source.isFile) source.inputStream().use { load(it) }
}
val sdkPath: String = localProperties.getProperty("sdk.dir") ?: providers.environmentVariable("ANDROID_HOME").orNull
    ?: providers.environmentVariable("ANDROID_SDK_ROOT").orNull
    ?: error("Set sdk.dir in local.properties or ANDROID_HOME for this build")

abstract class RustlsVersion : ValueSource<String, RustlsVersion.Params> {
    interface Params : ValueSourceParameters {
        val lockFile: RegularFileProperty
    }

    companion object {
        const val CRATE_NAME = "rustls-platform-verifier-android"
    }

    override fun obtain(): String {
        val lines = parameters.lockFile.get().asFile.readLines()
        val nameIdx = lines.indexOfFirst { it.trim() == "name = \"$CRATE_NAME\"" }
        val version = if (nameIdx < 0) {
            null
        } else {
            lines.drop(nameIdx + 1).firstOrNull { it.trimStart().startsWith("version = ") }?.substringAfter('"')?.substringBefore('"')?.takeIf { it.isNotEmpty() }
        }
        return version ?: error("$CRATE_NAME not found in Cargo.lock")
    }
}

val rustlsPlatformVerifierVersion: Provider<String> = providers.of(RustlsVersion::class.java) {
    parameters.lockFile.set(rootProject.layout.projectDirectory.file("Cargo.lock"))
}

configurations.configureEach {
    resolutionStrategy.eachDependency {
        if ((requested.group == "rustls" || requested.group == "org.rustls") && requested.name == "rustls-platform-verifier") {
            useVersion(rustlsPlatformVerifierVersion.get())
            because("The Kotlin verifier must match rustls-platform-verifier-android in Cargo.lock")
        }
    }
}

val hostOs: String = System.getProperty("os.name").lowercase(Locale.ROOT)
val ndkHost = when {
    hostOs.startsWith("windows") -> "windows-x86_64"
    hostOs.startsWith("mac") -> "darwin-x86_64"
    hostOs.startsWith("linux") -> "linux-x86_64"
    else -> error("Unsupported NDK host: $hostOs")
}
val stripName = if (hostOs.startsWith("windows")) "llvm-strip.exe" else "llvm-strip"
val ndkDirectory: File = File(sdkPath, "ndk/$ndkRevision")
val ndkToolchain: File = File(ndkDirectory, "toolchains/llvm/prebuilt/$ndkHost")
val llvmStrip: File = File(ndkToolchain, "bin/$stripName")
// GUI-launched IDEs may not inherit the shell's Rust tool paths.
val configuredPath: String = localProperties.getProperty("rust.path")
    ?: providers.environmentVariable("PATH").getOrElse("")
val cargoHome: String = providers.environmentVariable("CARGO_HOME").orNull
    ?: File(System.getProperty("user.home"), ".cargo").absolutePath
val cargoBin: File = File(cargoHome, "bin")
val cargoName: String = if (hostOs.startsWith("windows")) "cargo.exe" else "cargo"
val cargoCandidates = configuredPath.split(File.pathSeparator).filter(String::isNotBlank)
    .map { File(it, cargoName) } + File(cargoBin, cargoName)
val cargoExecutable: String = localProperties.getProperty("rust.cargo")
    ?: cargoCandidates.firstOrNull { it.isFile }?.absolutePath
    ?: cargoName
val rustPath: String = (listOfNotNull(File(cargoExecutable).parent, cargoBin.absolutePath) + configuredPath)
    .distinct().joinToString(File.pathSeparator)
val ndkLibclang: File? = listOf("bin", "lib", "lib64").map { File(ndkToolchain, it) }.firstOrNull { directory ->
    listOf("libclang.dll", "libclang.so", "libclang.dylib").any { File(directory, it).isFile }
}
val libclangPath: String? = localProperties.getProperty("rust.libclang")
    ?: providers.environmentVariable("LIBCLANG_PATH").orNull
    ?: ndkLibclang?.absolutePath

// Optional compiler cache. Enabled automatically when sccache is on PATH or in ~/.cargo/bin,
// or explicitly via rust.sccache / rust.sccache.dir in local.properties.
val sccacheName: String = if (hostOs.startsWith("windows")) "sccache.exe" else "sccache"
val sccachePath: String? = localProperties.getProperty("rust.sccache")?.takeIf { it.isNotBlank() }
    ?: (configuredPath.split(File.pathSeparator).filter(String::isNotBlank).map { File(it, sccacheName) } + File(cargoBin, sccacheName))
        .firstOrNull { it.isFile }?.absolutePath
val rustCacheEnvironment: Map<String, String> = if (sccachePath == null) {
    emptyMap()
} else {
    mapOf(
        "RUSTC_WRAPPER" to sccachePath,
        "SCCACHE_DIR" to (localProperties.getProperty("rust.sccache.dir")?.takeIf { it.isNotBlank() }
            ?: File(System.getProperty("user.home"), ".cache/sccache").absolutePath),
    )
}
// Everything Cargo reads that affects the bridge output; Gradle can then skip cargo when unchanged.
val rustInputs: ConfigurableFileCollection = rootProject.files(
    rootProject.file("Cargo.toml"),
    rootProject.file("Cargo.lock"),
    rootProject.file("rust-toolchain.toml"),
    rootProject.fileTree("crates"),
)

val abiToRustTarget: Map<String, String> = mapOf(
    "arm64-v8a" to "aarch64-linux-android",
    "x86_64" to "x86_64-linux-android",
)
val targetAbi: String = (
    providers.gradleProperty("folia.abi").orNull
        ?: localProperties.getProperty("folia.abi")
        ?: "arm64-v8a"
    ).trim()
val rustTarget: String = abiToRustTarget[targetAbi]
    ?: error("Unsupported folia.abi '$targetAbi'; expected one of ${abiToRustTarget.keys.joinToString(", ")}")
// NDK 30 rejects unversioned clang targets in its headers, but bindgen derives one from the
// Rust triple. The hyphenated variable is bindgen's documented form and takes precedence over
// the underscore variant that cargo-ndk exports.
val bindgenClangArgs: String = listOf(
    "--target=$rustTarget$minimumSdk",
    "--sysroot=${File(ndkToolchain, "sysroot").absolutePath}",
    "-I${File(ndkToolchain, "sysroot/usr/include/$rustTarget").absolutePath}",
).joinToString(" ")
// Third-party AARs may still bundle 32-bit .so files; never package them alongside our 64-bit libs.
val excludedAbis = (abiToRustTarget.keys - targetAbi) + setOf("armeabi", "armeabi-v7a", "x86")
val releaseVersion: String = rootProject.file("folia-release").readText().trim().ifEmpty {
    error("folia-release must contain a version like 0.1.2 or 0.1.2-beta.5")
}
val configuredVersionName: String = providers.gradleProperty("folia.versionName").orNull
    ?.trim()?.takeIf { it.isNotEmpty() } ?: releaseVersion
val configuredVersionCode: Int = providers.gradleProperty("folia.versionCode").orNull
    ?.trim()?.toIntOrNull() ?: run {
    val match = Regex("^([0-9]+)\\.([0-9]+)\\.([0-9]+)(?:-[A-Za-z0-9.-]*?([0-9]+))?$").matchEntire(releaseVersion)
        ?: error("folia-release must be a semver version like 0.1.2 or 0.1.2-beta.5, got: $releaseVersion")
    val major = match.groupValues[1].toInt()
    val minor = match.groupValues[2].toInt()
    val patch = match.groupValues[3].toInt()
    val stage = match.groupValues[4].ifEmpty { "99" }.toInt().coerceIn(1, 98)
    major * 1_000_000 + minor * 10_000 + patch * 100 + stage
}

abstract class StageNative : DefaultTask() {
    @get:Input
    abstract val abiName: Property<String>

    @get:InputFile
    abstract val source: RegularFileProperty

    @get:InputFile
    abstract val stripExecutable: RegularFileProperty

    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty

    @TaskAction
    fun stage() {
        val abi = outputDirectory.get().asFile.resolve(abiName.get())
        abi.mkdirs()
        val library = abi.resolve("libfolia_bridge.so")
        source.get().asFile.copyTo(library, overwrite = true)
        // The cargo library stays unstripped so UniFFI can read its metadata. The packaged copy does not.
        val strip = ProcessBuilder(stripExecutable.get().asFile.absolutePath, "--strip-unneeded", library.absolutePath)
            .redirectErrorStream(true)
            .start()
        val output = strip.inputStream.bufferedReader().readText()
        val code = strip.waitFor()
        if (code != 0) {
            throw RuntimeException("llvm-strip exited $code: $output")
        }
    }
}

abstract class GenerateUniFfiBindings : Exec() {
    @get:OutputDirectory
    abstract val outputDirectory: DirectoryProperty
}

fun releaseProperty(name: String, alternate: String): String? {
    return providers.gradleProperty(name).orNull
        ?: providers.environmentVariable(name).orNull
        ?: localProperties.getProperty(name)
        ?: localProperties.getProperty(alternate)
}

val storePath: String? = releaseProperty("RELEASE_STORE_FILE", "storeFile")
val storePasswordValue = releaseProperty("RELEASE_STORE_PASSWORD", "storePassword")
val keyAliasName = releaseProperty("RELEASE_KEY_ALIAS", "keyAlias")
val keyPasswordValue = releaseProperty("RELEASE_KEY_PASSWORD", "keyPassword")
val releaseStore: File? = storePath?.takeIf { it.isNotBlank() }?.let { path ->
    val file = File(path)
    if (file.isAbsolute) file else rootProject.file(path)
}
val hasReleaseSigning = releaseStore?.isFile == true &&
    !storePasswordValue.isNullOrBlank() && !keyAliasName.isNullOrBlank() && !keyPasswordValue.isNullOrBlank()

android {
    namespace = "com.qlzhj03.folia"
    compileSdk = libs.versions.compileSdk.get().toInt()
    compileSdkMinor = libs.versions.compileSdkMinor.get().toInt()
    ndkVersion = ndkRevision
    buildToolsVersion = libs.versions.buildTools.get()
    defaultConfig {
        applicationId = "com.qlzhj03.folia"
        minSdk = minimumSdk
        targetSdk = libs.versions.targetSdk.get().toInt()
        versionCode = configuredVersionCode
        versionName = configuredVersionName
        ndk { abiFilters += targetAbi }
    }
    signingConfigs {
        if (hasReleaseSigning) {
            create("release") {
                storeFile = releaseStore
                storePassword = storePasswordValue
                keyAlias = keyAliasName
                keyPassword = keyPasswordValue
            }
        }
    }
    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.findByName("release")
        }
    }
    packaging {
        jniLibs {
            // Compress libfolia_bridge.so in the APK; Android extracts it on install.
            // Cuts the release download roughly in half at the cost of extracted install size.
            useLegacyPackaging = true
            excludes += excludedAbis.map { "lib/$it/**" }.toSet()
        }
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
    compileOptions {
        sourceCompatibility = JavaVersion.toVersion(javaVersion)
        targetCompatibility = JavaVersion.toVersion(javaVersion)
    }
}

val verifyReleaseSigning: TaskProvider<Task> = tasks.register("verifyReleaseSigning") {
    group = "verification"
    description = "Fails release builds early when no complete release keystore is configured."
    val ready = hasReleaseSigning
    doLast {
        if (!ready) {
            throw GradleException(
                "Release builds require a complete signing configuration; refusing to fall back to debug signing. " +
                    "Set RELEASE_STORE_FILE, RELEASE_STORE_PASSWORD, RELEASE_KEY_ALIAS and RELEASE_KEY_PASSWORD " +
                    "(or storeFile/storePassword/keyAlias/keyPassword) in local.properties, via -P properties or environment variables."
            )
        }
    }
}

tasks.matching { it.name == "preReleaseBuild" || it.name.startsWith("packageRelease") || it.name.startsWith("assembleRelease") }
    .configureEach { dependsOn(verifyReleaseSigning) }

androidComponents.onVariants { variant ->
    val release = variant.buildType == "release"
    val profile = if (release) "release" else "debug"
    val cap = variant.name.replaceFirstChar { if (it.isLowerCase()) it.titlecase() else it.toString() }
    val rustSo = rootProject.layout.projectDirectory.file("target/$rustTarget/$profile/libfolia_bridge.so")
    val buildRust = tasks.register<Exec>("buildRustBridge$cap") {
        if (release) dependsOn(verifyReleaseSigning)
        group = "build"
        description = "Build the $targetAbi Android Rust bridge ($profile)"
        workingDir(rootProject.projectDir)
        environment("PATH", rustPath)
        environment("ANDROID_HOME", sdkPath)
        environment("ANDROID_NDK_HOME", ndkDirectory.absolutePath)
        environment("BINDGEN_EXTRA_CLANG_ARGS_$rustTarget", bindgenClangArgs)
        libclangPath?.let { environment("LIBCLANG_PATH", it) }
        environment("CARGO_TARGET_DIR", rootProject.layout.projectDirectory.dir("target").asFile.absolutePath)
        rustCacheEnvironment.forEach { entry -> environment(entry.key, entry.value) }
        val command = mutableListOf(cargoExecutable, "ndk", "-t", targetAbi, "--platform", minimumSdk.toString(), "build", "--locked", "-p", "folia-bridge", "--lib")
        if (release) {
            command += "--release"
        }
        commandLine(command)
        inputs.files(rustInputs)
        inputs.property("abi", targetAbi)
        inputs.property("profile", profile)
        inputs.property("minSdk", minimumSdk)
        inputs.property("bindgenClangArgs", bindgenClangArgs)
        inputs.property("cargoExecutable", cargoExecutable)
        inputs.property("libclangPath", libclangPath ?: "")
        inputs.property("sccache", sccachePath ?: "")
        outputs.file(rustSo)
    }
    val stageRust = tasks.register<StageNative>("stageRustBridge$cap") {
        dependsOn(buildRust)
        abiName.set(targetAbi)
        source.set(rustSo)
        stripExecutable.set(llvmStrip)
        outputDirectory.set(layout.buildDirectory.dir("rustJni/${variant.name}/$targetAbi"))
    }
    val bindings = layout.buildDirectory.dir("generated/source/uniffi/${variant.name}/kotlin")
    val generateBindings = tasks.register<GenerateUniFfiBindings>("generateUniFfiBindings$cap") {
        group = "build"
        description = "Generate Kotlin bindings from the $profile Rust library"
        dependsOn(buildRust)
        workingDir(rootProject.projectDir)
        environment("PATH", rustPath)
        environment("CARGO_TARGET_DIR", rootProject.layout.projectDirectory.dir("target").asFile.absolutePath)
        rustCacheEnvironment.forEach { entry -> environment(entry.key, entry.value) }
        commandLine(
            cargoExecutable, "run", "--locked", "-p", "folia-bindgen", "--",
            "generate", "--library", rustSo.asFile.absolutePath, "--language", "kotlin", "--out-dir", bindings.get().asFile.absolutePath, "--no-format",
        )
        inputs.file(rustSo)
        inputs.file(rootProject.file("crates/folia-bridge/uniffi.toml"))
        inputs.file(rootProject.file("Cargo.lock"))
        inputs.file(rootProject.file("Cargo.toml"))
        inputs.file(rootProject.file("crates/folia-bindgen/src/main.rs"))
        outputDirectory.set(bindings)
        doFirst {
            // uniFFI's generator does not remove bindings for a previous package name.
            bindings.get().asFile.deleteRecursively()
        }
    }
    variant.sources.jniLibs?.addGeneratedSourceDirectory(stageRust) { it.outputDirectory }
    variant.sources.kotlin?.addGeneratedSourceDirectory(generateBindings) { it.outputDirectory }
}

kotlin { jvmToolchain(javaVersion) }

dependencies {
    // SalamPlayer's existing DP vendor-compatibility helper, staged locally (no repository fetch).
    implementation(files("libs/hiddenapibypass-6.1.aar"))
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.activity.compose)
    implementation(libs.coroutines.android)
    implementation(libs.media3.session)
    implementation(libs.jna) { artifact { type = "aar" } }
    implementation(libs.rustls.platform.verifier)
}
