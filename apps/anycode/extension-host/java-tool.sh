#!/bin/sh
# Builds, runs and tests projects of Maven and Gradle. The first word is the
# task.
export JAVA_HOME=/opt/java/jdk
PATH=$JAVA_HOME/bin:/usr/bin:/bin
# Maven lives only for seconds, so the quick compiler of Java is enough.
export MAVEN_OPTS="-XX:TieredStopAtLevel=1 -XX:+UseSerialGC $MAVEN_OPTS"
if [ -f pom.xml ]; then
    builder=maven
    output=target
else
    builder=gradle
    output=build
fi
classpath=$output/anycode-classpath
# As old as the start of the last good build.
stamp=$output/anycode-built
task=$1
shift
# Projects for Android have other names for the same steps.
android=
if [ "$task" = android ]; then
    android=1
    task=$1
    shift
fi
# The language server looks for it, too.
export ANDROID_HOME=/opt/android
# Maven explains every mistake twice and adds advice about itself.
quiet='/Failed to execute goal.*\(Compilation failure\|There are test failures\)/,$d
/^\[ERROR\] *$/d
/^\[ERROR\] \(-> \)\?\[Help 1\]/d
/^\[ERROR\] \(To see the full stack trace\|Re-run Maven\|For more information about\)/d'
# The part of Maven that comes last for this task.
last=org/apache/maven/plugins/maven-compiler-plugin
tests=org/apache/maven/surefire/surefire-junit-platform
hint() {
    [ -d "$HOME/.m2/repository/$last" ] || echo "Loading what Maven needs. This happens only once."
}
maven() {
    hint
    exec 4>&1
    result=$({ { /opt/java/maven/bin/mvn -B -ntp -q "$@" 2>&1 4>&-; echo $? >&3; } | sed -u "$quiet" >&4; } 3>&1)
    return "$result"
}

own=/opt/gradle/bin/gradle
# Its server stays for the next build, but not for hours as usual.
options="--console=plain --warning-mode=none --no-configuration-cache -Dorg.gradle.daemon.idletimeout=180000 -q -I $(dirname "$0")/java.gradle"
# The program that builds. A project may bring the version it wants, but those
# before 9.1 do not run with this Java.
choose() {
    program=$own
    wanted=$(sed -n 's/^distributionUrl=.*\/gradle-\([0-9.]*[0-9]\).*/\1/p' gradle/wrapper/gradle-wrapper.properties 2>/dev/null)
    [ -n "$wanted" ] && [ -f gradlew ] || return
    major=${wanted%%.*}
    minor=${wanted#*.}
    minor=${minor%%.*}
    if [ "$major" -gt 9 ] || { [ "$major" -eq 9 ] && [ "$minor" -ge 1 ]; }; then
        program=./gradlew
    elif [ "$task" = build ]; then
        echo "This project asks for Gradle $wanted, which cannot run with Java 25. The installed Gradle is used instead."
    fi
}
gradle() {
    choose
    [ -d "$HOME/.gradle/caches" ] || echo "Loading what Gradle needs. This happens only once."
    exec 4>&1
    result=$({ { sh $program $options "$@" 2>&1 4>&-; echo $? >&3; } | sed -u -f "$(dirname "$0")/java-gradle.sed" >&4; } 3>&1)
    return "$result"
}
# "-Dtest=a.B#one+two,a.C*" becomes a list of options in $chosen.
choices() {
    chosen=
    case "$1" in
    -Dtest=*) ;;
    *) return ;;
    esac
    set -f
    old=$IFS
    IFS=,
    for class in ${1#-Dtest=}; do
        case "$class" in
        *#*)
            IFS=+
            for method in ${class#*#}; do
                chosen="$chosen --tests ${class%%#*}.$method"
            done
            IFS=,
            ;;
        *) chosen="$chosen --tests $class" ;;
        esac
    done
    IFS=$old
}
if [ -n "$android" ]; then
    # The SDK is shared by all users, so Gradle cannot add to it.
    options="$options -Pandroid.builder.sdkDownload=false"
    # Tells where the app is.
    apps() {
        find . -path "*/build/outputs/apk/$1/*.apk" | sed 's/^\.\///'
    }
    case "$task" in
    build)
        gradle assembleDebug && apps debug
        exit
        ;;
    package)
        gradle assembleRelease && apps release
        exit
        ;;
    clean)
        gradle clean
        exit
        ;;
    test)
        choices "$1"
        find . -path '*/build/anycode-tests/TEST-*.xml' -delete
        gradle testDebugUnitTest --continue $chosen
        exit
        ;;
    esac
    echo "java-tool.sh: unknown task $task for Android" >&2
    exit 2
fi
if [ $builder = gradle ]; then
    case "$task" in
    package)
        gradle assemble
        exit
        ;;
    clean)
        rm -f $stamp
        gradle clean
        exit
        ;;
    test | cover)
        choices "$1"
        # Old results would count as new ones.
        find . -path '*/build/anycode-tests/TEST-*.xml' -delete
        if [ "$task" = test ]; then
            gradle test --continue $chosen
        else
            gradle -Danycode.cover=1 test --continue $chosen jacocoTestReport
        fi
        exit
        ;;
    debug) # PORT OPTIONS
        choices "$2"
        choose
        exec sh $program $options "-Danycode.debug=$1" test $chosen
        ;;
    esac
fi
case "$task" in
build)
    # Both take long to find out that there is nothing to do. Packages of the
    # sources can have the name of the folder with the results.
    if [ -f $stamp ] && [ -z "$(find . -mindepth 1 \( -name $output -o -name '.*' \) ! -path '*/src/*' -prune -o -newer $stamp -print -quit)" ]; then
        exit 0
    fi
    mkdir -p $output
    rm -f $stamp
    touch $stamp.new
    if [ $builder = gradle ]; then
        gradle testClasses anycodeClasspath && mv $stamp.new $stamp
        exit
    fi
    maven test-compile org.apache.maven.plugins:maven-dependency-plugin:3.11.0:build-classpath -Dmdep.outputFile=$classpath "$@" && mv $stamp.new $stamp
    ;;
run) # MODULE CLASS [ARGUMENTS]
    module=$1
    shift
    list=$(cat "$module/$classpath") || exit
    # Gradle lists the classes of the program, too.
    [ $builder = gradle ] || list=$module/target/classes:$list
    exec java -cp "$list" "$@"
    ;;
test)
    last=$tests
    # Old results would count as new ones.
    find . -path '*/target/surefire-reports/TEST-*.xml' -delete
    maven test -Dsurefire.failIfNoSpecifiedTests=false "$@"
    ;;
package)
    maven package -DskipTests "$@"
    ;;
clean)
    # Maven would load a plugin first, only to remove a folder.
    find . -name target -prune -o -name pom.xml -print | while read -r manifest; do
        rm -rf "$(dirname "$manifest")/target"
    done
    ;;
debug) # PORT OPTIONS
    port=$1
    shift
    last=$tests
    hint
    exec /opt/java/maven/bin/mvn -B -ntp -q test -Dsurefire.failIfNoSpecifiedTests=false \
        "-Dmaven.surefire.debug=-agentlib:jdwp=transport=dt_socket,server=y,suspend=y,address=127.0.0.1:$port" "$@"
    ;;
server) # MODE: the language server, "safe" as long as nothing of the project may run
    folder=$HOME/.cache/anyos-studio/java
    mkdir -p "$folder"
    exec java -Declipse.application=org.eclipse.jdt.ls.core.id1 -Declipse.product=org.eclipse.jdt.ls.core.product \
        -Dosgi.bundles.defaultStartLevel=4 -Dosgi.checkConfiguration=true -Dosgi.configuration.cascaded=true \
        -Dosgi.sharedConfiguration.area=/opt/java/server/config_linux -Dosgi.sharedConfiguration.area.readOnly=true \
        -Djava.import.generatesMetadataFilesAtProjectRoot=false -Dlog.level=ERROR -XX:+UseSerialGC -Xmx1G --add-modules=ALL-SYSTEM \
        --add-opens java.base/java.util=ALL-UNNAMED --add-opens java.base/java.lang=ALL-UNNAMED \
        -jar /opt/java/server/plugins/org.eclipse.equinox.launcher_*.jar -configuration "$folder/configuration" \
        -data "$folder/$(printf %s "$PWD" | cksum | cut -d ' ' -f 1)-$1"
    ;;
cover)
    last=org/jacoco/org.jacoco.report
    find . -path '*/target/surefire-reports/TEST-*.xml' -delete
    jacoco=org.jacoco:jacoco-maven-plugin:0.8.16
    maven $jacoco:prepare-agent test $jacoco:report -Dmaven.test.failure.ignore=true "$@"
    ;;
*)
    echo "java-tool.sh: unknown task $task" >&2
    exit 2
    ;;
esac
