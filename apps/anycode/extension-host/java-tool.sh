#!/bin/sh
# Builds, runs and tests Maven projects. The first word is the task.
export JAVA_HOME=/opt/java/jdk
PATH=$JAVA_HOME/bin:/usr/bin:/bin
# Maven lives only for seconds, so the quick compiler of Java is enough.
export MAVEN_OPTS="-XX:TieredStopAtLevel=1 -XX:+UseSerialGC $MAVEN_OPTS"
classpath=target/anycode-classpath
# As old as the start of the last good build.
stamp=target/anycode-built
task=$1
shift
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
case "$task" in
build)
    # Maven takes long to find out that there is nothing to do.
    if [ -f $stamp ] && [ -z "$(find . -mindepth 1 \( -name target -o -name '.*' \) -prune -o -newer $stamp -print -quit)" ]; then
        exit 0
    fi
    mkdir -p target
    rm -f $stamp
    touch $stamp.new
    maven test-compile org.apache.maven.plugins:maven-dependency-plugin:3.11.0:build-classpath -Dmdep.outputFile=$classpath "$@" && mv $stamp.new $stamp
    ;;
run) # MODULE CLASS [ARGUMENTS]
    module=$1
    shift
    exec java -cp "$module/target/classes:$(cat "$module/$classpath")" "$@"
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
