plugins {
    java
}

group = "com.arnis"
version = "1.0.0"

repositories {
    mavenCentral()
    maven("https://repo.papermc.io/repository/maven-public/")
}

dependencies {
    // Paper 26 ships Gson and Adventure, so nothing needs shading into the jar.
    compileOnly("io.papermc.paper:paper-api:26.1.2.build.74-stable")

    // Tests exercise the routing and search logic, which is Bukkit-free.
    // Gson is provided by the server at runtime, so it is only needed here.
    testImplementation("com.google.code.gson:gson:2.11.0")
    testImplementation("org.junit.jupiter:junit-jupiter:5.11.3")
    testRuntimeOnly("org.junit.platform:junit-platform-launcher")
}

tasks.test {
    useJUnitPlatform()
    testLogging { events("passed", "failed") }
}

java {
    // Paper 26 runs on Java 25.
    toolchain.languageVersion.set(JavaLanguageVersion.of(25))
}

tasks.withType<JavaCompile> {
    options.encoding = "UTF-8"
}

tasks.processResources {
    filesMatching("plugin.yml") {
        expand("version" to project.version)
    }
}

tasks.jar {
    archiveBaseName.set("ArnisNavigator")
    archiveClassifier.set("")
}
