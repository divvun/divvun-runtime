plugins {
    `java-library`
    `maven-publish`
    alias(libs.plugins.dokka)
}

group = "no.divvun"

// The crate's version, so a release of the binding names the library it
// loads.
version = providers.fileContents(layout.projectDirectory.file("../../Cargo.toml")).asText
    .map { manifest ->
        val pkg = manifest.substringAfter("[package]").substringBefore("\n[")
        Regex("""(?m)^version\s*=\s*"([^"]+)"""").find(pkg)?.groupValues?.get(1)
            ?: error("Cargo.toml has no [package] version")
    }
    .get()

dependencies {
    implementation(libs.jna)
    implementation(libs.jackson.databind)

    testImplementation(platform(libs.junit.bom))
    testImplementation(libs.junit.jupiter)
    testRuntimeOnly(libs.junit.platform.launcher)
}

java {
    withSourcesJar()
    withJavadocJar()
}

sourceSets {
    main {
        // What only this package has: the Android package, bindings/android,
        // is built from src/main/java and a `Json` of its own.
        java.srcDir("src/jackson/java")
    }
    test {
        // The bundles the Swift binding's tests load too.
        resources.srcDir("../fixtures")
    }
}

// Java 11 bytecode from whichever JDK runs Gradle (17 or later), without a
// toolchain to download.
tasks.withType<JavaCompile>().configureEach {
    options.release = 11
    options.encoding = "UTF-8"
    options.compilerArgs.addAll(listOf("-Xlint:all", "-Werror"))
}

tasks.javadoc {
    // JNA's types, which JNA can only create when they are public. They are
    // not the binding's API.
    exclude("no/divvun/runtime/internal/**")
    (options as StandardJavadocDocletOptions).apply {
        encoding = "UTF-8"
        addStringOption("-release", "11")
        addBooleanOption("Xdoclint:all", true)
        addBooleanOption("Xwerror", true)
    }
}

tasks.test {
    useJUnitPlatform()
    val libraryDir = providers.gradleProperty("divvun.libraryDir")
        .orElse(layout.projectDirectory.dir("../../target/release").asFile.absolutePath)
        .get()
    systemProperty("jna.library.path", libraryDir)
    // So the tests run again when the library is rebuilt.
    inputs.files(fileTree(libraryDir) {
        include("libdivvun_runtime.dylib", "libdivvun_runtime.so", "divvun_runtime.dll")
    }).withPropertyName("nativeLibrary").withPathSensitivity(PathSensitivity.NONE)
    testLogging {
        events("failed")
        exceptionFormat = org.gradle.api.tasks.testing.logging.TestExceptionFormat.FULL
    }
}

dokka {
    moduleName = "Divvun Runtime for Java"
    dokkaSourceSets.configureEach {
        includes.from("Module.md")
        perPackageOption {
            matchingRegex = """no\.divvun\.runtime\.internal(\..*)?"""
            suppress = true
        }
    }
}

publishing {
    publications {
        create<MavenPublication>("maven") {
            from(components["java"])
            pom {
                name = "Divvun Runtime"
                description = "Java bindings to Divvun Runtime, which runs language processing pipelines: spell checking, grammar checking and more."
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
