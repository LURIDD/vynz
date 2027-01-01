import javax.inject.Inject

plugins {
    alias(libs.plugins.android.application)
    alias(libs.plugins.kotlin.compose)
}

/** vynz-ffi'yi (Rust) derler: .so dosyaları ve UniFFI Kotlin bağları. */
abstract class BuildRust : DefaultTask() {
    @get:InputFiles abstract val sources: ConfigurableFileCollection
    @get:InputFile abstract val script: RegularFileProperty
    @get:Input abstract val profile: Property<String>
    @get:Input abstract val abis: ListProperty<String>
    @get:OutputDirectory abstract val jniOut: DirectoryProperty
    @get:OutputDirectory abstract val kotlinOut: DirectoryProperty
    @get:Inject abstract val exec: ExecOperations

    @TaskAction
    fun run() {
        jniOut.get().asFile.deleteRecursively()
        kotlinOut.get().asFile.deleteRecursively()
        exec.exec {
            commandLine(
                script.get().asFile.absolutePath,
                jniOut.get().asFile.absolutePath,
                kotlinOut.get().asFile.absolutePath,
                profile.get(),
                *abis.get().toTypedArray(),
            )
        }
    }
}

// Geliştirme kısayolu: -PvynzAbis=x86_64 yalnız o ABI'yi derler (ör. Waydroid). Verilmezse ikisi de.
val devAbis = project.findProperty("vynzAbis")?.toString()?.split(",")?.map { it.trim() }?.filter { it.isNotEmpty() }
    ?: listOf("arm64-v8a", "x86_64")
val repoRoot = rootProject.layout.projectDirectory.dir("..")
val buildRust = tasks.register<BuildRust>("buildRust") {
    sources.from(
        repoRoot.dir("core/src"),
        repoRoot.dir("android/ffi/src"),
        repoRoot.file("android/ffi/uniffi.toml"),
        repoRoot.file("core/Cargo.toml"),
        repoRoot.file("android/ffi/Cargo.toml"),
        repoRoot.file("Cargo.lock"),
    )
    script.set(rootProject.layout.projectDirectory.file("build-rust.sh"))
    profile.set("release")
    abis.set(devAbis)
    jniOut.set(layout.buildDirectory.dir("rust/jniLibs"))
    kotlinOut.set(layout.buildDirectory.dir("rust/kotlin"))
}

val updateCheck = project.findProperty("vynzUpdateCheck")?.toString()?.toBooleanStrictOrNull() ?: true

android {
    namespace = "space.vynz.app"
    // Compose BOM 2026.12 en az 37.1 istiyor; targetSdk ayrı kalır.
    compileSdk {
        version = release(37) { minorApiLevel = 2 }
    }

    defaultConfig {
        applicationId = "space.vynz.app"
        minSdk = 26
        targetSdk = 36
        versionCode = 6
        versionName = "0.4.2"
        ndk { abiFilters += devAbis }
        buildConfigField("boolean", "UPDATE_CHECK", updateCheck.toString())
    }

    // Yayın imzası: dört ortam değişkeni de tanımlıysa yayın anahtarı, değilse hata ayıklama
    // anahtarı (başkalarının ve CI'ın derlemesi bozulmasın). Değişkenler için:
    // . ~/.local/share/vynz-dev/android-imza-env.sh (parola keyring'den; depoya hiçbir şey girmez).
    val releaseKey = listOf("VYNZ_KEYSTORE", "VYNZ_KEY_ALIAS", "VYNZ_KEYSTORE_PASSWORD", "VYNZ_KEY_PASSWORD")
        .map { System.getenv(it) }
        .takeIf { v -> v.all { !it.isNullOrEmpty() } && file(v[0]!!).exists() }
    signingConfigs {
        if (releaseKey != null) {
            create("release") {
                storeFile = file(releaseKey[0]!!)
                keyAlias = releaseKey[1]
                storePassword = releaseKey[2]
                keyPassword = releaseKey[3]
            }
        }
    }

    buildTypes {
        release {
            isMinifyEnabled = true
            isShrinkResources = true
            proguardFiles(getDefaultProguardFile("proguard-android-optimize.txt"), "proguard-rules.pro")
            signingConfig = signingConfigs.getByName(if (releaseKey != null) "release" else "debug")
        }
    }
    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    buildFeatures {
        compose = true
        buildConfig = true
    }
}

androidComponents {
    onVariants { variant ->
        // Paket kurma izni yalnız kendini güncelleyen derlemede.
        if (updateCheck) variant.sources.manifests.addStaticManifestFile("src/update/AndroidManifest.xml")
        variant.sources.jniLibs?.addGeneratedSourceDirectory(buildRust, BuildRust::jniOut)
        variant.sources.kotlin?.addGeneratedSourceDirectory(buildRust, BuildRust::kotlinOut)
    }
}

dependencies {
    implementation(platform(libs.compose.bom))
    implementation(libs.compose.ui)
    implementation(libs.compose.material3)
    implementation(libs.compose.material.icons)
    implementation(libs.compose.ui.tooling.preview)
    debugImplementation(libs.compose.ui.tooling)
    implementation(libs.activity.compose)
    implementation(libs.lifecycle.viewmodel.compose)
    implementation(libs.lifecycle.runtime.compose)
    implementation(libs.core.ktx)
    implementation(libs.coroutines.android)
    implementation(libs.coroutines.guava)
    implementation(libs.media3.exoplayer)
    implementation(libs.media3.session)
    implementation(libs.coil.compose)
    implementation(libs.coil.network)
    implementation(libs.browser)
    implementation("${libs.jna.get()}@aar")
    testImplementation(libs.junit)
}
