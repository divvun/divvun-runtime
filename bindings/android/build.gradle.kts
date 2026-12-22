// The Android library of the Java binding: the binding's own sources
// (bindings/java/src/main/java), a `Json` on Android's JSON classes, and the
// runtime's native library and notices, which `./x build-android` makes and
// puts in target/android before it runs this.
plugins {
    id("com.android.library") version "9.2.0"
    `maven-publish`
}

group = "no.divvun"

// The crate's version, as the desktop package's is.
version = providers.fileContents(layout.projectDirectory.file("../../Cargo.toml")).asText
    .map { manifest ->
        val pkg = manifest.substringAfter("[package]").substringBefore("\n[")
        Regex("""(?m)^version\s*=\s*"([^"]+)"""").find(pkg)?.groupValues?.get(1)
            ?: error("Cargo.toml has no [package] version")
    }
    .get()

android {
    namespace = "no.divvun.runtime"
    compileSdk = 36

    defaultConfig {
        minSdk = 26
        consumerProguardFiles("consumer-rules.pro")
        testInstrumentationRunner = "androidx.test.runner.AndroidJUnitRunner"
        ndk {
            abiFilters += "arm64-v8a"
        }
    }

    sourceSets {
        getByName("main") {
            java.directories += "../java/src/main/java"
            jniLibs.directories += "../../target/android/jniLibs"
            resources.directories += "../../target/android/resources"
        }
        // The bundles the desktop package's tests load.
        getByName("androidTest").assets.directories += "../fixtures"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_11
        targetCompatibility = JavaVersion.VERSION_11
    }

    lint {
        // The shared sources also compile for the desktop, against a JDK
        // that has more than Android's minSdk does.
        checkOnly += "NewApi"
        abortOnError = true
    }

    publishing {
        singleVariant("release") {
            withSourcesJar()
        }
    }
}

dependencies {
    implementation("net.java.dev.jna:jna:5.19.1@aar")

    // The library is Java. Only its tests are Kotlin.
    androidTestImplementation(kotlin("stdlib"))
    androidTestImplementation("androidx.test:runner:1.7.0")
    androidTestImplementation("androidx.test.ext:junit:1.3.0")
    androidTestImplementation("junit:junit:4.13.2")
}

publishing {
    publications {
        register<MavenPublication>("release") {
            artifactId = "divvun-runtime-android"
            // AGP creates the component only once the project is evaluated.
            afterEvaluate {
                from(components["release"])
            }
            pom {
                name = "Divvun Runtime for Android"
                description = "Divvun Runtime, which runs language processing pipelines: spell checking, grammar checking and more. Java and Kotlin, with the native library for arm64-v8a."
                url = "https://github.com/divvun/divvun-runtime"
                licenses {
                    license {
                        name = "MIT"
                        url = "https://opensource.org/license/mit"
                    }
                    license {
                        name = "Apache-2.0"
                        url = "https://www.apache.org/licenses/LICENSE-2.0"
                    }
                }
                scm {
                    url = "https://github.com/divvun/divvun-runtime"
                    connection = "scm:git:https://github.com/divvun/divvun-runtime.git"
                }
            }
        }
    }
}
