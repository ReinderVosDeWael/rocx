# syntax=docker/dockerfile:1
FROM eclipse-temurin:21-jdk-jammy AS unpack
WORKDIR /opt
# Published checksum: https://forum.languagetool.org/t/ann-languagetool-6-6/11206
ADD --checksum=sha256:53600506b399bb5ffe1e4c8dec794fd378212f14aaf38ccef9b6f89314d11631 https://languagetool.org/download/LanguageTool-6.6.zip /tmp/LanguageTool.zip
RUN jar xf /tmp/LanguageTool.zip \
    && test -f LanguageTool-6.6/languagetool-server.jar \
    && test -f LanguageTool-6.6/COPYING.txt \
    && test -f LanguageTool-6.6/third-party-licenses/README.txt

FROM eclipse-temurin:21-jre-jammy
WORKDIR /opt/languagetool
COPY --from=unpack /opt/LanguageTool-6.6/ ./
COPY server.properties logback.xml ./
# The HTTPServer must listen on the container interface. Isolate it with a
# private network; do not publish 8081 publicly.
EXPOSE 8081
USER 10001:10001
HEALTHCHECK --interval=10s --timeout=3s --start-period=30s --retries=3 \
    CMD ["bash", "-ec", "exec 3<>/dev/tcp/127.0.0.1/8081; printf 'GET /v2/languages HTTP/1.1\\r\\nHost: localhost\\r\\nConnection: close\\r\\n\\r\\n' >&3; read -r protocol status rest <&3; test \"$status\" = 200"]
ENTRYPOINT ["java", "-Xmx768m", "-XX:ActiveProcessorCount=2", "-XX:-CreateCoredumpOnCrash", "-XX:ErrorFile=/dev/null", "-Djava.net.preferIPv4Stack=true", "-Dotel.sdk.disabled=true", "-Dlogback.configurationFile=/opt/languagetool/logback.xml", "-cp", "/opt/languagetool/languagetool-server.jar", "org.languagetool.server.HTTPServer", "--config", "/opt/languagetool/server.properties", "--notLogIP", "--port", "8081", "--public"]
