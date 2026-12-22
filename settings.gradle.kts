// Resolve Android plugins and application dependencies from their official repositories.
// jsDelivr mirrors the rustls Maven branch for networks where GitHub raw is unreachable.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}
dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
        maven { url = uri("https://cdn.jsdelivr.net/gh/rustls/rustls-platform-verifier@maven-archive/android-release-support/maven/") }
        maven { url = uri("https://github.com/rustls/rustls-platform-verifier/raw/maven-archive/android-release-support/maven/") }
    }
}
rootProject.name = "Folia"
include(":app")
